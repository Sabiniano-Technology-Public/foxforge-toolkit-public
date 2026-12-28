pub const MAX_BYTES: usize = 64 * 1024;
const INVALID: &str = "invalid foxforge-v1 snapshot";

pub fn valid_repo(repo: &str) -> bool {
    let Some((owner, name)) = repo.split_once('/') else {
        return false;
    };
    let safe = |b: u8| b.is_ascii_alphanumeric() || b == b'-';
    (1..=39).contains(&owner.len())
        && owner.bytes().all(safe)
        && !owner.starts_with('-')
        && !owner.ends_with('-')
        && (1..=100).contains(&name.len())
        && !matches!(name, "." | "..")
        && name.bytes().all(|b| safe(b) || matches!(b, b'.' | b'_'))
}

pub(crate) fn label(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 256
        && s.trim() == s
        && s.chars().all(|c| {
            !c.is_control()
                && !matches!(
                    c,
                    '"' | '\\' | '\u{60}' | '<' | '>' | '|' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}'
                )
        })
}

pub fn revision(s: &str) -> bool {
    s.len() == 40
        && !s.bytes().all(|b| b == b'0')
        && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn number(s: &str) -> Result<u32, &'static str> {
    let n: u32 = s.parse().map_err(|_| INVALID)?;
    if n.to_string() == s {
        Ok(n)
    } else {
        Err(INVALID)
    }
}

pub(crate) struct Check<'a> {
    pub kind: &'a str,
    pub name: &'a str,
    pub outcome: &'a str,
    pub required: bool,
}

pub struct Snapshot<'a> {
    pub(crate) repo: &'a str,
    pub(crate) number: u32,
    pub(crate) head: &'a str,
    pub(crate) state: &'a str,
    pub(crate) draft: bool,
    pub(crate) mergeable: &'a str,
    pub(crate) merge_state: &'a str,
    pub(crate) review: &'a str,
    pub(crate) tested: &'a str,
    pub(crate) total: usize,
    pub(crate) more: bool,
    pub(crate) checks: Vec<Check<'a>>,
}

impl<'a> Snapshot<'a> {
    pub fn matches_pr(&self, repo: &str, number: u32) -> bool {
        self.repo.eq_ignore_ascii_case(repo) && self.number == number
    }

    pub fn parse(raw: &'a str) -> Result<Self, &'static str> {
        if raw.len() > MAX_BYTES {
            return Err(INVALID);
        }
        let mut lines = raw.lines();
        let mut fields = lines.next().ok_or(INVALID)?.split('\t');
        let mut field = || fields.next().ok_or(INVALID);
        if field()? != "foxforge-v1" {
            return Err(INVALID);
        }
        let mut snapshot = Self {
            repo: field()?,
            number: number(field()?)?,
            head: field()?,
            state: field()?,
            draft: field()?.parse().map_err(|_| INVALID)?,
            mergeable: field()?,
            merge_state: field()?,
            review: field()?,
            tested: field()?,
            total: number(field()?)? as usize,
            more: field()?.parse().map_err(|_| INVALID)?,
            checks: Vec::new(),
        };
        if fields.next().is_some()
            || !valid_repo(snapshot.repo)
            || snapshot.number == 0
            || snapshot.number > i32::MAX as u32
            || !revision(snapshot.head)
            || !revision(snapshot.tested)
            || !matches!(snapshot.state, "OPEN" | "CLOSED" | "MERGED")
            || !matches!(snapshot.mergeable, "MERGEABLE" | "CONFLICTING" | "UNKNOWN")
            || !matches!(
                snapshot.merge_state,
                "BEHIND"
                    | "BLOCKED"
                    | "CLEAN"
                    | "DIRTY"
                    | "DRAFT"
                    | "HAS_HOOKS"
                    | "UNKNOWN"
                    | "UNSTABLE"
            )
            || !matches!(
                snapshot.review,
                "APPROVED" | "CHANGES_REQUESTED" | "REVIEW_REQUIRED" | "NONE"
            )
        {
            return Err(INVALID);
        }

        for line in lines {
            let mut parts = line.split('\t');
            let row = Check {
                kind: parts.next().ok_or(INVALID)?,
                name: parts.next().ok_or(INVALID)?,
                outcome: parts.next().ok_or(INVALID)?,
                required: parts.next().ok_or(INVALID)?.parse().map_err(|_| INVALID)?,
            };
            if parts.next().is_some()
                || snapshot.checks.len() == 100
                || !matches!(row.kind, "status" | "check")
                || !label(row.name)
                || !matches!(
                    row.outcome,
                    "SUCCESS"
                        | "PENDING"
                        | "EXPECTED"
                        | "FAILURE"
                        | "ERROR"
                        | "SKIPPED"
                        | "NEUTRAL"
                        | "CANCELLED"
                        | "TIMED_OUT"
                        | "STALE"
                        | "STARTUP_FAILURE"
                        | "ACTION_REQUIRED"
                )
            {
                return Err(INVALID);
            }
            snapshot.checks.push(row);
        }
        snapshot
            .checks
            .sort_by_key(|row| (row.name, row.kind, row.outcome, row.required));
        Ok(snapshot)
    }
}
