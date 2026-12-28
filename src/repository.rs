use foxforge::{valid_repo, Decision};
use std::process::Command;

// jq's // operator treats false as missing. Preserve explicit false for all flags.
const REPOSITORY: &str = r#"
def flag: if type == "boolean" then . else "unknown" end;
def feature: if . == "enabled" then true elif . == "disabled" then false else "unknown" end;
[.full_name, (.default_branch | if type == "string" then . else "" end),
 (.archived | flag), (.private | flag), (.is_template | flag),
 (.security_and_analysis.secret_scanning.status | feature),
 (.security_and_analysis.secret_scanning_push_protection.status | feature)] | @tsv
"#;
const BRANCH: &str = r#"
[.name, (.protected | if type == "boolean" then . else "unknown" end)] | @tsv
"#;
const UNAVAILABLE: &str = "repository metadata unavailable or invalid";
const LIMIT: u64 = 2048;

fn get(endpoint: &str, projection: &str) -> Result<String, &'static str> {
    let mut cmd = Command::new("gh");
    cmd.args(["api", "--hostname", "github.com", "--method", "GET"])
        .args([endpoint, "--jq", projection]);
    let row = crate::github::collect(&mut cmd, LIMIT)?;
    if row.lines().count() != 1 {
        return Err(UNAVAILABLE);
    }
    Ok(row.trim_end_matches(['\r', '\n']).to_owned())
}

fn supported(branch: &str) -> bool {
    branch.len() <= 255
        && !branch.starts_with('-')
        && !branch.contains("..")
        && !branch.ends_with('.')
        && branch.split('/').all(|part| {
            !part.is_empty()
                && !part.starts_with('.')
                && !part.ends_with(".lock")
                && part
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
        })
}

pub fn inspect(repo: &str, markdown: bool) -> Result<(String, u8), &'static str> {
    if !valid_repo(repo) {
        return Err("invalid repository");
    }
    let row = get(&format!("repos/{repo}"), REPOSITORY)?;
    report(repo, &row, markdown, |branch| {
        let path = branch.replace('/', "%2F");
        let data = get(&format!("repos/{repo}/branches/{path}"), BRANCH).ok()?;
        let (name, flag) = data.split_once('\t')?;
        if name != branch {
            return None;
        }
        flag.parse().ok()
    })
}

fn report(
    repo: &str,
    row: &str,
    markdown: bool,
    lookup: impl FnOnce(&str) -> Option<bool>,
) -> Result<(String, u8), &'static str> {
    let fields: Vec<_> = row.split('\t').collect();
    let [name, branch, archived, private, template, scan, push] = fields.as_slice() else {
        return Err(UNAVAILABLE);
    };
    if !name.eq_ignore_ascii_case(repo) {
        return Err(UNAVAILABLE);
    }
    let default = supported(branch).then_some(*branch);
    let protected = default.and_then(lookup);
    let archived = archived.parse::<bool>().ok();
    let private = private.parse::<bool>().ok();
    let template = template.parse::<bool>().ok();
    let scanning = scan.parse::<bool>().ok();
    let push = push.parse::<bool>().ok();
    let controls = [protected, scanning, push];
    let (decision, code) = if archived == Some(true) || controls.contains(&Some(false)) {
        (Decision::Blocked, 1)
    } else if archived.is_none() || controls.contains(&None) {
        (Decision::Hold, 2)
    } else {
        (Decision::ReviewRequired, 0)
    };

    let decision = decision.name();
    let flag = |value| match value {
        Some(true) => "true",
        Some(false) => "false",
        None if markdown => "unknown",
        None => "null",
    };
    let (archived, private, template) = (flag(archived), flag(private), flag(template));
    let (protected, scanning, push) = (flag(protected), flag(scanning), flag(push));
    let body = if markdown {
        let branch = default.unwrap_or("unknown");
        format!(
            "# {repo}\n\n**{decision}** · No authorization to make changes.\n\n\
             - Default branch {branch}\n- Protected {protected}\n- Archived {archived}\n\
             - Private {private}\n- Template {template}\n- Secret scanning {scanning}\n\
             - Secret scanning push protection {push}"
        )
    } else {
        let branch = default.map_or_else(|| "null".to_owned(), |b| format!("\"{b}\""));
        format!(
            "{{\"schema\":\"foxforge.repository.v1\",\"decision\":\"{decision}\",\
             \"authorized\":false,\"repo\":\"{repo}\",\"default_branch\":{branch},\
             \"protected\":{protected},\"archived\":{archived},\"private\":{private},\
             \"is_template\":{template},\"secret_scanning\":{scanning},\
             \"secret_scanning_push_protection\":{push}}}"
        )
    };
    Ok((body, code))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROW: &str = "demo/tools\tmain\tfalse\ttrue\tfalse\ttrue\ttrue";

    #[test]
    fn repository_report_never_grants_authority() {
        let (json, code) = report("demo/tools", ROW, false, |_| Some(true)).unwrap();
        assert_eq!(code, 0);
        assert_eq!(
            json,
            r#"{"schema":"foxforge.repository.v1","decision":"review_required","authorized":false,"repo":"demo/tools","default_branch":"main","protected":true,"archived":false,"private":true,"is_template":false,"secret_scanning":true,"secret_scanning_push_protection":true}"#
        );
    }

    #[test]
    fn partial_visibility_holds_and_known_failures_block() {
        let run = |row: &str, p| report("demo/tools", row, true, |_| p).unwrap();
        let (markdown, code) = run(ROW, None);
        assert_eq!(code, 2);
        assert!(markdown.contains("Protected unknown"));
        assert_eq!(run(ROW, Some(false)).1, 1);
        let hidden = "demo/tools\tmain\tfalse\tfalse\tfalse\tunknown\tunknown";
        assert_eq!(run(hidden, Some(true)).1, 2);
        let disabled = "demo/tools\tmain\tfalse\tfalse\tfalse\ttrue\tfalse";
        assert_eq!(run(disabled, None).1, 1);
        assert_eq!(run(&ROW.replacen("false", "true", 1), None).1, 1);
        assert_eq!(run(&ROW.replacen("false", "", 1), Some(true)).1, 2);
    }

    #[test]
    fn invalid_branch_and_identity_do_not_trigger_lookup() {
        assert!(supported("release/v1.2"));
        for branch in ["", "../other", "main?x", "main#fragment", "x\"y", "a//b"] {
            let row = ROW.replace("main", branch);
            let (json, code) = report("demo/tools", &row, false, |_| panic!()).unwrap();
            assert_eq!(code, 2);
            assert!(json.contains(r#""default_branch":null,"protected":null"#));
        }
        assert!(report("other/repo", ROW, false, |_| panic!()).is_err());
        assert!(report("demo/tools", "bad", false, |_| panic!()).is_err());
    }
}
