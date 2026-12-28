//! Fixed, opt-in, single-target reads and an isolated loopback lab.
#![forbid(unsafe_code)]

#[path = "protocol/media.rs"]
mod media;

use foxforge::Decision::{self, Blocked, Hold, ReviewRequired};
use foxforge::MAX_BYTES;
use std::env;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::PathBuf;
use std::process::{Command, ExitCode, Stdio};
use std::thread;
use std::time::{Duration, Instant};

type Result<T> = std::result::Result<T, &'static str>;
type Observation = Result<(Decision, String)>;
const USAGE: &str = concat!(
    "foxforge-protocol --local network|kerberos|sip, --simulate route PRIVATE_IPV4, ",
    "--simulate sip busy|missing-ack|one-way, ",
    "--live ssh|netconf|snmp|gnmi|ldap|smb|winrm APPROVED_FQDN"
);
const FAILED: &str = "protocol evidence unavailable, incomplete or unsupported";
const HELLO: &str = concat!(
    r#"<hello xmlns="urn:ietf:params:xml:ns:netconf:base:1.0"><capabilities>"#,
    "<capability>urn:ietf:params:netconf:base:1.0</capability>",
    "</capabilities></hello>]]>]]>"
);
const REQUEST: &str = concat!(
    r#"<rpc xmlns="urn:ietf:params:xml:ns:netconf:base:1.0" message-id="1">"#,
    r#"<get><filter type="subtree"><interfaces xmlns="urn:ietf:params:xml:ns:yang:ietf-interfaces">"#,
    "<interface><name/><oper-status/></interface></interfaces></filter></get></rpc>]]>]]>",
    r#"<rpc xmlns="urn:ietf:params:xml:ns:netconf:base:1.0" message-id="2">"#,
    "<close-session/></rpc>]]>]]>"
);
const WS_MAN: &str = concat!(
    "$ErrorActionPreference='Stop'; ",
    "$r=Test-WSMan -ComputerName $env:FOXFORGE_APPROVED_HOST ",
    "-Port 5986 -UseSSL -Authentication Kerberos; ",
    "if (!$r.ProtocolVersion) { exit 1 }; 'identified'"
);

fn approved(host: &str) -> bool {
    env::var("FOXFORGE_APPROVED_HOST").as_deref() == Ok(host)
        && host.len() <= 253
        && host.contains('.')
        && host.ends_with(|c: char| c.is_ascii_lowercase())
        && host.split('.').all(|label| {
            (1..=63).contains(&label.len())
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
        })
}

fn client(tool: &str) -> Result<Command> {
    let home = PathBuf::from(env::var_os("HOME").ok_or(FAILED)?);
    if !home.is_absolute() {
        return Err(FAILED);
    }
    let path = env::var_os("PATH").ok_or(FAILED)?;
    let dirs: Vec<_> = env::split_paths(&path)
        .filter(|p| p.is_absolute())
        .collect();
    let file = format!("{tool}{}", env::consts::EXE_SUFFIX);
    let exe = dirs.iter().map(|p| p.join(&file)).find(|p| p.is_file());
    let mut cmd = Command::new(exe.ok_or(FAILED)?);
    cmd.current_dir(&home)
        .env_clear()
        .env("HOME", &home)
        .env("LC_ALL", "C")
        .env("PATH", env::join_paths(dirs).map_err(|_| FAILED)?);
    let mut pass = |key: &str| {
        if let Some(value) = env::var_os(key) {
            cmd.env(key, value);
        }
    };
    pass("SystemRoot");
    match tool {
        "ssh" => pass("SSH_AUTH_SOCK"),
        "smbclient" | "ldapsearch" | "klist" => pass("KRB5CCNAME"),
        "pwsh" => {
            pass("USERPROFILE");
            pass("FOXFORGE_APPROVED_HOST");
            cmd.env("POWERSHELL_TELEMETRY_OPTOUT", "1");
        }
        "gnmic" => {
            // Prevent implicit target lists, outputs and hooks from local config.
            let profile = home.join(".foxforge/gnmi.json");
            let mut contents = String::new();
            std::fs::File::open(profile)
                .map_err(|_| FAILED)?
                .take(32)
                .read_to_string(&mut contents)
                .map_err(|_| FAILED)?;
            if contents.len() >= 32 || contents.trim() != "{}" {
                return Err(FAILED);
            }
        }
        _ => {}
    }
    Ok(cmd)
}

// Both reader EOFs, completed input and the final status must agree. No shell,
// interactive stdin, unbounded stdout, or provider diagnostics in a report.
fn collect(tool: &str, args: &[&str], input: &str) -> Result<String> {
    let mut child = client(tool)?
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|_| FAILED)?;
    let result = (|| {
        let data = input.as_bytes().to_owned();
        let mut stdin = child.stdin.take().ok_or(FAILED)?;
        let stdout = child.stdout.take().ok_or(FAILED)?;
        let mut stderr = child.stderr.take().ok_or(FAILED)?;
        let netconf = tool == "ssh" && !data.is_empty();
        let reader = thread::Builder::new()
            .spawn(move || {
                let mut stream = BufReader::new(stdout.take((MAX_BYTES + 1) as u64));
                let mut raw = String::new();
                if netconf {
                    stdin.write_all(HELLO.as_bytes()).map_err(|_| FAILED)?;
                    let mut frame = Vec::new();
                    while !frame.ends_with(b"]]>]]>") {
                        if stream.read_until(b'>', &mut frame).map_err(|_| FAILED)? == 0 {
                            return Err(FAILED);
                        }
                    }
                    raw = String::from_utf8(frame).map_err(|_| FAILED)?;
                    // Exchange capabilities before sending either RPC.
                    if decode::<1>("hello", &raw)? != [1] {
                        return Err(FAILED);
                    }
                }
                stdin.write_all(&data).map_err(|_| FAILED)?;
                drop(stdin);
                stream.read_to_string(&mut raw).map_err(|_| FAILED)?;
                if raw.len() > MAX_BYTES || raw.contains('\0') {
                    return Err(FAILED);
                }
                Ok(raw)
            })
            .map_err(|_| FAILED)?;
        let quiet = thread::Builder::new()
            .spawn(move || matches!(stderr.read(&mut [0]), Ok(0)))
            .map_err(|_| FAILED)?;
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline {
            if let Some(status) = child.try_wait().map_err(|_| FAILED)? {
                if reader.is_finished() && quiet.is_finished() {
                    let raw = reader.join().map_err(|_| FAILED)??;
                    if !quiet.join().map_err(|_| FAILED)? {
                        return Err(FAILED);
                    }
                    if tool == "klist" && status.code() == Some(1) && raw.is_empty() {
                        return Ok("unavailable".into());
                    }
                    if !status.success() {
                        return Err(FAILED);
                    }
                    return Ok(raw);
                }
            }
            thread::sleep(Duration::from_millis(10));
        }
        Err(FAILED)
    })();
    if result.is_err() {
        let _ = child.kill();
        let _ = child.wait();
    }
    result
}

fn decode<const N: usize>(format: &str, raw: &str) -> Result<[u64; N]> {
    let args = ["-ISB", "-c", include_str!("protocol/decode.py"), format];
    let numbers = collect("python3", &args, raw)?;
    numbers
        .split_ascii_whitespace()
        .map(|s| s.parse().map_err(|_| FAILED))
        .collect::<Result<Vec<_>>>()?
        .try_into()
        .map_err(|_| FAILED)
}

fn network() -> Observation {
    let links = collect("ip", &["-j", "-d", "link", "show"], "")?;
    let [interfaces, up, tunnels] = decode("links", &links)?;
    let routes = |family: &str| {
        let args = ["-j", family, "route", "show", "table", "main"];
        decode::<2>("routes", &collect("ip", &args, "")?)
    };
    let [ipv4, v4] = routes("-4")?;
    let [ipv6, v6] = routes("-6")?;
    let decision = if up > 0 && (v4 > 0 || v6 > 0) {
        ReviewRequired
    } else {
        Hold
    };
    let metrics = format!(
        r#""interfaces":{interfaces},"up":{up},"tunnels":{tunnels},"ipv4_routes":{ipv4},"ipv6_routes":{ipv6},"default_v4":{v4},"default_v6":{v6}"#
    );
    Ok((decision, metrics))
}

fn kerberos() -> Observation {
    match collect("klist", &["-s"], "")?.as_str() {
        "" => Ok((ReviewRequired, r#""cache_valid":true"#.into())),
        "unavailable" => Ok((Hold, r#""cache_valid":false"#.into())),
        _ => Err(FAILED),
    }
}

fn ssh(host: &str, netconf: bool) -> Observation {
    let mut args = vec![
        "-F",
        "none",
        "-T",
        "-oBatchMode=yes",
        "-oStrictHostKeyChecking=yes",
        "-oUpdateHostKeys=no",
        "-oPreferredAuthentications=publickey",
        "-oClearAllForwardings=yes",
        "-oConnectTimeout=5",
    ];
    if netconf {
        args.extend(["-p", "830", "-s", host, "netconf"]);
        let raw = collect("ssh", &args, REQUEST)?;
        let [interfaces, up, unknown] = decode("netconf", &raw)?;
        let decision = if unknown > 0 || up == 0 {
            Hold
        } else {
            ReviewRequired
        };
        let metrics = format!(r#""interfaces":{interfaces},"up":{up},"unknown":{unknown}"#);
        Ok((decision, metrics))
    } else {
        args.extend([host, "show clock"]);
        let raw = collect("ssh", &args, "")?;
        let [marked] = decode("clock", &raw)?;
        let decision = if marked == 0 { ReviewRequired } else { Hold };
        Ok((decision, format!(r#""clock_marked":{}"#, marked != 0)))
    }
}

fn gnmi(host: &str) -> Observation {
    let args = [
        "--config",
        ".foxforge/gnmi.json",
        "--address",
        &format!("{host}:57400"),
        "--tls-ca",
        ".foxforge/ca.pem",
        "--tls-cert",
        ".foxforge/client.pem",
        "--tls-key",
        ".foxforge/client.key",
        "--format",
        "protojson",
        "--encoding",
        "json_ietf",
        "subscribe",
        "--mode",
        "once",
        "--path",
        "/system/state/boot-time",
    ];
    let [samples] = decode("gnmi", &collect("gnmic", &args, "")?)?;
    let decision = if samples == 1 { ReviewRequired } else { Hold };
    Ok((decision, format!(r#""boot_samples":{samples}"#)))
}

fn ldap(host: &str) -> Observation {
    let args = [
        "-LLL",
        "-Q",
        "-Y",
        "GSSAPI",
        "-N",
        "-o",
        "tls_reqcert=demand",
        "-o",
        "tls_reqsan=demand",
        "-H",
        &format!("ldaps://{host}"),
        "-s",
        "base",
        "-b",
        "",
        "(objectClass=*)",
        "supportedLDAPVersion",
    ];
    let raw = collect("ldapsearch", &args, "")?;
    let mut lines = raw.trim_end().lines();
    if lines.next().map(str::trim_end) != Some("dn:") {
        return Err(FAILED);
    }
    let (mut v2, mut v3) = (false, false);
    for line in lines {
        match line {
            "supportedLDAPVersion: 2" if !v2 => v2 = true,
            "supportedLDAPVersion: 3" if !v3 => v3 = true,
            _ => return Err(FAILED),
        }
    }
    let decision = if v3 { ReviewRequired } else { Hold };
    Ok((decision, format!(r#""ldap_v3":{v3}"#)))
}

fn live(source: &str, host: &str) -> Observation {
    match source {
        "ssh" | "netconf" => ssh(host, source == "netconf"),
        "gnmi" => gnmi(host),
        "ldap" => ldap(host),
        "snmp" => {
            let args = [
                "-v3",
                "-l",
                "authPriv",
                "-a",
                "SHA-256",
                "-x",
                "AES",
                "-Oqvt",
                "-r",
                "0",
                "-t",
                "5",
                host,
                ".1.3.6.1.2.1.1.3.0",
            ];
            let raw = collect("snmpget", &args, "")?;
            let ticks = raw.trim().parse::<u32>().map_err(|_| FAILED)?;
            Ok((ReviewRequired, format!(r#""uptime_ticks":{ticks}"#)))
        }
        "smb" => {
            let args = [
                &format!("//{host}/NETLOGON"),
                "--use-kerberos=required",
                "--client-protection=encrypt",
                "--option=client min protocol=SMB3",
                "-N",
                "-c",
                "quit",
            ];
            if !collect("smbclient", &args, "")?.is_empty() {
                return Err(FAILED);
            }
            Ok((ReviewRequired, r#""share_connected":true"#.into()))
        }
        "winrm" => {
            let args = [
                "-NoLogo",
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                WS_MAN,
            ];
            if collect("pwsh", &args, "")?.trim() != "identified" {
                return Err(FAILED);
            }
            Ok((ReviewRequired, r#""identified":true"#.into()))
        }
        _ => Err(USAGE),
    }
}

fn run() -> Result<u8> {
    let args = env::args_os()
        .skip(1)
        .map(|a| a.into_string().map_err(|_| USAGE))
        .collect::<Result<Vec<_>>>()?;
    let words: Vec<_> = args.iter().map(String::as_str).collect();
    let (decision, metrics) = match words.as_slice() {
        ["--local", "network"] => network(),
        ["--local", "kerberos"] => kerberos(),
        ["--local", "sip"] => media::call(""),
        ["--simulate", "sip", fault @ ("busy" | "missing-ack" | "one-way")] => media::call(fault),
        ["--simulate", "route", destination] => media::route(destination),
        ["--live", source, host] if approved(host) => live(source, host),
        _ => return Err(USAGE),
    }?;
    let report = format!(
        r#"{{"schema":"foxforge.protocol.v1","source":"{}","live":{},"authorized":false,"decision":"{}","metrics":{{{metrics}}}}}"#,
        words[1],
        words[0] == "--live",
        decision.name()
    );
    writeln!(io::stdout().lock(), "{report}").map_err(|_| FAILED)?;
    Ok(match decision {
        ReviewRequired => 0,
        Blocked => 1,
        Hold => 2,
    })
}

fn main() -> ExitCode {
    match run() {
        Ok(code) => ExitCode::from(code),
        Err(error) => {
            let _ = writeln!(io::stderr().lock(), "{error}");
            ExitCode::from(64)
        }
    }
}
