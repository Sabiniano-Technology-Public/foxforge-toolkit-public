//! Explicit native queries with aggregate-only output. No dynamic scripts or client arguments.
#![forbid(unsafe_code)]

#[path = "platform/native.rs"]
mod native;
#[path = "platform/package.rs"]
mod package;
#[path = "platform/projection.rs"]
mod projection;

use foxforge::Decision;
use std::env;
use std::io::{self, Write};
use std::process::ExitCode;

type Result<T> = std::result::Result<T, &'static str>;
const USAGE: &str =
    "usage: foxforge-platform --live|--stdin QUERY --expect ROWS [--timeout SECONDS]";
const INVALID: &str = "invalid or unsupported platform evidence";
const UNAVAILABLE: &str = "platform query unavailable, incomplete or interrupted";
const MAX_ROWS: usize = 100_000;

fn number(s: &str, max: usize) -> Result<usize> {
    let n = s.parse::<usize>().map_err(|_| USAGE)?;
    if n == 0 || n > max || n.to_string() != s {
        return Err(USAGE);
    }
    Ok(n)
}

fn run() -> Result<u8> {
    let args = env::args_os()
        .skip(1)
        .map(|s| s.into_string().map_err(|_| USAGE))
        .collect::<Result<Vec<_>>>()?;
    let words: Vec<_> = args.iter().map(String::as_str).collect();
    if let [mode @ ("--stage" | "--rollback"), kind, revision, dir] = words.as_slice() {
        let summary = package::select(mode, kind, revision, dir)?;
        return report(mode, kind, 1, summary);
    }
    let [mode, query, "--expect", rows, rest @ ..] = words.as_slice() else {
        return Err(USAGE);
    };
    let expected = number(rows, MAX_ROWS)?;
    if let ("--live", "arch-rollback", ["--snapshot", id]) = (*mode, *query, rest) {
        let range = format!("{}..0", number(id, 999_999)?);
        let raw = native::collect(&["snapper", "status", &range], 30)?;
        return report(mode, query, expected, projection::parse(query, &raw)?);
    }
    let command = native::query(query)?;
    let raw = match (*mode, rest) {
        ("--stdin", []) if *query != "mac-signature" => native::read(io::stdin())?,
        ("--live", []) => native::collect(command, 30)?,
        ("--live", ["--timeout", n]) => native::collect(command, number(n, 120)? as u64)?,
        _ => return Err(USAGE),
    };
    report(mode, query, expected, projection::parse(query, &raw)?)
}

fn report(mode: &str, query: &str, expected: usize, summary: projection::Summary) -> Result<u8> {
    let incomplete = summary.rows != expected || summary.unknown > 0;
    let (decision, code) = if summary.failed > 0 {
        (Decision::Blocked, 1)
    } else if incomplete {
        (Decision::Hold, 2)
    } else {
        (Decision::ReviewRequired, 0)
    };
    let report = format!(
        concat!(
            r#"{{"schema":"foxforge.platform.v1","query":"{}","live":{},"action":"{}","#,
            r#""authorized":false,"#,
            r#""expected":{},"rows":{},"failed":{},"unknown":{},"inactive":{},"#,
            r#""version":{},"incomplete":{},"decision":"{}"}}"#
        ),
        query,
        mode == "--live",
        &mode[2..],
        expected,
        summary.rows,
        summary.failed,
        summary.unknown,
        summary.inactive,
        summary.version,
        incomplete,
        decision.name()
    );
    writeln!(io::stdout().lock(), "{report}").map_err(|_| UNAVAILABLE)?;
    Ok(code)
}

fn main() -> ExitCode {
    match run() {
        Ok(code) => ExitCode::from(code),
        Err(reason) => {
            let _ = writeln!(io::stderr().lock(), "{reason}");
            ExitCode::from(64)
        }
    }
}
