//! Check detached review signatures against a separately trusted roster.
#![forbid(unsafe_code)]
use std::collections::{BTreeMap, BTreeSet};
use std::io::{self, IsTerminal, Read, Write};
use std::process::{Command, ExitCode, Stdio};

type Checked<T> = Result<T, &'static str>;
const INVALID: &str = "invalid review evidence or roster";
const FAILED: &str = "signature verification unavailable or failed";
const USAGE: &str = "foxforge-witness SHA256 TRUSTED_ROSTER < votes.tsv";

fn read(input: impl Read) -> Checked<String> {
    let mut data = String::new();
    input
        .take(8193)
        .read_to_string(&mut data)
        .map_err(|_| INVALID)?;
    if data.len() > 8192 || !data.is_ascii() {
        return Err(INVALID);
    }
    Ok(data)
}

fn hex(s: &str, size: usize) -> bool {
    s.len() == size && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn verify(records: &str) -> Checked<()> {
    let path = std::env::var_os("PATH").ok_or(FAILED)?;
    let name = format!("node{}", std::env::consts::EXE_SUFFIX);
    let exe = std::env::split_paths(&path)
        .filter(|d| d.is_absolute())
        .map(|d| d.join(&name))
        .find(|f| f.is_file())
        .ok_or(FAILED)?;
    let mut child = Command::new(exe)
        .env_clear()
        .args(["-e", include_str!("verify.cjs")])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| FAILED)?;
    let written = child
        .stdin
        .take()
        .ok_or(FAILED)?
        .write_all(records.as_bytes());
    if !child.wait().map_err(|_| FAILED)?.success() || written.is_err() {
        return Err(FAILED);
    }
    Ok(())
}

fn run() -> Checked<u8> {
    let mut args = std::env::args_os().skip(1);
    let digest = args
        .next()
        .and_then(|s| s.into_string().ok())
        .ok_or(USAGE)?;
    let path = args.next().ok_or(USAGE)?;
    if args.next().is_some() || !hex(&digest, 64) || io::stdin().is_terminal() {
        return Err(USAGE);
    }
    if !std::path::Path::new(&path).is_file() {
        return Err(INVALID);
    }
    let roster = read(std::fs::File::open(path).map_err(|_| INVALID)?)?;
    let mut lines = roster.lines();
    let threshold = lines
        .next()
        .and_then(|s| s.strip_prefix("foxwitness-v1\t"))
        .ok_or(INVALID)?;
    let required = threshold.parse::<usize>().map_err(|_| INVALID)?;
    let mut members = BTreeMap::new();
    let mut keys = BTreeSet::new();
    for line in lines {
        let (id, key) = line.split_once('\t').ok_or(INVALID)?;
        if id != format!("reviewer-{:03}", members.len() + 1)
            || !hex(key, 64)
            || !keys.insert(key)
            || members.len() >= 32
        {
            return Err(INVALID);
        }
        members.insert(id, key);
    }
    if required.to_string() != threshold || !(1..=members.len()).contains(&required) {
        return Err(INVALID);
    }
    let raw = read(io::stdin().lock())?;
    let mut signed = String::new();
    let mut seen = BTreeSet::new();
    let (mut approvals, mut rejects) = (0, 0);
    for line in raw.lines() {
        let mut fields = line.split('\t');
        let id = fields.next().ok_or(INVALID)?;
        let key = members.get(id).ok_or(INVALID)?;
        let vote = fields.next().ok_or(INVALID)?;
        match vote {
            "approve" => approvals += 1,
            "reject" => rejects += 1,
            "abstain" => {}
            _ => return Err(INVALID),
        }
        let sig = fields.next().ok_or(INVALID)?;
        if fields.next().is_some() || !hex(sig, 128) || !seen.insert(id) {
            return Err(INVALID);
        }
        signed.push_str(&format!(
            "{key}\t{sig}\tfoxforge-review-v1\t{digest}\t{id}\t{vote}\n"
        ));
    }
    if !signed.is_empty() {
        verify(&signed)?;
    }
    let (result, code) = if rejects > 0 {
        ("blocked", 1)
    } else if seen.len() < members.len() || approvals < required {
        ("hold", 2)
    } else {
        ("review_required", 0)
    };
    writeln!(
        io::stdout().lock(),
        r#"{{"schema":"foxforge.witness.v1","decision":"{result}","authorized":false,"verified":{},"approvals":{approvals},"rejections":{rejects}}}"#,
        seen.len()
    )
    .map_err(|_| FAILED)?;
    Ok(code)
}

fn main() -> ExitCode {
    match run() {
        Ok(code) => code.into(),
        Err(err) => {
            eprintln!("foxforge-witness: {err}");
            ExitCode::from(64)
        }
    }
}
