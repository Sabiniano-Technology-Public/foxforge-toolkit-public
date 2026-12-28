//! Offline decision logic shared by the GitHub CLI and saved-snapshot paths.
#![forbid(unsafe_code)]

pub mod guard;
pub mod infra;
pub mod push;
mod report;
mod snapshot;

use std::collections::BTreeSet;

pub use report::Report;
use snapshot::label;
pub use snapshot::{revision, valid_repo, Snapshot, MAX_BYTES};

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum Decision {
    ReviewRequired,
    Hold,
    Blocked,
}

impl Decision {
    pub fn name(self) -> &'static str {
        match self {
            Self::ReviewRequired => "review_required",
            Self::Hold => "hold",
            Self::Blocked => "blocked",
        }
    }
}

#[derive(Default)]
pub struct Policy<'a> {
    pub require: BTreeSet<&'a str>,
    pub holds: BTreeSet<&'a str>,
    pub expect_head: Option<&'a str>,
}

/// Apply local requirements in addition to the checks GitHub marks as required.
/// A favorable report is a request for human review and has no write authority.
pub fn assess<'a>(
    input: &'a Snapshot<'a>,
    policy: &Policy<'a>,
) -> Result<Report<'a>, &'static str> {
    use Decision::{Blocked, Hold};

    if policy.require.len() + policy.holds.len() > 100
        || !policy.require.iter().chain(&policy.holds).all(|s| label(s))
        || policy.expect_head.is_some_and(|id| !revision(id))
    {
        return Err("invalid evidence requirement");
    }

    let mut result = Report::new(input);
    if input.state != "OPEN" {
        result.note(Blocked, "PR_CLOSED", "Select an open pull request.", None);
    }
    if input.draft {
        result.note(Hold, "DRAFT", "Finish draft review.", None);
    }
    if input.head != input.tested || policy.expect_head.is_some_and(|id| id != input.head) {
        result.note(
            Hold,
            "STALE",
            "Refresh evidence for the intended head.",
            None,
        );
    }
    if input.more || input.total != input.checks.len() {
        result.note(Hold, "PARTIAL", "Inspect the missing check results.", None);
    }
    if input.checks.is_empty() {
        result.note(Hold, "NO_CHECKS", "Obtain verification evidence.", None);
    }
    match input.review {
        "CHANGES_REQUESTED" => result.note(Blocked, "CHANGES", "Address review feedback.", None),
        "REVIEW_REQUIRED" => result.note(Hold, "REVIEW", "Request a reviewer.", None),
        _ => {}
    }
    if input.mergeable == "CONFLICTING" || input.merge_state == "DIRTY" {
        result.note(Blocked, "CONFLICT", "Resolve merge conflicts.", None);
    } else if input.mergeable != "MERGEABLE" || input.merge_state != "CLEAN" {
        result.note(
            Hold,
            "MERGE_STATE",
            "Check branch rules and merge state.",
            None,
        );
    }

    let mut observed = BTreeSet::new();
    for check in &input.checks {
        let name = Some(check.name);
        if !observed.insert(check.name) {
            result.note(
                Hold,
                "AMBIGUOUS",
                "Disambiguate repeated check names.",
                name,
            );
        }
        let required = check.required || policy.require.contains(check.name);
        match check.outcome {
            "SUCCESS" => {}
            "FAILURE" | "ERROR" | "TIMED_OUT" | "STARTUP_FAILURE" | "ACTION_REQUIRED" => {
                let severity = if required { Blocked } else { Hold };
                result.note(severity, "FAILED", "Investigate the failed check.", name);
            }
            _ => result.note(Hold, "UNVERIFIED", "Obtain a successful result.", name),
        }
        result.rows.push((check, required));
    }
    for &name in policy.require.difference(&observed) {
        result.note(Hold, "MISSING", "Run the expected check.", Some(name));
    }
    for &name in &policy.holds {
        result.note(
            Hold,
            "MANUAL_HOLD",
            "Verify the outstanding trial.",
            Some(name),
        );
    }
    Ok(result)
}
