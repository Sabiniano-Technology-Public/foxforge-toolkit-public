//! Validate the subset needed by each query. Never retain native identifiers in reports.
use super::{Result, INVALID, MAX_ROWS};
use std::collections::BTreeSet;

#[derive(Default)]
pub struct Summary {
    pub rows: usize,
    pub failed: usize,
    pub unknown: usize,
    pub inactive: usize,
    pub version: u32,
}

fn decimal(s: &str) -> Result<u32> {
    let n = s.parse::<u32>().map_err(|_| INVALID)?;
    if n.to_string() != s {
        return Err(INVALID);
    }
    Ok(n)
}

fn positive(s: &str) -> Result<u32> {
    decimal(s).and_then(|n| if n > 0 { Ok(n) } else { Err(INVALID) })
}

fn unique<'a>(seen: &mut BTreeSet<&'a str>, key: &'a str) -> Result<()> {
    if key.is_empty() || !seen.insert(key) {
        return Err(INVALID);
    }
    Ok(())
}

fn singleton(summary: &mut Summary) -> Result<()> {
    if summary.rows != 0 {
        return Err(INVALID);
    }
    summary.rows = 1;
    Ok(())
}

fn packages(text: &str, summary: &mut Summary) -> Result<()> {
    let mut seen = BTreeSet::new();
    for line in text.lines() {
        let (name, counts) = line.split_once(": ").ok_or(INVALID)?;
        unique(&mut seen, name)?;
        let (total, missing) = counts.split_once(" total files, ").ok_or(INVALID)?;
        let missing = decimal(missing.strip_suffix(" missing files").ok_or(INVALID)?)?;
        if missing > decimal(total)? || name.contains(char::is_whitespace) {
            return Err(INVALID);
        }
        summary.rows += 1;
        summary.failed += usize::from(missing > 0);
    }
    Ok(())
}

fn wayland(text: &str, summary: &mut Summary) -> Result<()> {
    let mut compositor = false;
    let mut seen = BTreeSet::new();
    for line in text.lines() {
        if line.is_empty() || line.starts_with(char::is_whitespace) {
            continue;
        }
        let declaration = line.strip_prefix("interface: '").ok_or(INVALID)?;
        let (interface, rest) = declaration.split_once("',").ok_or(INVALID)?;
        let (version, name) = rest.split_once(',').ok_or(INVALID)?;
        positive(
            version
                .trim()
                .strip_prefix("version:")
                .ok_or(INVALID)?
                .trim(),
        )?;
        let id = name.trim().strip_prefix("name:").ok_or(INVALID)?.trim();
        positive(id)?;
        unique(&mut seen, id)?;
        if interface == "wl_compositor" {
            compositor = true;
        }
        if interface == "wl_output" {
            summary.rows += 1;
        }
    }
    summary.unknown += usize::from(!compositor);
    Ok(())
}

fn repositories(text: &str, summary: &mut Summary) -> Result<()> {
    let mut lines = text.lines();
    if lines.next() != Some("Package files:") {
        return Err(INVALID);
    }
    let mut seen = BTreeSet::new();
    for line in lines {
        let entry = line.trim();
        if entry == "Pinned packages:" {
            return Ok(());
        }
        if entry.starts_with("release ") || entry.starts_with("origin ") {
            continue;
        }
        let (priority, file) = entry.split_once(' ').ok_or(INVALID)?;
        priority.parse::<i32>().map_err(|_| INVALID)?;
        let file = file.trim();
        if file == "/var/lib/dpkg/status" {
            continue;
        }
        let (url, index) = file.split_once(' ').ok_or(INVALID)?;
        if !index.ends_with("Packages") || !url.contains("://") {
            return Err(INVALID);
        }
        unique(&mut seen, file)?;
        summary.rows += 1;
        if !url.starts_with("https://") {
            summary.unknown += 1;
        }
    }
    // A truncated policy listing cannot establish how many indexes were read.
    Err(INVALID)
}

fn images(text: &str, summary: &mut Summary) -> Result<()> {
    let mut booted = false;
    let mut seen = BTreeSet::new();
    for line in text.lines() {
        if line.starts_with("    ") {
            continue;
        }
        let row = if let Some(rest) = line.strip_prefix("* ") {
            if booted {
                return Err(INVALID);
            }
            booted = true;
            rest
        } else {
            line.strip_prefix("  ").ok_or(INVALID)?
        };
        let mut fields = row.split_ascii_whitespace();
        fields.next().ok_or(INVALID)?;
        let deployment = fields.next().ok_or(INVALID)?;
        let (hash, serial) = deployment.split_once('.').ok_or(INVALID)?;
        if hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(INVALID);
        }
        decimal(serial)?;
        unique(&mut seen, deployment)?;
        summary.rows += 1;
    }
    summary.unknown += usize::from(!booted);
    Ok(())
}

fn nix_path(line: &str) -> Result<()> {
    let path = line.strip_prefix("/nix/store/").ok_or(INVALID)?;
    let (hash, name) = path.split_once('-').ok_or(INVALID)?;
    if hash.len() != 32
        || !hash
            .bytes()
            .all(|b| b"0123456789abcdfghijklmnpqrsvwxyz".contains(&b))
        || name.is_empty()
        || name.contains(['/', ' ', '\t'])
    {
        return Err(INVALID);
    }
    Ok(())
}

fn caches(text: &str, summary: &mut Summary) -> Result<()> {
    if text.lines().count() > 1 {
        return Err(INVALID);
    }
    let mut seen = BTreeSet::new();
    for url in text.split_ascii_whitespace() {
        let (scheme, location) = url.split_once("://").ok_or(INVALID)?;
        if location.is_empty() || location.contains('@') {
            return Err(INVALID);
        }
        unique(&mut seen, url)?;
        summary.rows += 1;
        if scheme != "https" {
            summary.unknown += 1;
        }
    }
    Ok(())
}

fn statuses(query: &str, text: &str, summary: &mut Summary) -> Result<()> {
    let mut seen = BTreeSet::new();
    for line in text.lines().map(str::trim) {
        if line.is_empty() {
            return Err(INVALID);
        }
        match query {
            "win-services" => match line {
                "Running" => {}
                "Stopped" | "Paused" => summary.inactive += 1,
                "StartPending" | "StopPending" | "ContinuePending" | "PausePending" => {
                    summary.unknown += 1
                }
                _ => return Err(INVALID),
            },
            "win-devices" => match line.to_ascii_uppercase().as_str() {
                "OK" => {}
                "UNKNOWN" => summary.unknown += 1,
                "ERROR" | "DEGRADED" => summary.failed += 1,
                _ => return Err(INVALID),
            },
            "mac-keychains" => {
                let key = line
                    .strip_prefix("\"/")
                    .and_then(|s| s.strip_suffix('"'))
                    .ok_or(INVALID)?;
                unique(&mut seen, key)?;
            }
            "debian-packages" => match line {
                "installed" => {}
                "config-files" | "not-installed" => summary.inactive += 1,
                "half-installed" | "half-configured" => summary.failed += 1,
                "triggers-pending" | "triggers-awaited" | "unpacked" => summary.unknown += 1,
                _ => return Err(INVALID),
            },
            "debian-vms" | "freebsd-jails" => {
                positive(line)?;
                unique(&mut seen, line)?;
            }
            "arch-rollback" => {
                let (flags, path) = line.split_once(' ').ok_or(INVALID)?;
                if flags.len() != 6
                    || !flags.bytes().all(|b| b".+-ctpugxa".contains(&b))
                    || !path.trim_start().starts_with('/')
                {
                    return Err(INVALID);
                }
                unique(&mut seen, path)?;
            }
            "arch-snapshots" => {
                let id = line.trim_end_matches(['+', '-', '*']);
                if line.len() - id.len() > 1 {
                    return Err(INVALID);
                }
                unique(&mut seen, id)?;
                if decimal(id)? == 0 {
                    continue;
                }
            }
            "freebsd-pools" => match line {
                "ONLINE" => {}
                "DEGRADED" | "FAULTED" | "UNAVAIL" | "OFFLINE" | "REMOVED" | "SUSPENDED" => {
                    summary.failed += 1
                }
                _ => return Err(INVALID),
            },
            "nix-store" => {
                nix_path(line)?;
                unique(&mut seen, line)?;
            }
            _ => return Err(INVALID),
        }
        summary.rows += 1;
    }
    Ok(())
}

fn single(query: &str, text: &str, summary: &mut Summary) -> Result<()> {
    for line in text.lines() {
        if query == "freebsd-pf" && !line.starts_with("Status:") {
            continue;
        }
        singleton(summary)?;
        match query {
            "win-build" => summary.version = positive(line)?,
            "mac-version" => {
                let mut parts = line.split('.');
                summary.version = positive(parts.next().ok_or(INVALID)?)?;
                decimal(parts.next().ok_or(INVALID)?)?;
                if let Some(patch) = parts.next() {
                    decimal(patch)?;
                }
                if parts.next().is_some() {
                    return Err(INVALID);
                }
            }
            "rhel-policy" => match line {
                "Enforcing" => {}
                "Permissive" | "Disabled" => summary.failed += 1,
                _ => return Err(INVALID),
            },
            "freebsd-pf" => match line.split_ascii_whitespace().nth(1) {
                Some("Enabled") => {}
                Some("Disabled") => summary.failed += 1,
                _ => return Err(INVALID),
            },
            "nix-eval" => match line {
                "\"x86_64-linux\"" | "\"aarch64-linux\"" | "\"i686-linux\"" => {}
                "\"riscv64-linux\"" => {}
                _ => return Err(INVALID),
            },
            "minix-runtime" => match line {
                "MINIX3 runtime=ok pipe=ok" => summary.version = 3,
                "MINIX3 runtime=ok pipe=failed" => summary.failed += 1,
                _ => return Err(INVALID),
            },
            _ => return Err(INVALID),
        }
    }
    Ok(())
}

pub fn parse(query: &str, text: &str) -> Result<Summary> {
    if text.lines().count() > MAX_ROWS || text.lines().any(|line| line.len() > 65536) {
        return Err(INVALID);
    }
    let mut summary = Summary::default();
    match query {
        // Only reachable from --live after a successful process exit and empty stderr.
        "mac-signature" if text.is_empty() => summary.rows = 1,
        "mac-signature" => return Err(INVALID),
        "arch-packages" => packages(text, &mut summary)?,
        "wayland-outputs" => wayland(text, &mut summary)?,
        "debian-repos" => repositories(text, &mut summary)?,
        "rhel-images" => images(text, &mut summary)?,
        "nix-caches" => caches(text, &mut summary)?,
        "win-build" | "mac-version" | "freebsd-pf" | "rhel-policy" | "nix-eval"
        | "minix-runtime" => single(query, text, &mut summary)?,
        _ => statuses(query, text, &mut summary)?,
    }
    Ok(summary)
}
