//! Optional VM and directory state reader. Only the provider CLI sees the account session.
#![forbid(unsafe_code)]

#[path = "../src/inventory.rs"]
mod inventory;

use foxforge::{Decision, MAX_BYTES};
use std::collections::BTreeSet;
use std::env;
use std::io::{self, Read, Write};
use std::process::{Command, ExitCode, Stdio};
use std::sync::OnceLock;
use std::thread;
use std::time::{Duration, Instant};

const USAGE: &str = "usage: foxforge-cloud --live aws|azure|entra --expect ROWS [--expect-active N] [--timeout SECONDS]";
const FAILED: &str = "cloud read failed. Verify the trusted CLI, local session and scope";
const AWS: &[&str] = &[
    "ec2",
    "describe-instances",
    "--query",
    "Reservations[].Instances[].[State.Name || 'None']",
    "--output",
    "text",
    "--no-cli-pager",
];
const AZURE: &[&str] = &[
    "vm",
    "list",
    "--show-details",
    "--query",
    "[].{state: powerState || 'VM unknown'}",
    "--output",
    "tsv",
];
const MAX_PAGES: usize = 16;
const USERS: &str = "https://graph.microsoft.com/v1.0/users?";
const FIRST: &str = "https://graph.microsoft.com/v1.0/users?$select=accountEnabled&$top=999";
const PROJECT: &str = r#"!contains(keys(@), 'error') && [contains(keys(@), '@odata.nextLink'), "@odata.nextLink", map(&accountEnabled, value)]"#;

// The core inventory parser calls read_snapshot once, without a filesystem path.
static INPUT: OnceLock<(String, Duration)> = OnceLock::new();

fn read_snapshot() -> Result<String, &'static str> {
    let (provider, timeout) = INPUT.get().ok_or(USAGE)?;
    if provider == "entra" {
        return directory(*timeout);
    }
    let command = match provider.as_str() {
        "aws" => provider_command("aws", AWS)?,
        "azure" => provider_command("az", AZURE)?,
        _ => return Err(USAGE),
    };
    collect(command, *timeout)
}

fn provider_command(tool: &str, args: &[&str]) -> Result<Command, &'static str> {
    let path = env::var_os("PATH").ok_or(FAILED)?;
    let dirs: Vec<_> = env::split_paths(&path)
        .filter(|p| p.is_absolute())
        .collect();
    let name = format!("{tool}{}", env::consts::EXE_SUFFIX);
    let exe = dirs.iter().map(|p| p.join(&name)).find(|p| p.is_file());
    let mut command = Command::new(exe.ok_or(FAILED)?);
    command
        .args(args)
        .env_clear()
        .env("PATH", env::join_paths(dirs).map_err(|_| FAILED)?)
        .env("NO_COLOR", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let forward = |cmd: &mut Command, names: &[&str]| {
        for &name in names {
            if let Some(value) = env::var_os(name) {
                cmd.env(name, value);
            }
        }
    };
    forward(&mut command, &["HOME", "USERPROFILE", "SystemRoot"]);
    if tool == "aws" {
        // Do not silently fall back to another identity after filtering credentials.
        for name in [
            "AWS_ACCESS_KEY_ID",
            "AWS_SECRET_ACCESS_KEY",
            "AWS_SESSION_TOKEN",
            "AWS_WEB_IDENTITY_TOKEN_FILE",
            "AWS_ROLE_ARN",
            "AWS_DEFAULT_PROFILE",
        ] {
            if env::var_os(name).is_some() {
                return Err("use an isolated local AWS profile for this read");
            }
        }
        forward(
            &mut command,
            &["AWS_PROFILE", "AWS_REGION", "AWS_DEFAULT_REGION"],
        );
        forward(
            &mut command,
            &["AWS_CONFIG_FILE", "AWS_SHARED_CREDENTIALS_FILE"],
        );
        command
            .env("AWS_EC2_METADATA_DISABLED", "true")
            .env("AWS_IGNORE_CONFIGURED_ENDPOINT_URLS", "true")
            .env("AWS_CLI_AUTO_PROMPT", "off");
    } else {
        forward(&mut command, &["AZURE_CONFIG_DIR", "AZURE_DEFAULTS_GROUP"]);
        command
            .env("AZURE_CORE_COLLECT_TELEMETRY", "no")
            .env("AZURE_CORE_ONLY_SHOW_ERRORS", "no")
            .env("AZURE_EXTENSION_USE_DYNAMIC_INSTALL", "no")
            .env("AZURE_AUTO_UPGRADE_ENABLE", "no")
            .env("AZURE_LOGGING_ENABLE_LOG_FILE", "no");
    }
    Ok(command)
}

// Validate the whole continuation without rebuilding, decoding or logging it.
// Only the original projection, page size and one opaque skip token are allowed.
fn continuation(url: &str) -> bool {
    let Some(query) = url.strip_prefix(USERS) else {
        return false;
    };
    let (mut select, mut top, mut token) = (false, false, false);
    for pair in query.split('&') {
        let Some(key) = pair.strip_prefix('$').or_else(|| pair.strip_prefix("%24")) else {
            return false;
        };
        match key.split_once('=') {
            Some(("select", "accountEnabled")) if !select => select = true,
            Some(("top", "999")) if !top => top = true,
            Some(("skiptoken", value)) if !token && (1..=8192).contains(&value.len()) => {
                let mut bytes = value.bytes();
                while let Some(ch) = bytes.next() {
                    if ch == b'%' {
                        match (bytes.next(), bytes.next()) {
                            (Some(b'2'), Some(b'B' | b'b' | b'F' | b'f')) => {}
                            (Some(b'3'), Some(b'D' | b'd')) => {}
                            _ => return false,
                        }
                    } else if !ch.is_ascii_alphanumeric() && !b"+/=-._~".contains(&ch) {
                        return false;
                    }
                }
                token = true;
            }
            _ => return false,
        }
    }
    select && top && token
}

fn page<'a>(raw: &'a str, csv: &mut String) -> Result<Option<&'a str>, &'static str> {
    let space = [' ', '\t', '\r', '\n'];
    let body = raw
        .trim_matches(space)
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .ok_or(FAILED)?;
    let mut fields = body.splitn(3, ',').map(|s| s.trim_matches(space));
    let next = match (fields.next(), fields.next()) {
        (Some("false"), Some("null")) => None,
        (Some("true"), Some(value)) => Some(
            value
                .strip_prefix('"')
                .and_then(|s| s.strip_suffix('"'))
                .filter(|s| continuation(s))
                .ok_or(FAILED)?,
        ),
        _ => return Err(FAILED),
    };
    let rows = fields
        .next()
        .and_then(|s| s.strip_prefix('['))
        .and_then(|s| s.strip_suffix(']'))
        .ok_or(FAILED)?;
    if !rows.trim_matches(space).is_empty() {
        for (i, item) in rows.split(',').enumerate() {
            let state = item.trim_matches(space);
            if i >= 999 || !matches!(state, "true" | "false" | "null") {
                return Err(FAILED);
            }
            csv.push_str(state);
            csv.push('\n');
            if csv.len() > MAX_BYTES {
                return Err(FAILED);
            }
        }
    }
    Ok(next)
}

fn directory(timeout: Duration) -> Result<String, &'static str> {
    let deadline = Instant::now() + timeout;
    let mut csv = String::from("AccountEnabled\n");
    let mut seen = BTreeSet::new();
    let mut url = FIRST.to_owned();
    for _ in 0..MAX_PAGES {
        let args = [
            "rest", "--method", "get", "--url", &url, "--query", PROJECT, "--output", "json",
        ];
        let command = provider_command("az", &args)?;
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err("cloud read timed out");
        }
        let raw = collect(command, remaining)?;
        match page(&raw, &mut csv)? {
            None => return Ok(csv),
            Some(next) if seen.insert(next.to_owned()) => url = next.to_owned(),
            Some(_) => return Err(FAILED),
        }
    }
    Err(FAILED)
}

fn collect(mut command: Command, timeout: Duration) -> Result<String, &'static str> {
    let mut child = command.spawn().map_err(|_| FAILED)?;
    let result = (|| {
        let out = child.stdout.take().ok_or(FAILED)?;
        let mut err = child.stderr.take().ok_or(FAILED)?;
        let output = thread::Builder::new()
            .spawn(move || {
                let mut text = String::new();
                out.take((MAX_BYTES + 1) as u64)
                    .read_to_string(&mut text)
                    .map_err(|_| FAILED)?;
                if text.len() > MAX_BYTES || !text.ends_with('\n') {
                    return Err(FAILED);
                }
                Ok(text)
            })
            .map_err(|_| FAILED)?;
        let errors = thread::Builder::new()
            .spawn(move || matches!(err.read(&mut [0]), Ok(0)))
            .map_err(|_| FAILED)?;

        // Require both EOFs as well as success. A later page can fail after valid rows.
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline {
            if let Some(status) = child.try_wait().map_err(|_| FAILED)? {
                if !status.success() {
                    return Err(FAILED);
                }
                if errors.is_finished() && output.is_finished() {
                    if !errors.join().map_err(|_| FAILED)? {
                        return Err(FAILED);
                    }
                    return output.join().map_err(|_| FAILED)?;
                }
            }
            thread::sleep(Duration::from_millis(10));
        }
        Err("cloud read timed out")
    })();
    if result.is_err() {
        let _ = child.kill();
        let _ = child.wait();
    }
    result
}

fn exit_status(decision: Decision) -> u8 {
    match decision {
        Decision::ReviewRequired => 0,
        Decision::Blocked => 1,
        Decision::Hold => 2,
    }
}

fn number(value: &str) -> Result<usize, &'static str> {
    let n = value.parse::<usize>().map_err(|_| USAGE)?;
    if n > MAX_BYTES || n.to_string() != value {
        return Err(USAGE);
    }
    Ok(n)
}

fn run() -> Result<(String, u8), &'static str> {
    let args: Vec<String> = env::args_os()
        .skip(1)
        .map(|s| s.into_string().map_err(|_| USAGE))
        .collect::<Result<_, _>>()?;
    let words: Vec<_> = args.iter().map(String::as_str).collect();
    let ["--live", provider, "--expect", count, flags @ ..] = &words[..] else {
        return Err(USAGE);
    };
    let expected = number(count)?;
    let limit = match *provider {
        "aws" | "azure" => MAX_BYTES,
        "entra" => (MAX_BYTES - "AccountEnabled\n".len()) / 5,
        _ => return Err(USAGE),
    };
    if expected == 0 || expected > limit {
        return Err(USAGE);
    }
    let mut options = vec![
        provider.to_string(),
        "--expect".to_owned(),
        count.to_string(),
    ];
    let mut rest = flags;
    if let ["--expect-active", active, tail @ ..] = rest {
        if number(active)? > expected {
            return Err(USAGE);
        }
        options.extend(["--expect-active".to_owned(), active.to_string()]);
        rest = tail;
    }
    let seconds = match rest {
        [] => 30,
        ["--timeout", n] => number(n)?,
        _ => return Err(USAGE),
    };
    if !(1..=60).contains(&seconds) {
        return Err(USAGE);
    }
    INPUT
        .set((provider.to_string(), Duration::from_secs(seconds as u64)))
        .map_err(|_| USAGE)?;
    inventory::run(&options)
}

fn main() -> ExitCode {
    match run() {
        Ok((body, status)) if writeln!(io::stdout().lock(), "{body}").is_ok() => status.into(),
        Ok(_) => ExitCode::from(64),
        Err(error) => {
            eprintln!("foxforge-cloud: {error}");
            ExitCode::from(64)
        }
    }
}
