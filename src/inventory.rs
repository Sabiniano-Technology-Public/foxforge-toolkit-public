//! Explicit offline projections. Keep identities and free-form fields out of reports.
use std::collections::{BTreeMap, BTreeSet};

use foxforge::{Decision, MAX_BYTES};

const USAGE: &str = "inventory FORMAT [--expect ROWS] [--window CAPTURED AS_OF MAX_AGE] [--compare | --expect-active N] < export";
const INVALID: &str = "invalid inventory projection (see docs/inventory.md)";
type Parsed<T> = Result<T, &'static str>;

pub fn run(args: &[String]) -> Parsed<(String, u8)> {
    let (format, flags) = args.split_first().ok_or(USAGE)?;
    let options: Vec<_> = flags.iter().map(String::as_str).collect();
    assess(format, &options, &super::read_snapshot()?)
}

struct Summary {
    rows: usize,
    incomplete: bool,
    mismatch: bool,
    metrics: String,
}

impl Summary {
    fn complete(rows: usize, metrics: String) -> Self {
        Self {
            rows,
            incomplete: false,
            mismatch: false,
            metrics,
        }
    }
}

fn uint(s: &str) -> Parsed<u64> {
    if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
        return Err(INVALID);
    }
    s.parse().map_err(|_| INVALID)
}

fn assess(format: &str, flags: &[&str], raw: &str) -> Parsed<(String, u8)> {
    let mut expected = None;
    let mut active = None;
    let mut compare = false;
    let states_only = matches!(format, "aws" | "azure" | "ad" | "entra");
    let software = matches!(
        format,
        "pacman" | "dpkg" | "rpm" | "nix" | "pkg" | "pkgutil" | "hotfix"
    );
    let mut age = "unchecked";
    let mut opts = flags.iter();
    let positive = |s: Option<&&str>| uint(s.ok_or(USAGE)?).ok().filter(|&n| n > 0).ok_or(USAGE);
    while let Some(option) = opts.next() {
        match *option {
            "--expect" if expected.is_none() => expected = Some(positive(opts.next())?),
            "--compare" if software && !compare => compare = true,
            "--expect-active" if states_only && active.is_none() => {
                active = Some(uint(opts.next().ok_or(USAGE)?)?);
            }
            "--window" if age == "unchecked" => {
                let captured = positive(opts.next())?;
                let as_of = positive(opts.next())?;
                let limit = positive(opts.next())?;
                age = match as_of.checked_sub(captured) {
                    None => "future",
                    Some(elapsed) if elapsed > limit => "stale",
                    Some(_) => "in_window",
                };
            }
            _ => return Err(USAGE),
        }
    }
    if active.is_some_and(|n| n > MAX_BYTES as u64 || expected.is_some_and(|total| n > total)) {
        return Err(USAGE);
    }
    if raw.len() > MAX_BYTES {
        return Err(INVALID);
    }
    let input = raw.strip_prefix('\u{feff}').unwrap_or(raw);
    let lines: Vec<_> = input.lines().collect();
    if lines.is_empty()
        || lines.iter().any(|s| {
            s.is_empty() || s.len() > 1024 || !s.bytes().all(|b| matches!(b, b'\t' | 32..=126))
        })
    {
        return Err(INVALID);
    }
    // Only the enumerated format strings are reflected in JSON.
    let summary = match format {
        _ if states_only => states(format, &lines, active)?,
        "linux" | "nixos" => release(format, &lines)?,
        "macos" | "freebsd" | "minix" => version(format, &lines)?,
        "windows" => windows(&lines)?,
        "meminfo" => memory(&lines)?,
        _ if compare => compare_packages(format, &lines)?,
        _ if software => packages(format, &lines)?,
        _ => return Err(USAGE),
    };
    let rows = summary.rows;
    let mismatch = summary.mismatch || expected.is_some_and(|n| n != rows as u64);
    let expected = expected.map_or_else(|| "null".to_owned(), |n| n.to_string());
    let decision = if mismatch || summary.incomplete || matches!(age, "future" | "stale") {
        Decision::Hold
    } else {
        Decision::ReviewRequired
    };
    let body = format!(
        concat!(
            r#"{{"schema":"foxforge.inventory.v1","format":"{}","authorized":false,"#,
            r#""decision":"{}","rows":{},"expected_rows":{},"freshness":"{}","#,
            r#""incomplete":{},"metrics":{{{}}}}}"#
        ),
        format,
        decision.name(),
        rows,
        expected,
        age,
        summary.incomplete,
        summary.metrics
    );
    Ok((body, super::exit_status(decision)))
}

// The accepted CSV projections contain no commas, escaped quotes or newlines in values.
fn field(s: &str) -> Parsed<&str> {
    let value = match s.strip_prefix('"') {
        Some(start) => start.strip_suffix('"').ok_or(INVALID)?,
        None => s,
    };
    if value.contains(['"', ',']) {
        return Err(INVALID);
    }
    Ok(value)
}

fn states(format: &str, lines: &[&str], expected: Option<u64>) -> Parsed<Summary> {
    let directory = matches!(format, "ad" | "entra");
    let data = if directory {
        let header = if format == "ad" {
            "Enabled"
        } else {
            "AccountEnabled"
        };
        if lines.len() < 2 || !field(lines[0])?.eq_ignore_ascii_case(header) {
            return Err(INVALID);
        }
        &lines[1..]
    } else {
        lines
    };
    let (mut active, mut unknown) = (0, 0);
    for &line in data {
        match (format, field(line)?) {
            ("ad" | "entra", s) if s.eq_ignore_ascii_case("true") => active += 1,
            ("ad" | "entra", s) if s.eq_ignore_ascii_case("false") => {}
            ("ad" | "entra", "" | "null") | ("azure", "VM unknown") | ("aws", "None") => {
                unknown += 1
            }
            ("aws", "running") | ("azure", "VM running") => active += 1,
            ("aws", "pending" | "stopping" | "stopped" | "shutting-down" | "terminated")
            | (
                "azure",
                "VM starting" | "VM stopping" | "VM stopped" | "VM deallocating" | "VM deallocated",
            ) => {}
            _ => return Err(INVALID),
        }
    }
    let rows = data.len();
    let (yes, no) = if directory {
        ("enabled", "disabled")
    } else {
        ("running", "not_running")
    };
    let other = rows - active - unknown;
    let mut metrics = format!(r#""{yes}":{active},"{no}":{other},"unknown":{unknown}"#);
    if let Some(n) = expected {
        metrics.push_str(&format!(r#","expected_active":{n}"#));
    }
    Ok(Summary {
        rows,
        incomplete: unknown > 0,
        mismatch: expected.is_some_and(|n| n != active as u64),
        metrics,
    })
}

fn parts(version: &str) -> Parsed<Vec<u64>> {
    let parts = version.split('.').map(uint).collect::<Parsed<Vec<_>>>()?;
    if parts.len() > 4 || parts[0] == 0 || parts.iter().any(|&p| p > 999_999) {
        return Err(INVALID);
    }
    Ok(parts)
}

fn windows(lines: &[&str]) -> Parsed<Summary> {
    fn columns(line: &str) -> Parsed<[&str; 3]> {
        let mut cells = line.split(',');
        let mut next = || field(cells.next().ok_or(INVALID)?);
        let result = [next()?, next()?, next()?];
        if cells.next().is_some() {
            return Err(INVALID);
        }
        Ok(result)
    }
    if lines.len() < 2 || columns(lines[0])? != ["Version", "BuildNumber", "OSArchitecture"] {
        return Err(INVALID);
    }
    let mut builds = BTreeSet::new();
    let mut wide = 0;
    for line in &lines[1..] {
        let [version, number, arch] = columns(line)?;
        let version = parts(version)?;
        let build = uint(number)?;
        if version.len() != 3 || version[2] != build || build == 0 {
            return Err(INVALID);
        }
        builds.insert(build);
        match arch {
            "64-bit" => wide += 1,
            "32-bit" => {}
            _ => return Err(INVALID),
        }
    }
    let metrics = format!(r#""distinct_builds":{},"os_64_bit":{wide}"#, builds.len());
    Ok(Summary::complete(lines.len() - 1, metrics))
}

fn version(format: &str, lines: &[&str]) -> Parsed<Summary> {
    let [line] = lines else { return Err(INVALID) };
    let value = match format {
        "macos" => *line,
        "freebsd" => line.strip_prefix("FreeBSD ").ok_or(INVALID)?,
        _ => {
            let (os, release) = line.split_once(' ').ok_or(INVALID)?;
            if !os.eq_ignore_ascii_case("minix") {
                return Err(INVALID);
            }
            release
        }
    };
    let numeric = if format == "freebsd" {
        let (release, suffix) = value.split_once('-').ok_or(INVALID)?;
        if let Some(patch) = suffix.strip_prefix("RELEASE-p") {
            uint(patch)?;
        } else if !matches!(suffix, "RELEASE" | "STABLE" | "CURRENT") {
            return Err(INVALID);
        }
        release
    } else {
        value
    };
    let version = parts(numeric)?;
    if version.len() < 2 {
        return Err(INVALID);
    }
    Ok(Summary::complete(
        1,
        format!(r#""major":{},"minor":{}"#, version[0], version[1]),
    ))
}

fn release(format: &str, lines: &[&str]) -> Parsed<Summary> {
    let mut fields = BTreeMap::new();
    for line in lines {
        let (k, v) = line.split_once('=').ok_or(INVALID)?;
        if !matches!(k, "ID" | "VERSION_ID") || fields.insert(k, field(v)?).is_some() {
            return Err(INVALID);
        }
    }
    let family = match fields.get("ID").copied().ok_or(INVALID)? {
        "nixos" => "nixos",
        _ if format == "nixos" => return Err(INVALID),
        s @ ("arch" | "debian" | "ubuntu" | "rhel" | "fedora" | "centos" | "rocky"
        | "almalinux") => s,
        _ => return Err(INVALID),
    };
    let major = match fields.get("VERSION_ID") {
        Some(v) => parts(v)?[0].to_string(),
        None if family == "arch" => "null".to_owned(),
        None => return Err(INVALID),
    };
    Ok(Summary::complete(
        1,
        format!(r#""family":"{family}","major":{major}"#),
    ))
}

fn memory(lines: &[&str]) -> Parsed<Summary> {
    let mut values = BTreeMap::new();
    for line in lines {
        let mut columns = line.split_ascii_whitespace();
        let key = columns.next().ok_or(INVALID)?;
        let size = uint(columns.next().ok_or(INVALID)?)?;
        if !matches!(key, "MemTotal:" | "MemAvailable:")
            || columns.next() != Some("kB")
            || columns.next().is_some()
            || values.insert(key, size).is_some()
        {
            return Err(INVALID);
        }
    }
    let total = *values.get("MemTotal:").ok_or(INVALID)?;
    let available = *values.get("MemAvailable:").ok_or(INVALID)?;
    if total == 0 || available > total {
        return Err(INVALID);
    }
    let percent = u128::from(available) * 100 / u128::from(total);
    Ok(Summary::complete(
        1,
        format!(r#""available_percent":{percent}"#),
    ))
}

fn token(s: &str) -> bool {
    (1..=256).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"+-_.:~@^".contains(&b))
}

fn compare_packages(format: &str, lines: &[&str]) -> Parsed<Summary> {
    let mut snapshots = lines.split(|line| *line == "---");
    let before = snapshots.next().ok_or(INVALID)?;
    let after = snapshots.next().ok_or(INVALID)?;
    if before.is_empty() || after.is_empty() || snapshots.next().is_some() {
        return Err(INVALID);
    }
    let baseline = packages(format, before)?;
    let mut current = packages(format, after)?;
    let prior: BTreeSet<_> = before.iter().copied().collect();
    let retained = after.iter().filter(|row| prior.contains(**row)).count();
    let added = current.rows - retained;
    let removed = baseline.rows - retained;
    current.mismatch = added > 0 || removed > 0;
    current.incomplete |= baseline.incomplete;
    current.metrics.push_str(&format!(
        r#","retained":{retained},"added":{added},"removed":{removed},"baseline_incomplete":{}"#,
        baseline.incomplete
    ));
    Ok(current)
}

fn packages(format: &str, lines: &[&str]) -> Parsed<Summary> {
    let mut unique = BTreeSet::new();
    let mut names = BTreeSet::new();
    let mut installed = 0;
    let mut partial = 0;
    for &line in lines {
        if !unique.insert(line) {
            return Err(INVALID);
        }
        if format == "hotfix" {
            let id = line.strip_prefix("KB").ok_or(INVALID)?;
            if !(4..=10).contains(&id.len()) || id.starts_with('0') || uint(id).is_err() {
                return Err(INVALID);
            }
            continue;
        }
        if format == "pkgutil" {
            if line.len() > 256
                || !line.contains('.')
                || line.split('.').any(str::is_empty)
                || !line
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
            {
                return Err(INVALID);
            }
            continue;
        }
        if format == "nix" {
            let (hash, name) = line
                .strip_prefix("/nix/store/")
                .and_then(|s| s.split_once('-'))
                .ok_or(INVALID)?;
            if hash.len() != 32
                || !hash
                    .bytes()
                    .all(|b| b"0123456789abcdfghijklmnpqrsvwxyz".contains(&b))
                || !token(name)
            {
                return Err(INVALID);
            }
            continue;
        }
        let delimiter = if format == "pacman" { ' ' } else { '\t' };
        let mut cols = line.split(delimiter);
        let name = cols.next().filter(|n| token(n)).ok_or(INVALID)?;
        if !names.insert(name) && format != "rpm" {
            return Err(INVALID);
        }
        let version = cols.next().ok_or(INVALID)?;
        let state = cols.next();
        let absent = format == "dpkg" && state == Some("not-installed") && version.is_empty();
        let valid = match version.split_once(',') {
            Some((v, epoch)) => format == "pkg" && token(v) && uint(epoch).is_ok(),
            None => token(version),
        };
        if version.len() > 256 || (!absent && !valid) {
            return Err(INVALID);
        }
        match (format, state) {
            ("dpkg", Some("installed")) | ("pacman" | "pkg", None) => installed += 1,
            ("dpkg", Some("config-files" | "not-installed")) => {}
            (
                "dpkg",
                Some(
                    "unpacked" | "half-installed" | "half-configured" | "triggers-awaited"
                    | "triggers-pending",
                ),
            ) => partial += 1,
            ("rpm", Some(arch)) if token(arch) => installed += 1,
            _ => return Err(INVALID),
        }
        if cols.next().is_some() {
            return Err(INVALID);
        }
    }
    let metrics = match format {
        "nix" => format!(r#""store_paths":{}"#, lines.len()),
        "hotfix" => format!(r#""hotfixes":{}"#, lines.len()),
        "pkgutil" => format!(r#""receipts":{}"#, lines.len()),
        _ => format!(
            r#""distinct_names":{},"installed":{installed},"partial":{partial}"#,
            names.len()
        ),
    };
    Ok(Summary {
        rows: lines.len(),
        incomplete: partial > 0,
        mismatch: false,
        metrics,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aggregate_without_identifiers() {
        for (format, raw, metric) in [
            (
                "aws",
                include_str!("../examples/inventory/aws.txt"),
                r#""running":2"#,
            ),
            ("azure", "VM running\nVM deallocated", r#""running":1"#),
            ("ad", "Enabled\ntrue\nfalse", r#""enabled":1"#),
            (
                "entra",
                include_str!("../examples/inventory/entra.csv"),
                r#""enabled":2"#,
            ),
            (
                "windows",
                include_str!("../examples/inventory/windows.csv"),
                r#""distinct_builds":2"#,
            ),
            ("macos", "15.2.1\n", r#""major":15"#),
            (
                "linux",
                include_str!("../examples/inventory/linux.txt"),
                r#""family":"debian""#,
            ),
            ("linux", "ID=arch", r#""family":"arch""#),
            ("nixos", "ID=nixos\nVERSION_ID=\"24.11\"", r#""major":24"#),
            ("minix", "Minix 3.3.0", r#""major":3"#),
            ("freebsd", "FreeBSD 14.2-RELEASE-p2", r#""major":14"#),
            (
                "meminfo",
                "MemTotal:  1024 kB\nMemAvailable: 256 kB",
                r#""available_percent":25"#,
            ),
            (
                "pacman",
                "demo 1.2.3-1\nkit 2:1.0-2",
                r#""distinct_names":2"#,
            ),
            ("dpkg", "demo:amd64\t1~beta1\tinstalled", r#""installed":1"#),
            ("rpm", "demo\t1.0-2.el9\tx86_64", r#""installed":1"#),
            (
                "nix",
                "/nix/store/00000000000000000000000000000000-demo",
                r#""store_paths":1"#,
            ),
        ] {
            let (body, code) = assess(format, &[], raw).unwrap();
            assert_eq!(code, 0, "{format}");
            assert!(body.contains(metric), "{format}");
            assert!(body.contains(r#""authorized":false"#));
            assert!(!body.contains("demo"));
        }
    }

    #[test]
    fn bounded_and_strict() {
        for (format, raw) in [
            ("ad", "Enabled,Name\nTrue,example"),
            ("ad", "Enabled\n\"true"),
            ("entra", "AccountEnabled\n"),
            ("aws", "running\n\nstopped"),
            ("azure", "running"),
            (
                "windows",
                "Version,BuildNumber,OSArchitecture\n10.0.123,124,64-bit",
            ),
            ("linux", "ID=arch\nID=fedora"),
            ("linux", "ID=ubuntu\nSOURCE=example"),
            ("linux", "ID=$(example)"),
            ("meminfo", "MemTotal: 10 kB\nMemAvailable: 12 kB"),
            ("nixos", "ID=debian"),
            ("nix", "/nix/store/example"),
            ("freebsd", "Minix 3.2"),
            ("macos", "15..1"),
            ("dpkg", "demo\t1\tinstalled\nunknown"),
            ("pacman", "demo 1\ndemo 1"),
            ("rpm", "demo\t1\tarch\textra"),
            ("aws", "running\0"),
        ] {
            assert_eq!(assess(format, &[], raw), Err(INVALID), "{format}");
        }
        assert!(assess("aws", &[], &"running\n".repeat(8193)).is_err());
    }

    #[test]
    fn distinguish_missing_from_invalid() {
        assert_eq!(assess("aws", &["--expect", "4"], "running").unwrap().1, 2);
        assert_eq!(
            assess("aws", &["--window", "10", "11", "1"], "running")
                .unwrap()
                .1,
            0
        );
        for args in [["--window", "10", "20", "1"], ["--window", "20", "10", "1"]] {
            assert_eq!(assess("aws", &args, "running").unwrap().1, 2);
        }
        for args in [
            &["--window", "0", "10", "10"][..],
            &["--window", "10", "11"],
            &["--expect", "1", "--expect", "1"],
            &["--extra"],
        ] {
            assert!(assess("aws", args, "running").is_err());
        }
        assert_eq!(
            assess("ad", &[], "\u{feff}Enabled\r\n\"\"\r\n").unwrap().1,
            2
        );
        assert_eq!(assess("azure", &[], "VM unknown").unwrap().1, 2);
        assert_eq!(assess("dpkg", &[], "demo\t1\tunpacked").unwrap().1, 2);
    }
}
