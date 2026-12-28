//! Explicit watch-only Solana devnet balance query. Never accepts signing material.
#![forbid(unsafe_code)]

#[path = "balance/base58.rs"]
mod base58;

use std::collections::BTreeSet;
use std::io::{self, IsTerminal, Read, Write};
use std::path::PathBuf;
use std::process::{Command, ExitCode, Stdio};

const DEVNET: &str = "https://api.devnet.solana.com";
const SPACE: [char; 4] = [' ', '\r', '\t', '\n'];

fn address() -> Option<String> {
    if io::stdin().is_terminal() {
        return None;
    }
    let mut text = String::new();
    io::stdin().lock().take(47).read_to_string(&mut text).ok()?;
    let input = text
        .strip_suffix("\r\n")
        .or_else(|| text.strip_suffix('\n'));
    let input = input.unwrap_or(&text);
    if !(32..=44).contains(&input.len()) {
        return None;
    }
    let mut bytes = [0u8; 32];
    for ch in input.bytes() {
        let mut carry = base58::ALPHABET.iter().position(|b| *b == ch)? as u16;
        for byte in bytes.iter_mut().rev() {
            carry += u16::from(*byte) * 58;
            *byte = carry as u8;
            carry >>= 8;
        }
        if carry != 0 {
            return None;
        }
    }
    let canonical = base58::encode(&bytes);
    (canonical == input).then_some(canonical)
}

fn query(request: &str) -> Option<String> {
    let curl = std::env::var_os("FOXFORGE_SOLANA_CURL")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/usr/bin/curl"));
    if !curl.is_absolute() {
        return None;
    }
    let mut child = Command::new(curl)
        .env_clear()
        .args(["--disable", "--silent", "--fail", "--globoff"])
        .args(["--proto", "=https", "--noproxy", "*", "--no-location"])
        .args(["--connect-timeout", "5", "--max-time", "15"])
        .args(["--max-filesize", "4096", "--data-binary", "@-"])
        .args(["--header", "Content-Type: application/json"])
        .args(["--write-out", "\n%{response_code}\n%{content_type}"])
        .args(["--url", DEVNET])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let sent = child.stdin.take()?.write_all(request.as_bytes());
    let mut raw = String::new();
    let read = child.stdout.take()?.take(4609).read_to_string(&mut raw);
    if !child.wait().ok()?.success() || sent.is_err() || read.ok()? > 4608 {
        return None;
    }
    let (payload, media) = raw.rsplit_once('\n')?;
    let body = payload.strip_suffix("\n200")?;
    let mime = media.split(';').next()?.trim();
    if body.len() > 4096 || !mime.eq_ignore_ascii_case("application/json") {
        return None;
    }
    Some(body.to_string())
}

// Only the documented getBalance success envelope. Keys may arrive in any order.
struct Reply<'a> {
    text: &'a str,
    slot: Option<u64>,
    lamports: Option<u64>,
}

impl<'a> Reply<'a> {
    fn consume(&mut self, token: char) -> Option<()> {
        self.text = self.text.trim_start_matches(SPACE).strip_prefix(token)?;
        Some(())
    }

    fn string(&mut self) -> Option<&'a str> {
        self.consume('"')?;
        let (value, remaining) = self.text.split_once('"')?;
        self.text = remaining;
        Some(value)
    }

    fn number(&mut self) -> Option<u64> {
        let start = self.text.trim_start_matches(SPACE);
        self.text = start.trim_start_matches(|c: char| c.is_ascii_digit());
        let digits = &start[..start.len() - self.text.len()];
        let value: u64 = digits.parse().ok()?;
        (value.to_string() == digits).then_some(value)
    }

    fn object(&mut self, parent: &str) -> Option<()> {
        self.consume('{')?;
        let mut seen = BTreeSet::new();
        loop {
            let name = self.string()?;
            if !seen.insert(name) {
                return None;
            }
            self.consume(':')?;
            match (parent, name) {
                ("", "jsonrpc") if self.string()? == "2.0" => {}
                ("", "id") if self.number()? == 1 => {}
                ("", "result") | ("result", "context") => self.object(name)?,
                ("result", "value") => self.lamports = Some(self.number()?),
                ("context", "slot") => self.slot = Some(self.number()?),
                ("context", "apiVersion") => {
                    let version = self.string()?;
                    if version.is_empty()
                        || version.len() > 48
                        || !version
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b".-+".contains(&b))
                    {
                        return None;
                    }
                }
                _ => return None,
            }
            if self.consume('}').is_some() {
                break;
            }
            self.consume(',')?;
        }
        (!parent.is_empty() || seen.len() == 3).then_some(())
    }
}

fn run(args: &[String]) -> Option<String> {
    let [flag, commitment] = args else {
        return None;
    };
    if flag != "--live" || !matches!(commitment.as_str(), "confirmed" | "finalized") {
        return None;
    }
    let key = address()?;
    let request = format!(
        r#"{{"jsonrpc":"2.0","id":1,"method":"getBalance","params":["{key}",{{"commitment":"{commitment}"}}]}}"#
    );
    let response = query(&request)?;
    let mut reply = Reply {
        text: &response,
        slot: None,
        lamports: None,
    };
    reply.object("")?;
    if !reply.text.trim_matches(SPACE).is_empty() {
        return None;
    }
    let slot = reply.slot?;
    let lamports = reply.lamports?;
    Some(format!(
        r#"{{"schema":"foxforge.balance.v1","cluster":"devnet","commitment":"{commitment}","slot":"{slot}","lamports":"{lamports}","authorized":false}}"#
    ))
}

fn main() -> ExitCode {
    if let Some(result) = run(&std::env::args().skip(1).collect::<Vec<_>>()) {
        println!("{result}");
        ExitCode::SUCCESS
    } else {
        eprintln!("invalid public address or devnet balance unavailable");
        ExitCode::from(64)
    }
}
