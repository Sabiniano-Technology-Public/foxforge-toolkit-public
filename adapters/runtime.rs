//! A tick runs at most one due job. Contending workers share SQLite leases.
#![forbid(unsafe_code)]
mod provider;
use std::process::ExitCode;

fn positive(s: &str) -> bool {
    s.parse::<u32>().is_ok_and(|n| n > 0 && n.to_string() == s)
}

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let args: Vec<_> = args.iter().map(String::as_str).collect();
    match args.as_slice() {
        ["init", _, _] | ["pause" | "resume" | "tick" | "status", _] => {}
        ["install", _, version, _, _] if positive(version) => {}
        ["eval", _, value] if value.parse::<i32>().is_ok() => {}
        ["schedule", _, id, due, value]
            if !id.is_empty()
                && id.len() <= 48
                && id.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
                && due.parse::<u64>().is_ok_and(|t| t < 4_102_444_800)
                && value.parse::<i32>().is_ok() => {}
        _ => {
            eprintln!("foxforge-runtime init DB PUBLIC_DER | install DB VERSION WASM SIGNATURE");
            eprintln!(
                "eval DB I32 | schedule DB ID UNIX_SECONDS I32 | pause|resume|tick|status DB"
            );
            return ExitCode::FAILURE;
        }
    }
    provider::run(include_str!("runtime.cjs"), &args, false)
}
