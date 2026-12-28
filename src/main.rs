#![forbid(unsafe_code)]

mod gate;
mod github;
mod repository;

use foxforge::{assess, valid_repo, Decision, Policy, Snapshot, MAX_BYTES};
use std::io::{self, IsTerminal, Read, Write};
use std::process::ExitCode;

const USAGE: &str = "Usage:
  foxforge infra demo
  foxforge infra assess [--format json|html] < wave.tsv
  foxforge guard pre-push | factory
  foxforge guard ci OWNER/REPO PR HEAD BASE RUN_ID
  foxforge guard github OWNER/REPO PR HEAD BASE RUN_ID REVIEWER
  foxforge guard audit OWNER/REPO BEFORE AFTER
  foxforge github repo OWNER/REPO [--format json|markdown]
  foxforge github snapshot OWNER/REPO PR
  foxforge github assess [OPTIONS] < snapshot.tsv
  foxforge github pr OWNER/REPO PR [OPTIONS]

Options: --format json|markdown  --require NAME  --hold NAME  --expect-head SHA
Exit: 0 check passed, review required or snapshot written, 1 blocked, 2 hold, 64 error.
Read-only. No decision authorizes changes.";

fn read_snapshot() -> Result<String, &'static str> {
    if io::stdin().is_terminal() {
        return Err("pipe a snapshot into stdin");
    }
    let mut raw = String::new();
    io::stdin()
        .lock()
        .take((MAX_BYTES + 1) as u64)
        .read_to_string(&mut raw)
        .map_err(|_| "invalid input stream")?;
    Ok(raw)
}

fn infra(args: &[String]) -> Result<(String, u8), &'static str> {
    use foxforge::infra::{demo, Wave};
    let args: Vec<_> = args.iter().map(String::as_str).collect();
    let html = match args.as_slice() {
        ["demo"] => return Ok((demo()?, 0)),
        ["assess"] | ["assess", "--format", "json"] => false,
        ["assess", "--format", "html"] => true,
        _ => return Err(USAGE),
    };
    let raw = read_snapshot()?;
    let wave = Wave::parse(&raw)?;
    let output = if html { wave.html() } else { wave.json() };
    Ok((output, exit_status(wave.decision())))
}

fn exit_status(decision: Decision) -> u8 {
    match decision {
        Decision::ReviewRequired => 0,
        Decision::Hold => 2,
        Decision::Blocked => 1,
    }
}

fn run(args: &[String]) -> Result<(String, u8), &'static str> {
    let mut rest = args.iter().map(String::as_str);
    match rest.next() {
        None | Some("--help" | "-h") => return Ok((USAGE.to_owned(), 0)),
        Some("infra") => return infra(&args[1..]),
        Some("guard") => return gate::run(&args[1..]),
        Some("github") => {}
        _ => return Err(USAGE),
    }
    let command = rest.next().ok_or(USAGE)?;
    if command == "repo" {
        let repo = rest.next().ok_or(USAGE)?;
        let markdown = match (rest.next(), rest.next(), rest.next()) {
            (None, None, None) | (Some("--format"), Some("json"), None) => false,
            (Some("--format"), Some("markdown"), None) => true,
            _ => return Err(USAGE),
        };
        return repository::inspect(repo, markdown);
    }
    let source = match command {
        "assess" => None,
        "pr" | "snapshot" => {
            let repo = rest.next().filter(|s| valid_repo(s)).ok_or(USAGE)?;
            let id = rest.next().ok_or(USAGE)?;
            let number = id.parse::<u32>().map_err(|_| USAGE)?;
            if number == 0 || number > i32::MAX as u32 || number.to_string() != id {
                return Err(USAGE);
            }
            Some((repo, number))
        }
        _ => return Err(USAGE),
    };
    let mut policy = Policy::default();
    let mut format = None;
    while let Some(flag) = rest.next() {
        let value = rest.next().ok_or(USAGE)?;
        if command == "snapshot" || value.starts_with("--") {
            return Err(USAGE);
        }
        match flag {
            "--format" if format.is_none() && matches!(value, "json" | "markdown") => {
                format = Some(value)
            }
            "--require" => {
                policy.require.insert(value);
            }
            "--hold" => {
                policy.holds.insert(value);
            }
            "--expect-head" if policy.expect_head.is_none() => policy.expect_head = Some(value),
            _ => return Err(USAGE),
        }
    }

    let raw = match source {
        Some((repo, number)) => github::capture(repo, number)?,
        None => read_snapshot()?,
    };
    let snapshot = Snapshot::parse(&raw)?;
    if source.is_some_and(|(repo, number)| !snapshot.matches_pr(repo, number)) {
        return Err("unexpected GitHub identity");
    }
    if command == "snapshot" {
        return Ok((raw.trim_end_matches(['\r', '\n']).to_owned(), 0));
    }

    let report = assess(&snapshot, &policy)?;
    let body = match format {
        Some("markdown") => report.markdown(),
        _ => report.json(),
    };
    Ok((body, exit_status(report.decision())))
}

fn main() -> ExitCode {
    let args: Result<Vec<_>, _> = std::env::args_os()
        .skip(1)
        .map(|a| a.into_string())
        .collect();
    let result = args.map_err(|_| USAGE).and_then(|args| run(&args));
    match result {
        Ok((text, code)) if writeln!(io::stdout().lock(), "{text}").is_ok() => ExitCode::from(code),
        Ok(_) => ExitCode::from(64),
        Err(msg) => {
            eprintln!("foxforge: {msg}");
            ExitCode::from(64)
        }
    }
}
