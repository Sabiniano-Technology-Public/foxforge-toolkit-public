//! Reconcile one sanitized, nonnegative balance in integer base units.
#![forbid(unsafe_code)]

use foxforge::{Decision, MAX_BYTES};
use std::io::{self, IsTerminal, Read, Write};
use std::process::ExitCode;

const INVALID: &str = "invalid ledger evidence (see docs/ledger-adapter.md)";
type Checked<T> = Result<T, &'static str>;

fn number(value: &str) -> Checked<u128> {
    let n = value.parse::<u128>().map_err(|_| INVALID)?;
    (n.to_string() == value).then_some(n).ok_or(INVALID)
}

fn reconcile(raw: &str) -> Checked<(String, u8)> {
    if raw.len() > MAX_BYTES || raw.lines().any(|line| line.len() > 128) {
        return Err(INVALID);
    }
    let mut lines = raw.lines();
    let header: Vec<_> = lines.next().ok_or(INVALID)?.split('\t').collect();
    let ["foxledger-v1", opening, closing, expected] = header.as_slice() else {
        return Err(INVALID);
    };
    let mut balance = number(opening)?;
    let closing = number(closing)?;
    let expected = number(expected)?;
    if expected > 4096 {
        return Err(INVALID);
    }
    let (mut credits, mut debits, mut fees) = (0u128, 0u128, 0u128);
    let (mut previous, mut rows) = (0u128, 0u128);
    let mut overdraft = None;
    let mut first_gap = None;
    for line in lines {
        let row: Vec<_> = line.split('\t').collect();
        let [seq, kind, value] = row.as_slice() else {
            return Err(INVALID);
        };
        let seq = number(seq)?;
        let units = number(value)?;
        if seq <= previous || seq > expected || units == 0 {
            return Err(INVALID);
        }
        if seq != previous + 1 {
            first_gap.get_or_insert(previous + 1);
        }
        let total = match *kind {
            "credit" => &mut credits,
            "debit" => &mut debits,
            "fee" => &mut fees,
            _ => return Err(INVALID),
        };
        *total = total.checked_add(units).ok_or(INVALID)?;
        // After a gap, the next debit may depend on an unseen credit.
        if first_gap.is_none() && overdraft.is_none() {
            if *kind == "credit" {
                balance = balance.checked_add(units).ok_or(INVALID)?;
            } else if let Some(next) = balance.checked_sub(units) {
                balance = next;
            } else {
                overdraft = Some(seq);
            }
        }
        previous = seq;
        rows += 1;
    }
    if previous < expected {
        first_gap.get_or_insert(previous + 1);
    }
    let (decision, code, difference) = if overdraft.is_some() {
        (Decision::Blocked, 1, "null".into())
    } else if first_gap.is_some() {
        (Decision::Hold, 2, "null".into())
    } else if balance != closing {
        let sign = if closing < balance { "-" } else { "" };
        let delta = format!(r#""{sign}{}""#, closing.abs_diff(balance));
        (Decision::Blocked, 1, delta)
    } else {
        (Decision::ReviewRequired, 0, r#""0""#.into())
    };
    let index = |n: Option<u128>| n.map_or_else(|| "null".to_owned(), |i| i.to_string());
    let summary = format!(
        concat!(
            r#"{{"schema":"foxforge.ledger.v1","authorized":false,"decision":"{}","#,
            r#""rows":{},"missing":{},"first_missing":{},"overdraft_at":{},"#,
            r#""credits":"{}","debits":"{}","fees":"{}","closing_difference":{}}}"#
        ),
        decision.name(),
        rows,
        expected - rows,
        index(first_gap),
        index(overdraft),
        credits,
        debits,
        fees,
        difference
    );
    Ok((summary, code))
}

fn run() -> Checked<(String, u8)> {
    if std::env::args_os().len() != 1 || io::stdin().is_terminal() {
        return Err("usage: foxforge-ledger < evidence.tsv");
    }
    let mut raw = String::new();
    io::stdin()
        .lock()
        .take((MAX_BYTES + 1) as u64)
        .read_to_string(&mut raw)
        .map_err(|_| INVALID)?;
    reconcile(&raw)
}

fn main() -> ExitCode {
    match run() {
        Ok((text, code)) if writeln!(io::stdout().lock(), "{text}").is_ok() => ExitCode::from(code),
        Ok(_) => ExitCode::from(64),
        Err(message) => {
            eprintln!("foxforge-ledger: {message}");
            ExitCode::from(64)
        }
    }
}
