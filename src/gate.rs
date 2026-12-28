//! Live GitHub evidence for the private Toolkit workflow.
use crate::github;
use foxforge::guard::{factory, Verdict};
use foxforge::{assess, push, revision, valid_repo, Decision, Policy, Snapshot};
use std::process::Command;
use Verdict::{Deny, Hold, Plan};

type Result<T> = std::result::Result<T, &'static str>;
const INVALID: &str = "invalid Guard arguments or GitHub evidence";
const RUNNER: &str = "foxforge-example-runner";

const PR: &str = r#"[.number, .state, .draft, .base.repo.private, .base.repo.full_name,
 .base.ref, .base.sha, .head.repo.full_name, .head.sha, .user.login] | @tsv"#;
const RUN: &str = r#"[.id, .event, .path, .repository.full_name, .head_repository.full_name,
 .head_sha, .run_attempt, .status, (.conclusion // "-"), (.pull_requests | length),
 .pull_requests[0].number, .pull_requests[0].base.sha, .pull_requests[0].head.sha] | @tsv"#;
const JOBS: &str = r#".total_count, (.jobs[] |
 [.name, .id, .run_id, .run_attempt, .head_sha, .status, (.conclusion // "-"), .runner_name,
  (.labels | index("self-hosted") != null), (.labels | index("foxforge-example-runner") != null)] | @tsv)"#;
const CHECKS: &str = r#".total_count, (.check_runs[] |
 [.name, .id, .head_sha, .app.slug, .status, (.conclusion // "-")] | @tsv)"#;

fn get(repo: &str, path: &str, projection: &str) -> Result<String> {
    let mut cmd = Command::new("gh");
    cmd.args(["api", "--hostname", "github.com", "--method", "GET"])
        .args([&format!("repos/{repo}/{path}"), "--jq", projection]);
    let data = github::collect(&mut cmd, 65536)?;
    Ok(data.trim_end_matches(['\r', '\n']).to_owned())
}

fn positive(s: &str) -> bool {
    s.parse::<u64>().is_ok_and(|v| v > 0 && v.to_string() == s)
}

fn columns<const N: usize>(s: &str) -> Result<[&str; N]> {
    if s.contains(['\n', '\r']) {
        return Err(INVALID);
    }
    s.split('\t')
        .collect::<Vec<_>>()
        .try_into()
        .map_err(|_| INVALID)
}

struct Target<'a> {
    repo: &'a str,
    pr: &'a str,
    head: &'a str,
    base: &'a str,
    run: &'a str,
}

impl Target<'_> {
    fn valid(&self) -> bool {
        valid_repo(self.repo)
            && positive(self.pr)
            && self.pr.parse::<i32>().is_ok()
            && revision(self.head)
            && revision(self.base)
            && self.base != self.head
            && positive(self.run)
    }

    fn source(&self, row: &str) -> Result<Option<Verdict>> {
        let [pr, state, draft, private, repo, branch, base, origin, head, author] =
            columns::<10>(row)?;
        if (pr, repo, origin, private, branch) != (self.pr, self.repo, self.repo, "true", "main")
            || author.is_empty()
            || state != "open"
        {
            return Ok(Some(Deny("source")));
        }
        if (base, head) != (self.base, self.head) {
            return Ok(Some(Hold("revision_changed")));
        }
        match draft {
            "true" => Ok(Some(Hold("draft"))),
            "false" => Ok(None),
            _ => Err(INVALID),
        }
    }

    fn evidence(&self, row: &str, jobs: &str, checks: &str, in_ci: bool) -> Result<Verdict> {
        let [id, event, path, repo, origin, head, attempt, status, outcome, count, pr, base, tip] =
            columns::<13>(row)?;
        if !positive(attempt)
            || (id, event, path) != (self.run, "pull_request", ".github/workflows/ci.yml")
            || (repo, origin, head) != (self.repo, self.repo, self.head)
            || (count, pr, base, tip) != ("1", self.pr, self.base, self.head)
        {
            return Ok(Deny("wrong_run"));
        }
        if in_ci {
            if (status, outcome) != ("in_progress", "-") {
                return Ok(Hold("inactive_run"));
            }
        } else if (status, outcome) != ("completed", "success") {
            return Ok(Hold("run_not_green"));
        }

        job_evidence(id, attempt, head, jobs, checks, in_ci)
    }

    fn inspect(&self, reviewer: Option<&str>) -> Result<Verdict> {
        if !self.valid() {
            return Err(INVALID);
        }
        let pr_path = format!("pulls/{}", self.pr);
        let first = get(self.repo, &pr_path, PR)?;
        if let Some(stop) = self.source(&first)? {
            return Ok(stop);
        }
        let run_path = format!("actions/runs/{}", self.run);
        let run = get(self.repo, &run_path, RUN)?;
        let jobs = get(self.repo, &format!("{run_path}/jobs?per_page=100"), JOBS)?;
        let checks = get(
            self.repo,
            &format!("commits/{}/check-runs?per_page=100", self.head),
            CHECKS,
        )?;
        let verdict = self.evidence(&run, &jobs, &checks, reviewer.is_none())?;
        if verdict != Plan {
            return Ok(verdict);
        }
        if let Some(login) = reviewer {
            let verdict = self.review(login, first.rsplit('\t').next().ok_or(INVALID)?)?;
            if verdict != Plan {
                return Ok(verdict);
            }
        }
        let number = self.pr.parse().map_err(|_| INVALID)?;
        if !github::threads_resolved(self.repo, number)? {
            return Ok(Hold("unresolved_threads"));
        }
        let base = get(self.repo, "branches/main", ".commit.sha")?;
        if base != self.base || get(self.repo, &pr_path, PR)? != first {
            return Ok(Hold("revision_changed"));
        }
        Ok(Plan)
    }

    fn review(&self, login: &str, author: &str) -> Result<Verdict> {
        if !valid_repo(&format!("{login}/reviewer")) || login.contains('/') {
            return Err(INVALID);
        }
        if author.eq_ignore_ascii_case(login) {
            return Ok(Deny("self_review"));
        }
        let number = self.pr.parse().map_err(|_| INVALID)?;
        let raw = github::capture(self.repo, number)?;
        let snapshot = Snapshot::parse(&raw)?;
        let policy = Policy {
            expect_head: Some(self.head),
            require: ["verify", "guard"].into_iter().collect(),
            ..Policy::default()
        };
        if !snapshot.matches_pr(self.repo, number)
            || assess(&snapshot, &policy)?.decision() != Decision::ReviewRequired
        {
            return Ok(Hold("pr_not_clear"));
        }
        let path = format!("pulls/{}/reviews?per_page=100", self.pr);
        let reviews = get(
            self.repo,
            &path,
            r#"length, (.[] | [.user.login, .user.type, .state, (.commit_id // "-")] | @tsv)"#,
        )?;
        latest_review(&reviews, login, self.head)
    }
}

fn job_evidence(
    id: &str,
    attempt: &str,
    head: &str,
    jobs: &str,
    checks: &str,
    in_ci: bool,
) -> Result<Verdict> {
    // Do not accept a matching display name without the actual Actions job ID.
    let mut rows = jobs.lines();
    if rows.next() != Some("2") || rows.clone().count() != 2 {
        return Ok(Hold("incomplete_jobs"));
    }
    let mut ids = std::collections::BTreeMap::new();
    for job in rows {
        let [name, job_id, run, cycle, sha, state, result, runner, local, approved] =
            columns::<10>(job)?;
        if runner != RUNNER || local != "true" || approved != "true" {
            return Ok(Deny("runner_policy"));
        }
        if (run, cycle, sha) != (id, attempt, head)
            || !positive(job_id)
            || !matches!(name, "verify" | "guard")
            || ids.insert(name, job_id).is_some()
        {
            return Ok(Deny("job_identity"));
        }
        if !successful(name, state, result, in_ci) {
            return Ok(Hold("job_not_green"));
        }
    }

    let mut rows = checks.lines();
    if rows.next() != Some("2") || rows.clone().count() != 2 {
        return Ok(Hold("incomplete_checks"));
    }
    for check in rows {
        let [name, check_id, sha, app, state, result] = columns::<6>(check)?;
        if sha != head || app != "github-actions" || ids.remove(name) != Some(check_id) {
            return Ok(Deny("check_identity"));
        }
        if !successful(name, state, result, in_ci) {
            return Ok(Hold("check_not_green"));
        }
    }
    Ok(Plan)
}

fn successful(name: &str, status: &str, conclusion: &str, in_ci: bool) -> bool {
    if in_ci && name == "guard" {
        (status, conclusion) == ("in_progress", "-")
    } else {
        (status, conclusion) == ("completed", "success")
    }
}

fn latest_review(raw: &str, reviewer: &str, head: &str) -> Result<Verdict> {
    let mut rows = raw.lines();
    let n: usize = rows.next().ok_or(INVALID)?.parse().map_err(|_| INVALID)?;
    if n >= 100 || n != rows.clone().count() {
        return Ok(Hold("partial_reviews"));
    }
    let mut decisions = std::collections::BTreeMap::new();
    for row in rows {
        let [name, kind, state, commit] = columns::<4>(row)?;
        match state {
            "APPROVED" | "DISMISSED" | "CHANGES_REQUESTED" => {
                decisions.insert(name.to_ascii_lowercase(), (kind, state, commit));
            }
            "COMMENTED" => {}
            _ => return Ok(Hold("unknown_review")),
        }
    }
    if decisions.values().any(|v| v.1 == "CHANGES_REQUESTED") {
        return Ok(Deny("changes_requested"));
    }
    match decisions.get(&reviewer.to_ascii_lowercase()) {
        Some(&("User", "APPROVED", sha)) if sha == head => Ok(Plan),
        _ => Ok(Hold("fresh_approval_required")),
    }
}

fn provenance(repo: &str, before: &str, after: &str, commit: &str, pulls: &str) -> Result<Verdict> {
    let mut graph = commit.split('\t');
    if graph.next() != Some(after) || graph.next() != Some(before) {
        return Ok(Deny("unexpected_parent"));
    }
    let Some(head) = graph.next() else {
        return Ok(Deny("direct_push"));
    };
    if !revision(head) || graph.next().is_some() {
        return Ok(Deny("unexpected_parent"));
    }
    let mut rows = pulls.lines();
    if rows.next() != Some("1") || rows.clone().count() != 1 {
        return Ok(Deny("missing_merge"));
    }
    let [number, target, branch, origin, source, merged, tip] =
        columns::<7>(rows.next().ok_or(INVALID)?)?;
    if positive(number)
        && (target, branch, origin, source, merged, tip)
            == (repo, "main", repo, head, "true", after)
    {
        return Ok(Plan);
    }
    Ok(Deny("unverified_merge"))
}

fn timely_run<'a>(
    repo: &str,
    head: &str,
    merged: &str,
    runs: &'a str,
) -> Result<Option<(&'a str, &'a str)>> {
    let mut rows = runs.lines();
    if rows.next() != Some("1") || rows.clone().count() != 1 {
        return Ok(None);
    }
    let [id, attempt, event, path, source, origin, sha, state, result, updated] =
        columns::<10>(rows.next().ok_or(INVALID)?)?;
    // GitHub emits UTC timestamps with second precision for both fields.
    let utc = |s: &str| {
        s.len() == 20
            && s.bytes().zip(b"0000-00-00T00:00:00Z").all(|(c, p)| {
                if *p == b'0' {
                    c.is_ascii_digit()
                } else {
                    c == *p
                }
            })
    };
    let valid = positive(id)
        && positive(attempt)
        && event == "pull_request"
        && path == ".github/workflows/ci.yml"
        && (source, origin, sha) == (repo, repo, head)
        && (state, result) == ("completed", "success")
        && utc(updated)
        && utc(merged)
        && updated <= merged;
    Ok(valid.then_some((id, attempt)))
}

fn audit(repo: &str, before: &str, after: &str) -> Result<Verdict> {
    if !valid_repo(repo) || !revision(before) || !revision(after) || before == after {
        return Err(INVALID);
    }
    let commit = get(
        repo,
        &format!("commits/{after}"),
        "[.sha, .parents[].sha] | @tsv",
    )?;
    let pulls = get(
        repo,
        &format!("commits/{after}/pulls?per_page=2"),
        r#"(.[0].merged_at // "-"), length, (.[] | [.number, .base.repo.full_name, .base.ref, .head.repo.full_name,
        .head.sha, (.merged_at != null), .merge_commit_sha] | @tsv)"#,
    )?;
    let (merged, rows) = pulls.split_once('\n').ok_or(INVALID)?;
    let verdict = provenance(repo, before, after, &commit, rows)?;
    if verdict != Plan {
        return Ok(verdict);
    }
    // A merged run can lose its pull_requests association. Use the checked
    // second parent of GitHub's linked merge and require a unique prior run.
    let head = commit.rsplit('\t').next().ok_or(INVALID)?;
    let runs = get(
        repo,
        &format!("actions/runs?head_sha={head}&event=pull_request&per_page=2"),
        r#".total_count, (.workflow_runs[] | [.id, .run_attempt, .event, .path, .repository.full_name,
        .head_repository.full_name, .head_sha, .status, .conclusion, .updated_at] | @tsv)"#,
    )?;
    let Some((id, attempt)) = timely_run(repo, head, merged, &runs)? else {
        return Ok(Hold("missing_premerge_run"));
    };
    let jobs = get(repo, &format!("actions/runs/{id}/jobs?per_page=100"), JOBS)?;
    let checks = get(
        repo,
        &format!("commits/{head}/check-runs?per_page=100"),
        CHECKS,
    )?;
    job_evidence(id, attempt, head, &jobs, &checks, false)
}

pub fn run(args: &[String]) -> Result<(String, u8)> {
    let args: Vec<_> = args.iter().map(String::as_str).collect();
    let (mode, verdict, context) = match args.as_slice() {
        ["factory"] => {
            let (result, plans) = factory(&crate::read_snapshot()?)?;
            ("factory", result, format!(r#""plans":{plans}"#))
        }
        ["pre-push"] => {
            let result = if push::check(&crate::read_snapshot()?)? {
                Plan
            } else {
                Deny("protected_main")
            };
            ("pre-push", result, r#""branch":"main""#.to_owned())
        }
        ["audit", repo, before, after] => {
            let result = audit(repo, before, after)?;
            (
                "audit",
                result,
                format!(r#""repo":"{repo}","before":"{before}","after":"{after}""#),
            )
        }
        ["ci", repo, pr, head, base, run] | ["github", repo, pr, head, base, run, _] => {
            let target = Target {
                repo,
                pr,
                head,
                base,
                run,
            };
            let result = target.inspect(args.get(6).copied())?;
            (
                args[0],
                result,
                format!(r#""repo":"{repo}","pr":{pr},"head":"{head}","base":"{base}","run":{run}"#),
            )
        }
        _ => return Err(crate::USAGE),
    };
    let (mut decision, mut reason, code) = verdict.fields();
    if verdict == Plan && mode != "factory" {
        (decision, reason) = match mode {
            "pre-push" => ("pass", "unprotected_target"),
            "ci" => ("pass", "verification_evidence"),
            "audit" => ("pass", "merged_pr"),
            _ => ("pass", "review_evidence"),
        };
    }
    Ok((
        format!(
            r#"{{"schema":"foxforge.guard.v1","mode":"{mode}","decision":"{decision}","reason":"{reason}","authorized":false,{context}}}"#
        ),
        code,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
    const C: &str = "cccccccccccccccccccccccccccccccccccccccc";
    const REPO: &str = "demo/tools";

    #[test]
    fn a_success_after_the_merge_is_too_late() {
        let time = "2026-12-28T01:02:03Z";
        let run = format!("1\n73\t1\tpull_request\t.github/workflows/ci.yml\t{REPO}\t{REPO}\t{B}\tcompleted\tsuccess\t{time}");
        assert_eq!(timely_run(REPO, B, time, &run), Ok(Some(("73", "1"))));
        assert_eq!(timely_run(REPO, B, "2026-12-28T01:02:02Z", &run), Ok(None));
        assert_eq!(timely_run(REPO, C, time, &run), Ok(None));
        assert_eq!(timely_run(REPO, B, "unknown", &run), Ok(None));
        assert_eq!(timely_run(REPO, B, time, "0"), Ok(None));
    }

    #[test]
    fn audit_binds_parents_and_merged_pull_request() {
        let commit = format!("{C}\t{A}\t{B}");
        let pulls = format!("1\n8\t{REPO}\tmain\t{REPO}\t{B}\ttrue\t{C}");
        let run = |c: &str, p: &str| provenance(REPO, A, C, c, p).unwrap();
        assert_eq!(run(&commit, &pulls), Plan);
        assert_eq!(run(&format!("{C}\t{A}"), "0"), Deny("direct_push"));
        assert_ne!(run(&commit, "0"), Plan);
        assert_ne!(run(&commit, &pulls.replace(C, A)), Plan);
        assert_ne!(run(&commit, &pulls.replace("main", "dev")), Plan);
        assert_ne!(run(&commit.replace(A, B), &pulls), Plan);
    }

    #[test]
    fn a_new_commit_or_dismissal_invalidates_approval() {
        let raw = format!("1\njo\tUser\tAPPROVED\t{B}");
        assert_eq!(latest_review(&raw, "Jo", B), Ok(Plan));
        assert_ne!(latest_review(&raw, "jo", A), Ok(Plan));
        assert_ne!(
            latest_review(&raw.replace("User", "Bot"), "jo", B),
            Ok(Plan)
        );
        for change in ["jo\tUser\tDISMISSED", "kim\tUser\tCHANGES_REQUESTED"] {
            let updated = format!("2{}\n{change}\t{B}", &raw[1..]);
            assert_ne!(latest_review(&updated, "jo", B), Ok(Plan));
        }
    }

    #[test]
    fn evidence_is_specific_to_the_job_run_and_exact_source() {
        let t = Target {
            repo: REPO,
            pr: "8",
            base: A,
            head: B,
            run: "73",
        };
        let source = format!("8\topen\tfalse\ttrue\t{REPO}\tmain\t{A}\t{REPO}\t{B}\tjo");
        assert_eq!(t.source(&source), Ok(None));
        assert_ne!(t.source(&source.replace(A, C)), Ok(None));
        assert_ne!(t.source(&source.replace("main", "dev")), Ok(None));
        assert_ne!(t.source(&source.replace("false", "true")), Ok(None));
        let run = format!("73\tpull_request\t.github/workflows/ci.yml\t{REPO}\t{REPO}\t{B}\t1\tcompleted\tsuccess\t1\t8\t{A}\t{B}");
        let jobs = format!("2\nverify\t11\t73\t1\t{B}\tcompleted\tsuccess\t{RUNNER}\ttrue\ttrue\nguard\t12\t73\t1\t{B}\tcompleted\tsuccess\t{RUNNER}\ttrue\ttrue");
        let checks = format!("2\nverify\t11\t{B}\tgithub-actions\tcompleted\tsuccess\nguard\t12\t{B}\tgithub-actions\tcompleted\tsuccess");
        assert_eq!(t.evidence(&run, &jobs, &checks, false), Ok(Plan));
        assert_ne!(t.evidence(&run, &jobs, &checks, true), Ok(Plan));
        for bad in [
            run.replace(A, C),
            run.replace("ci.yml", "other.yml"),
            run.replace("pull_request", "push"),
        ] {
            assert_ne!(t.evidence(&bad, &jobs, &checks, false), Ok(Plan));
        }
        for bad in [
            jobs.replace(RUNNER, "other"),
            jobs.replace("true", "false"),
            jobs.replace("success", "skipped"),
            jobs.replace("73", "74"),
            jobs.replace("guard", "verify"),
        ] {
            assert_ne!(t.evidence(&run, &bad, &checks, false), Ok(Plan));
        }
        for bad in [
            checks.replace("github-actions", "fake"),
            checks.replace("11", "13"),
            checks.replace("success", "failure"),
            checks.replace(B, C),
        ] {
            assert_ne!(t.evidence(&run, &jobs, &bad, false), Ok(Plan));
        }
    }
}
