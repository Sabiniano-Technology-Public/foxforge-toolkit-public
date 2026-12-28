//! Guard returns review evidence only. It never grants a write capability.
use crate::MAX_BYTES;

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Verdict {
    Plan,
    Deny(&'static str),
    Hold(&'static str),
}

impl Verdict {
    pub fn fields(self) -> (&'static str, &'static str, u8) {
        match self {
            Self::Plan => ("plan", "review_required", 0),
            Self::Deny(reason) => ("deny", reason, 1),
            Self::Hold(reason) => ("hold", reason, 2),
        }
    }
}

const INVALID: &str = "invalid foxguard-v1 delivery";

fn boolean(s: &str) -> Result<bool, &'static str> {
    s.parse().map_err(|_| INVALID)
}

fn integer(s: &str) -> Result<u64, &'static str> {
    let n: u64 = s.parse().map_err(|_| INVALID)?;
    (n.to_string() == s).then_some(n).ok_or(INVALID)
}

fn evaluate(line: &str) -> Result<(&str, Verdict), &'static str> {
    use Verdict::{Deny, Hold, Plan};

    let raw = line.strip_prefix("foxguard-v1\t").ok_or(INVALID)?;
    let fields: [&str; 32] = raw
        .split('\t')
        .collect::<Vec<_>>()
        .try_into()
        .map_err(|_| INVALID)?;
    if fields.iter().any(|s| {
        s.is_empty()
            || s.len() > 64
            || !s
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"-_".contains(&c))
    }) {
        return Err(INVALID);
    }
    let [tenant, repo, pr, head, base, live_base, policy, actor, author, allowed, draft, protected, reviewer, human, reviewed, approved, job_tenant, job_repo, job_pr, tested, job_base, job_policy, check, expected_worker, worker, hosted_here, online, now, expires, budget, external_hold, delivery] =
        fields;

    // Parse every scalar before evaluating any rule, even for a denied request.
    let allowed = boolean(allowed)?;
    let draft = boolean(draft)?;
    let protected = boolean(protected)?;
    let human = boolean(human)?;
    let approved = boolean(approved)?;
    let self_hosted = boolean(hosted_here)?;
    let online = boolean(online)?;
    let external_hold = boolean(external_hold)?;
    let policy = integer(policy)?;
    let job_policy = integer(job_policy)?;
    let (now, expires, budget) = (integer(now)?, integer(expires)?, integer(budget)?);
    if policy == 0 || job_policy == 0 || !matches!(check, "pass" | "fail" | "missing" | "pending") {
        return Err(INVALID);
    }

    let verdict = match () {
        _ if !allowed => Deny("scope"),
        _ if !protected => Deny("protection_missing"),
        _ if (tenant, repo, pr) != (job_tenant, job_repo, job_pr) => Deny("identity"),
        _ if reviewer == author || reviewer == actor => Deny("self_review"),
        _ if !human => Deny("reviewer"),
        _ if expected_worker != worker => Deny("worker_identity"),
        _ if !self_hosted => Deny("runner_policy"),
        _ if check == "fail" => Deny("check_failed"),
        _ if draft => Hold("draft"),
        _ if head != tested && head != reviewed => Hold("revision_changed"),
        _ if base != live_base => Hold("base_changed"),
        _ if policy != job_policy => Hold("policy_changed"),
        _ if !approved => Hold("review_missing"),
        _ if reviewed != head => Hold("review_stale"),
        _ if tested != head || base != job_base => Hold("check_stale"),
        _ if check == "missing" => Hold("check_missing"),
        _ if check == "pending" => Hold("check_pending"),
        _ if external_hold => Hold("external_hold"),
        _ if budget == 0 => Hold("budget"),
        _ if expires <= now => Hold("expired"),
        _ if !online => Hold("offline"),
        _ => Plan,
    };
    Ok((delivery, verdict))
}

/// Replay at most one duplicate alongside its original. No state crosses calls.
pub fn factory(input: &str) -> Result<(Verdict, u8), &'static str> {
    if input.len() > MAX_BYTES {
        return Err(INVALID);
    }
    let mut lines = input.lines();
    let first = lines.next().ok_or(INVALID)?;
    let (delivery, result) = evaluate(first)?;
    let plans = u8::from(result == Verdict::Plan);
    if let Some(retry) = lines.next() {
        if lines.next().is_some() || evaluate(retry)?.0 != delivery {
            return Err(INVALID);
        }
        if retry != first {
            return Ok((Verdict::Deny("delivery_conflict"), plans));
        }
    }
    Ok((result, plans))
}
