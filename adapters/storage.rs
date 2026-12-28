//! Optional storage engines. Every ingress passes through the core journal parser.
#![forbid(unsafe_code)]

#[path = "../src/history.rs"]
pub mod history;
#[path = "../src/qos.rs"]
pub mod qos;

use foxforge::{Decision, MAX_BYTES};
use std::io::{self, IsTerminal, Read, Write};
use std::process::{Command, ExitCode, Stdio};

type ResultOf<T> = Result<T, &'static str>;
const LIMIT: usize = 1024 * 1024;
const ENGINE: &str = include_str!("storage/engines.py");
const FAILED: &str = "storage unavailable, invalid data or conflicting observation";
const USAGE: &str = concat!(
    "foxforge-storage sync|journal DB, similar|trace DB SITE EPOCH SOURCE, ",
    "benchmark DB TOKEN, lake DB NEW_DIR, push DB STORE PEER, ",
    "peers STORE, pull DB STORE PEER SHA256"
);

fn exit_status(decision: Decision) -> u8 {
    match decision {
        Decision::ReviewRequired => 0,
        Decision::Hold => 2,
        Decision::Blocked => 1,
    }
}

fn read_snapshot() -> ResultOf<String> {
    read_bounded(MAX_BYTES)
}

fn read_bounded(limit: usize) -> ResultOf<String> {
    if io::stdin().is_terminal() {
        return Err(USAGE);
    }
    let mut input = String::new();
    io::stdin()
        .lock()
        .take((limit + 1) as u64)
        .read_to_string(&mut input)
        .map_err(|_| FAILED)?;
    if input.len() > limit {
        return Err(FAILED);
    }
    Ok(input)
}

fn engine(args: &[&str], data: &str) -> ResultOf<String> {
    let mut child = Command::new("python3")
        .args(["-ISB", "-c", ENGINE])
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| FAILED)?;
    let mut pipe = child.stdin.take().ok_or(FAILED)?;
    let sent = pipe.write_all(data.as_bytes());
    drop(pipe);
    let result = child.wait_with_output().map_err(|_| FAILED)?;
    if sent.is_err() || !result.status.success() || result.stdout.len() > LIMIT {
        return Err(FAILED);
    }
    String::from_utf8(result.stdout).map_err(|_| FAILED)
}

fn sync(db: &str, raw: &str) -> ResultOf<String> {
    let journal = history::process(&["merge"], raw)?;
    let reports = history::process(&["reports"], &journal)?;
    // One canonical observation followed by its independently derived projection.
    let mut records = String::new();
    for (line, report) in journal.lines().zip(reports.lines()) {
        records.push_str(line);
        records.push('\0');
        records.push_str(report);
        records.push('\n');
    }
    engine(&["sync", db], &records)
}

fn alias(name: &str) -> bool {
    (1..=32).contains(&name.len())
        && name.as_bytes()[0].is_ascii_lowercase()
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

fn snapshot(db: &str) -> ResultOf<String> {
    let saved = engine(&["journal", db], "")?;
    history::process(&["merge"], &saved)
}

fn run(args: &[&str]) -> ResultOf<String> {
    match args {
        ["sync", db] => sync(db, &read_bounded(LIMIT)?),
        ["journal", db] => snapshot(db),
        ["similar" | "trace", _, site, time, source] => {
            let epoch: u64 = time.parse().map_err(|_| USAGE)?;
            if !alias(site)
                || !(1..=253402300799).contains(&epoch)
                || epoch.to_string() != *time
                || !matches!(*source, "meraki" | "cisco" | "one-way" | "teams")
            {
                return Err(USAGE);
            }
            engine(args, "")
        }
        ["benchmark", _, term] if alias(term) && !term.contains('-') => engine(args, ""),
        ["lake", _, _] | ["peers", _] => engine(args, ""),
        ["push", db, store, peer] if alias(peer) => engine(&["put", store, peer], &snapshot(db)?),
        ["pull", db, store, peer, digest] if alias(peer) => {
            if digest.len() != 64 || !digest.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err(USAGE);
            }
            let raw = engine(&["get", store, peer, digest], "")?;
            sync(db, &raw)
        }
        _ => Err(USAGE),
    }
}

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let args: Vec<_> = args.iter().map(String::as_str).collect();
    match run(&args) {
        Ok(output) => {
            println!("{output}");
            ExitCode::SUCCESS
        }
        Err(message) => {
            eprintln!("{message}");
            ExitCode::from(64)
        }
    }
}
