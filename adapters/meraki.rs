//! Optional adapter. Only the explicit --live forms can start a transport.
#![forbid(unsafe_code)]

#[path = "../src/qos.rs"]
mod qos;
#[path = "../src/rules.rs"]
mod rules;

use foxforge::{Decision, MAX_BYTES};
use std::io::{self, IsTerminal, Read, Write};
use std::net::Ipv4Addr;
use std::path::PathBuf;
use std::process::{Command, ExitCode, Stdio};

type Checked<T> = Result<T, &'static str>;
const USAGE: &str = "foxforge-meraki rules | history START END < evidence.json
foxforge-meraki --live rules NETWORK_ID < broker-pipe
foxforge-meraki --live history SERIAL UPLINK IPV4 START END < broker-pipe";
const TRANSPORT: &str = "Meraki GET failed or response incomplete";
const INVALID: &str = "invalid input, scope or window";
const ROOT: &str = "https://api.meraki.com/api/v1";
const HEADER_LIMIT: usize = 16 * 1024;

fn exit_status(decision: Decision) -> u8 {
    match decision {
        Decision::ReviewRequired => 0,
        Decision::Blocked => 1,
        Decision::Hold => 2,
    }
}

fn read_bounded(limit: usize) -> Checked<String> {
    if io::stdin().is_terminal() {
        return Err("pipe input from a trusted source");
    }
    let mut raw = String::new();
    io::stdin()
        .lock()
        .take((limit + 1) as u64)
        .read_to_string(&mut raw)
        .map_err(|_| INVALID)?;
    if raw.len() > limit {
        return Err(INVALID);
    }
    Ok(raw)
}

fn read_snapshot() -> Checked<String> {
    read_bounded(MAX_BYTES)
}

fn serial_ok(serial: &str) -> bool {
    serial.len() == 14
        && serial.starts_with('Q')
        && serial.bytes().enumerate().all(|(i, b)| match i {
            4 | 9 => b == b'-',
            _ => b.is_ascii_uppercase() || b.is_ascii_digit(),
        })
}

fn history_url(serial: &str, uplink: &str, ip: &str, start: &str, end: &str) -> Checked<String> {
    if !serial_ok(serial)
        || !matches!(uplink, "wan1" | "wan2" | "wan3" | "wan4" | "cellular")
        || ip.parse::<Ipv4Addr>().is_err()
    {
        return Err(INVALID);
    }
    Ok(format!(
        "{ROOT}/devices/{serial}/lossAndLatencyHistory?ip={ip}&uplink={uplink}&t0={start}&t1={end}&resolution=60"
    ))
}

// Live history requests one sample per UTC minute. Count the expected rows
// independently so a coarser response cannot appear fully observed.
fn minute(stamp: &str) -> Checked<u64> {
    if stamp.len() != 20 || !stamp.ends_with(":00Z") {
        return Err(INVALID);
    }
    let time = qos::utc(stamp)?;
    let number = |s: &str| s.parse::<u64>().map_err(|_| INVALID);
    let year = number(&time[..4])?;
    let month = number(&time[5..7])?;
    let day = number(&time[8..10])?;
    let before = year - 1;
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let offsets = [0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334];
    let january = 365 * before + before / 4 - before / 100 + before / 400;
    let days = january + offsets[month as usize - 1] + u64::from(month > 2 && leap) + day - 1;
    Ok(days * 1440 + number(&time[11..13])? * 60 + number(&time[14..16])?)
}

fn rules_url(network: &str) -> Checked<String> {
    let digits = network
        .strip_prefix("L_")
        .or_else(|| network.strip_prefix("N_"))
        .ok_or(INVALID)?;
    if !(1..=20).contains(&digits.len()) || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return Err(INVALID);
    }
    Ok(format!("{ROOT}/networks/{network}/switch/qosRules"))
}

// Each supported endpoint has one JSON array response. Reject any hint that
// the supplied representation is a page, range or intermediary response.
fn body(response: &str, limit: usize) -> Checked<&str> {
    let (headers, raw) = response
        .strip_suffix("\n200")
        .and_then(|s| s.split_once("\r\n\r\n"))
        .ok_or(TRANSPORT)?;
    if headers.len() > HEADER_LIMIT || raw.len() > limit || !headers.is_ascii() {
        return Err(TRANSPORT);
    }
    let mut lines = headers.split("\r\n");
    let status = lines.next().ok_or(TRANSPORT)?;
    let mut parts = status.split_ascii_whitespace();
    if !matches!(parts.next(), Some("HTTP/1.1" | "HTTP/2" | "HTTP/3"))
        || parts.next() != Some("200")
    {
        return Err(TRANSPORT);
    }
    let mut json = false;
    let mut length = false;
    let mut chunked = false;
    for line in lines {
        let (key, value) = line.split_once(':').ok_or(TRANSPORT)?;
        if key.is_empty()
            || !key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            || value.contains(['\r', '\n'])
        {
            return Err(TRANSPORT);
        }
        let value = value.trim();
        let key = key.to_ascii_lowercase();
        match key.as_str() {
            "content-type" => {
                let mime = value.split(';').next().ok_or(TRANSPORT)?.trim();
                if json || !mime.eq_ignore_ascii_case("application/json") {
                    return Err(TRANSPORT);
                }
                json = true;
            }
            "content-length" => {
                if length || chunked || value != raw.len().to_string() {
                    return Err(TRANSPORT);
                }
                length = true;
            }
            "transfer-encoding" => {
                if length || chunked || !value.eq_ignore_ascii_case("chunked") {
                    return Err(TRANSPORT);
                }
                chunked = true;
            }
            "link" | "content-range" | "location" | "x-total-count" => return Err(TRANSPORT),
            _ if key.contains("page") || key.contains("cursor") => return Err(TRANSPORT),
            _ => {}
        }
    }
    if !json {
        return Err(TRANSPORT);
    }
    Ok(raw)
}

#[cfg(not(fake_curl))]
fn transport() -> Checked<PathBuf> {
    if !cfg!(unix) {
        return Err("live mode needs a trusted /usr/bin/curl");
    }
    Ok(PathBuf::from("/usr/bin/curl"))
}

#[cfg(fake_curl)]
fn transport() -> Checked<PathBuf> {
    Ok(std::env::current_exe()
        .map_err(|_| TRANSPORT)?
        .with_file_name("fake-curl"))
}

fn fetch(url: &str, limit: usize) -> Checked<String> {
    let input = read_bounded(42)?;
    let key = input
        .strip_suffix("\r\n")
        .or_else(|| input.strip_suffix('\n'))
        .unwrap_or(&input);
    // The fake build accepts only the synthetic value. Production rejects it.
    if key.len() != 40
        || !key.bytes().all(|b| b.is_ascii_hexdigit())
        || cfg!(fake_curl) != key.bytes().all(|b| b == b'0')
    {
        return Err("expected a single broker-supplied API key");
    }
    let mut child = Command::new(transport()?)
        .env_clear()
        .args([
            "--disable",
            "--silent",
            "--fail",
            "--globoff",
            "--proto",
            "=https",
            "--noproxy",
            "*",
            "--no-location",
            "--max-redirs",
            "0",
            "--connect-timeout",
            "5",
            "--max-time",
            "30",
            "--request",
            "GET",
            "--header",
            "Accept: application/json",
            "--header",
            "@-",
            "--include",
            "--write-out",
            "\n%{response_code}",
            "--max-filesize",
            &limit.to_string(),
            "--url",
            url,
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| TRANSPORT)?;
    let cap = limit + HEADER_LIMIT + 8;
    let mut response = String::new();
    let transfer = (|| -> Checked<()> {
        let mut pipe = child.stdin.take().ok_or(TRANSPORT)?;
        writeln!(pipe, "Authorization: Bearer {key}").map_err(|_| TRANSPORT)?;
        drop(pipe);
        child
            .stdout
            .take()
            .ok_or(TRANSPORT)?
            .take((cap + 1) as u64)
            .read_to_string(&mut response)
            .map_err(|_| TRANSPORT)?;
        Ok(())
    })();
    if transfer.is_err() || response.len() > cap {
        let _ = child.kill();
        let _ = child.wait();
        return Err(TRANSPORT);
    }
    if !child.wait().map_err(|_| TRANSPORT)?.success() {
        return Err(TRANSPORT);
    }
    Ok(body(&response, limit)?.to_owned())
}

fn run() -> Checked<(String, u8)> {
    let args = std::env::args_os()
        .skip(1)
        .map(|v| v.into_string().map_err(|_| USAGE))
        .collect::<Checked<Vec<_>>>()?;
    let args = args.iter().map(String::as_str).collect::<Vec<_>>();
    match args.as_slice() {
        ["--help"] => Ok((USAGE.into(), 0)),
        ["rules"] => rules::run(),
        ["history", start, end] => qos::run(&[
            "meraki".into(),
            "--window".into(),
            (*start).into(),
            (*end).into(),
        ]),
        ["--live", "rules", network] => rules::audit(&fetch(&rules_url(network)?, MAX_BYTES)?),
        ["--live", "history", serial, uplink, ip, start, end] => {
            let expected = minute(end)?.checked_sub(minute(start)?).ok_or(INVALID)?;
            if !(1..=1440).contains(&expected) {
                return Err(INVALID);
            }
            let url = history_url(serial, uplink, ip, start, end)?;
            let data = fetch(&url, qos::MERAKI_LIMIT)?;
            let report = qos::meraki(&data, Some((start, end)))?;
            let wrong_count = u64::from(report.samples) != expected;
            if wrong_count && report.decision() == Decision::ReviewRequired {
                return Err(TRANSPORT);
            }
            Ok(report.finish())
        }
        _ => Err(USAGE),
    }
}

fn main() -> ExitCode {
    match run() {
        Ok((text, code)) if writeln!(io::stdout().lock(), "{text}").is_ok() => ExitCode::from(code),
        Ok(_) => ExitCode::from(64),
        Err(message) => {
            eprintln!("foxforge-meraki: {message}");
            ExitCode::from(64)
        }
    }
}
