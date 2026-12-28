//! Opt-in, read-only Linux evidence. No subprocesses, network or arbitrary file paths.
#![forbid(unsafe_code)]

use std::collections::BTreeSet;
use std::fs::File;
use std::io::{self, IsTerminal, Read, Write};
use std::process::ExitCode;

type Parsed<T> = Result<T, &'static str>;
const USAGE: &str = "foxforge-endpoint --stdin|--local linux|meminfo|dpkg|tpm [--projection]";
const INVALID: &str = "invalid, incomplete or unsupported endpoint evidence";
const UNAVAILABLE: &str = "unable to read the selected endpoint evidence";

fn read(reader: impl Read, limit: usize) -> Parsed<String> {
    let mut data = String::new();
    reader
        .take(limit as u64 + 1)
        .read_to_string(&mut data)
        .map_err(|_| UNAVAILABLE)?;
    if data.is_empty() || data.len() > limit || data.contains('\0') {
        return Err(INVALID);
    }
    let normalized = data.replace("\r\n", "\n");
    if normalized.contains('\r') || normalized.lines().any(|line| line.len() > 65536) {
        return Err(INVALID);
    }
    Ok(normalized)
}

fn local(path: &str, limit: usize) -> Parsed<String> {
    if !cfg!(target_os = "linux") {
        return Err("local mode requires Linux");
    }
    let file = match File::open(path) {
        Err(e) if path == "/etc/os-release" && e.kind() == io::ErrorKind::NotFound => {
            File::open("/usr/lib/os-release")
        }
        other => other,
    }
    .map_err(|_| UNAVAILABLE)?;
    read(file, limit)
}

fn report(source: &str, metrics: &str, hold: bool) -> (String, u8) {
    let decision = if hold { "hold" } else { "review_required" };
    let body = format!(
        r#"{{"schema":"foxforge.endpoint.v1","source":"{source}","authorized":false,"decision":"{decision}","metrics":{{{metrics}}}}}"#
    );
    (body, if hold { 2 } else { 0 })
}

fn number(s: &str) -> Parsed<u64> {
    if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
        return Err(INVALID);
    }
    s.parse().map_err(|_| INVALID)
}

fn memory(raw: &str, projection: bool) -> Parsed<(String, u8)> {
    let (mut total, mut available) = (None, None);
    for line in raw.lines() {
        let (key, value) = line.split_once(':').ok_or(INVALID)?;
        let slot = match key {
            "MemTotal" => &mut total,
            "MemAvailable" => &mut available,
            _ => continue,
        };
        let mut parts = value.split_ascii_whitespace();
        let kb = number(parts.next().ok_or(INVALID)?)?;
        if slot.replace(kb).is_some() || parts.next() != Some("kB") || parts.next().is_some() {
            return Err(INVALID);
        }
    }
    let (total, available) = (total.ok_or(INVALID)?, available.ok_or(INVALID)?);
    if total == 0 || available > total {
        return Err(INVALID);
    }
    if projection {
        return Ok((
            format!("MemTotal: {total} kB\nMemAvailable: {available} kB"),
            0,
        ));
    }
    let percent = u128::from(available) * 100 / u128::from(total);
    let metrics = format!(r#""available_percent":{percent}"#);
    Ok(report("meminfo", &metrics, false))
}

fn release(raw: &str, projection: bool) -> Parsed<(String, u8)> {
    let (mut id, mut version) = (None, None);
    for line in raw.lines() {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (key, text) = line.split_once('=').ok_or(INVALID)?;
        let slot = match key {
            "ID" => &mut id,
            "VERSION_ID" => &mut version,
            _ => continue,
        };
        let value = match text.chars().next() {
            Some(q @ ('"' | '\'')) => text[1..].strip_suffix(q).ok_or(INVALID)?,
            _ => text,
        };
        if slot.replace(value).is_some() {
            return Err(INVALID);
        }
    }
    let family = id.ok_or(INVALID)?;
    let supported = [
        "arch",
        "debian",
        "ubuntu",
        "rhel",
        "fedora",
        "centos",
        "rocky",
        "almalinux",
        "nixos",
    ];
    if !supported.contains(&family) {
        return Err(INVALID);
    }
    let mut fields = format!("ID={family}");
    let major = match version {
        Some(value) if value.len() <= 64 => {
            let parts: Vec<_> = value.split('.').map(number).collect::<Parsed<_>>()?;
            if parts.len() > 4 || parts[0] == 0 || parts.iter().any(|&n| n > 999999) {
                return Err(INVALID);
            }
            fields.push_str(&format!("\nVERSION_ID={value}"));
            parts[0].to_string()
        }
        None if family == "arch" => "null".into(),
        _ => return Err(INVALID),
    };
    if projection {
        return Ok((fields, 0));
    }
    let metrics = format!(r#""family":"{family}","major":{major}"#);
    Ok(report("linux", &metrics, false))
}

fn package_key(value: &str) -> Parsed<&str> {
    if !(1..=256).contains(&value.len())
        || !value.as_bytes()[0].is_ascii_alphanumeric()
        || !value
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"+.-".contains(&b))
    {
        return Err(INVALID);
    }
    Ok(value)
}

fn packages(raw: &str) -> Parsed<(String, u8)> {
    let mut seen = BTreeSet::new();
    let (mut installed, mut partial, mut reinstall, mut held) = (0, 0, 0, 0);
    for paragraph in raw.split("\n\n").filter(|s| !s.trim().is_empty()) {
        let (mut name, mut arch, mut status) = (None, None, None);
        let mut continuation = false;
        for line in paragraph.trim_matches('\n').lines() {
            if line.starts_with([' ', '\t']) {
                if !continuation {
                    return Err(INVALID);
                }
                continue;
            }
            let (key, value) = line.split_once(':').ok_or(INVALID)?;
            continuation = false;
            let slot = if key.eq_ignore_ascii_case("Package") {
                &mut name
            } else if key.eq_ignore_ascii_case("Architecture") {
                &mut arch
            } else if key.eq_ignore_ascii_case("Status") {
                &mut status
            } else {
                continuation = true;
                continue;
            };
            if slot.replace(value.trim_ascii()).is_some() {
                return Err(INVALID);
            }
        }
        let key = (
            package_key(name.ok_or(INVALID)?)?,
            package_key(arch.ok_or(INVALID)?)?,
        );
        if !seen.insert(key) || seen.len() > 65536 {
            return Err(INVALID);
        }
        let mut fields = status.ok_or(INVALID)?.split_ascii_whitespace();
        match fields.next() {
            Some("hold") => held += 1,
            Some("install" | "deinstall" | "purge" | "unknown") => {}
            _ => return Err(INVALID),
        }
        match fields.next() {
            Some("reinstreq") => reinstall += 1,
            Some("ok") => {}
            _ => return Err(INVALID),
        }
        match fields.next() {
            Some("installed") => installed += 1,
            Some("not-installed" | "config-files") => {}
            Some(
                "unpacked" | "half-installed" | "half-configured" | "triggers-awaited"
                | "triggers-pending",
            ) => partial += 1,
            _ => return Err(INVALID),
        }
        if fields.next().is_some() {
            return Err(INVALID);
        }
    }
    let rows = seen.len();
    if rows == 0 {
        return Err(INVALID);
    }
    let metrics = format!(
        r#""rows":{rows},"installed":{installed},"partial":{partial},"reinstall_required":{reinstall},"selection_held":{held}"#
    );
    Ok(report("dpkg", &metrics, partial > 0 || reinstall > 0))
}

fn tpm(raw: &str) -> Parsed<(String, u8)> {
    let major = raw.strip_suffix('\n').unwrap_or(raw);
    if !matches!(major, "1" | "2") {
        return Err(INVALID);
    }
    Ok(report("tpm", &format!(r#""major":{major}"#), false))
}

fn run() -> Parsed<(String, u8)> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let [mode, format, flags @ ..] = args.as_slice() else {
        return Err(USAGE);
    };
    let projection = match flags {
        [] => false,
        [f] if f == "--projection" => true,
        _ => return Err(USAGE),
    };
    let input = |path, limit| match mode.to_str() {
        Some("--stdin") if !io::stdin().is_terminal() => read(io::stdin().lock(), limit),
        Some("--local") => local(path, limit),
        _ => Err(USAGE),
    };
    match format.to_str() {
        Some("meminfo") => memory(&input("/proc/meminfo", 65536)?, projection),
        Some("linux") => release(&input("/etc/os-release", 65536)?, projection),
        Some("tpm") if !projection => tpm(&input("/sys/class/tpm/tpm0/tpm_version_major", 3)?),
        Some("dpkg") if !projection => packages(&input("/var/lib/dpkg/status", 16 * 1024 * 1024)?),
        _ => Err(USAGE),
    }
}

fn main() -> ExitCode {
    match run() {
        Ok((body, code)) if writeln!(io::stdout().lock(), "{body}").is_ok() => ExitCode::from(code),
        Ok(_) => ExitCode::from(64),
        Err(msg) => {
            eprintln!("foxforge-endpoint: {msg}");
            ExitCode::from(64)
        }
    }
}
