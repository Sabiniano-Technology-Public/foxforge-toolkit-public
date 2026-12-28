//! Review declared handles, access requests and votes. Nothing is resolved or signed.
use foxforge::{Decision, MAX_BYTES};
use std::collections::BTreeSet;
use std::str::Lines;

const USAGE: &str = "usage: foxforge policy refs|access|quorum < evidence.tsv";
const INVALID: &str = "invalid policy evidence (see docs/policy.md)";
type Parsed<T> = Result<T, &'static str>;

pub fn run(args: &[String]) -> Parsed<(String, u8)> {
    let [mode] = args else { return Err(USAGE) };
    assess(mode, &super::read_snapshot()?)
}

fn assess(mode: &str, raw: &str) -> Parsed<(String, u8)> {
    if raw.len() > MAX_BYTES || raw.lines().any(|line| line.len() > 256) {
        return Err(INVALID);
    }
    let mut lines = raw.lines();
    let header: Vec<_> = lines.next().ok_or(INVALID)?.split('\t').collect();
    let (decision, metrics) = match (mode, header.as_slice()) {
        ("refs", ["foxrefs-v1", n]) => requests(lines, count(n)?, true)?,
        ("access", ["foxaccess-v1", n]) => requests(lines, count(n)?, false)?,
        ("quorum", ["foxquorum-v1", change, size, threshold, ballots]) => {
            let expected = if *ballots == "0" { 0 } else { count(ballots)? };
            quorum(lines, change, count(size)?, count(threshold)?, expected)?
        }
        ("refs" | "access" | "quorum", _) => return Err(INVALID),
        _ => return Err(USAGE),
    };
    let body = format!(
        r#"{{"schema":"foxforge.policy.v1","mode":"{}","decision":"{}","authorized":false,{}}}"#,
        mode,
        decision.name(),
        metrics
    );
    Ok((body, super::exit_status(decision)))
}

fn count(s: &str) -> Parsed<usize> {
    let n = s.parse::<usize>().map_err(|_| INVALID)?;
    (n.to_string() == s && (1..=256).contains(&n))
        .then_some(n)
        .ok_or(INVALID)
}

fn label(s: &str) -> bool {
    (1..=24).contains(&s.len())
        && s.as_bytes()[0].is_ascii_lowercase()
        && !s.ends_with('-')
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

// These are toolkit-local handle shapes, never URLs to fetch.
fn handle(uri: &str) -> bool {
    let Some((kind, path)) = uri.split_once("://") else {
        return false;
    };
    let Some((scope, item)) = path.split_once('/') else {
        return false;
    };
    label(scope)
        && match kind {
            "openbao" => item
                .split_once('#')
                .is_some_and(|(key, field)| label(key) && label(field)),
            "kms" => item.strip_prefix("alias/").is_some_and(label),
            "keyring" | "azurekv" | "awssecrets" | "tpm" => label(item),
            _ => false,
        }
}

fn requests(lines: Lines<'_>, expected: usize, refs: bool) -> Parsed<(Decision, String)> {
    let mut seen = BTreeSet::new();
    let mut handles = BTreeSet::new();
    let mut denied = 0;
    for line in lines {
        let row: Vec<_> = line.split('\t').collect();
        match (refs, row.as_slice()) {
            (true, [slot, uri]) => {
                if !matches!(
                    *slot,
                    "network-read"
                        | "directory-read"
                        | "cloud-read"
                        | "archive-read"
                        | "audit-read"
                ) || !seen.insert(*slot)
                    || !handle(uri)
                    || !handles.insert(*uri)
                {
                    return Err(INVALID);
                }
            }
            (false, [role, action, resource]) if row.iter().all(|s| label(s)) => {
                if !seen.insert(line) {
                    return Err(INVALID);
                }
                let allowed = matches!(
                    (*role, *action, *resource),
                    ("analyst" | "reviewer", "read", "summary")
                        | ("reviewer", "export", "summary")
                        | ("reviewer", "read", "evidence")
                        | ("auditor", "read", "audit")
                );
                denied += usize::from(!allowed);
            }
            _ => return Err(INVALID),
        }
    }
    let rows = seen.len();
    if rows > expected || (refs && expected > 5) {
        return Err(INVALID);
    }
    let decision = if denied > 0 {
        Decision::Blocked
    } else if rows < expected {
        Decision::Hold
    } else {
        Decision::ReviewRequired
    };
    Ok((
        decision,
        format!(r#""expected":{expected},"rows":{rows},"denied":{denied}"#),
    ))
}

fn id(s: &str, prefix: &str) -> bool {
    s.strip_prefix(prefix)
        .is_some_and(|n| n.len() == 3 && n != "000" && n.bytes().all(|b| b.is_ascii_digit()))
}

fn quorum(
    lines: Lines<'_>,
    change: &str,
    size: usize,
    threshold: usize,
    expected: usize,
) -> Parsed<(Decision, String)> {
    if !id(change, "change-") || threshold > size || expected > size {
        return Err(INVALID);
    }
    let mut members = BTreeSet::new();
    let mut voted = BTreeSet::new();
    let (mut approvals, mut rejections) = (0, 0);
    for line in lines {
        let row: Vec<_> = line.split('\t').collect();
        match row.as_slice() {
            ["member", person] if members.len() < size => {
                if !id(person, "reviewer-") || !members.insert(*person) {
                    return Err(INVALID);
                }
            }
            ["vote", item, person, answer] if members.len() == size && voted.len() < expected => {
                if *item != change || !members.contains(*person) || !voted.insert(*person) {
                    return Err(INVALID);
                }
                match *answer {
                    "approve" => approvals += 1,
                    "reject" => rejections += 1,
                    "abstain" => {}
                    _ => return Err(INVALID),
                }
            }
            _ => return Err(INVALID),
        }
    }
    let decision = if rejections > 0 {
        Decision::Blocked
    } else if members.len() < size || voted.len() < expected || approvals < threshold {
        Decision::Hold
    } else {
        Decision::ReviewRequired
    };
    let metrics = format!(
        concat!(
            r#""expected_members":{},"members":{},"threshold":{},"expected_votes":{},"#,
            r#""votes":{},"approvals":{},"rejections":{}"#
        ),
        size,
        members.len(),
        threshold,
        expected,
        voted.len(),
        approvals,
        rejections
    );
    Ok((decision, metrics))
}

#[cfg(test)]
mod tests {
    use super::*;

    const REFS: &str = include_str!("../examples/policy/refs.tsv");
    const ACCESS: &str = include_str!("../examples/policy/access.tsv");
    const QUORUM: &str = include_str!("../examples/policy/quorum.tsv");

    #[test]
    fn reports_only_counts() {
        for (mode, raw) in [("refs", REFS), ("access", ACCESS), ("quorum", QUORUM)] {
            let (body, status) = assess(mode, raw).unwrap();
            assert_eq!(status, 0);
            assert!(body.contains(r#""authorized":false"#));
            for private in [
                "lab/monitor",
                "workstation",
                "analyst",
                "reviewer-001",
                "change-007",
            ] {
                assert!(!body.contains(private));
            }
        }
        assert!(assess("quorum", QUORUM)
            .unwrap()
            .0
            .contains(r#""approvals":2"#));
    }

    #[test]
    fn refuse_inline_values_and_ambiguous_handles() {
        for value in [
            "raw-value",
            "https://local/abc",
            "keyring://user:pass@host/id",
            "openbao://scope/../id#key",
            "keyring://host/abc?private",
            "openbao://scope/item%2Fkey#name",
            "kms://region/key/1234",
            "tpm://a/b/extra",
            "openbao://scope/item#",
        ] {
            let input = format!("foxrefs-v1\t1\nnetwork-read\t{value}");
            assert_eq!(assess("refs", &input), Err(INVALID));
        }
        assert!(assess("refs", &REFS.replace("directory-read", "network-read")).is_err());
        assert!(assess(
            "refs",
            &REFS.replace("keyring://workstation/directory", "tpm://device/audit")
        )
        .is_err());
        assert!(assess("refs", &"x".repeat(MAX_BYTES + 1)).is_err());
    }

    #[test]
    fn access_defaults_to_denial_and_truncation_holds() {
        assert_eq!(
            assess("access", &ACCESS.replace("export", "sign"))
                .unwrap()
                .1,
            1
        );
        assert_eq!(
            assess("access", "foxaccess-v1\t1\nreviewer\tread\tkeys")
                .unwrap()
                .1,
            1
        );
        assert_eq!(
            assess("access", "foxaccess-v1\t1\nother\tread\tsummary")
                .unwrap()
                .1,
            1
        );
        assert_eq!(
            assess("access", "foxaccess-v1\t2\nanalyst\tread\tsummary")
                .unwrap()
                .1,
            2
        );
        assert!(assess("access", "foxaccess-v1\t1\nanalyst\tread\tsummary\textra").is_err());
    }

    #[test]
    fn distinct_votes_are_bound_to_members_and_one_change() {
        for invalid in [
            QUORUM.replace("reviewer-003", "reviewer-001"),
            QUORUM.replace("003\tapprove", "001\tapprove"),
            QUORUM.replace("003\tapprove", "004\tapprove"),
            QUORUM.replace("vote\tchange-007", "vote\tchange-008"),
            QUORUM.replace("3\t2\t2", "3\t0\t2"),
            QUORUM.replace("3\t2\t2", "3\t4\t2"),
        ] {
            assert_eq!(assess("quorum", &invalid), Err(INVALID));
        }
        for (edited, code) in [
            (QUORUM.replace("3\t2\t2", "3\t3\t2"), 2),
            (QUORUM.replace("3\t2\t2", "3\t2\t3"), 2),
            (
                format!("{QUORUM}vote\tchange-007\treviewer-002\treject\n")
                    .replace("3\t2\t2", "3\t2\t3"),
                1,
            ),
        ] {
            assert_eq!(assess("quorum", &edited).unwrap().1, code);
        }
    }
}
