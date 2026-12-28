use std::io::Read;
use std::process::{Command, Stdio};

const QUERY: &str = include_str!("pr.graphql");
const PROJECT: &str = include_str!("project.jq");
const MAX_BYTES: u64 = 64 * 1024;
const FAILED: &str = "GitHub evidence unavailable. Check gh authentication and read access";

pub fn capture(repo: &str, number: u32) -> Result<String, &'static str> {
    query(repo, number, QUERY, PROJECT)
}

pub fn threads_resolved(repo: &str, number: u32) -> Result<bool, &'static str> {
    let rows = query(
        repo,
        number,
        r#"query($owner: String!, $repo: String!, $number: Int!) {
          repository(owner: $owner, name: $repo) {
            pullRequest(number: $number) {
              reviewThreads(first: 100) {
                totalCount pageInfo { hasNextPage } nodes { isResolved }
              }
            }
          }
        }"#,
        r#"if (.errors | length) > 0 then error("partial response") else
          .data.repository.pullRequest.reviewThreads |
          (.pageInfo.hasNextPage == false and (.nodes | length) == .totalCount
           and all(.nodes[]; .isResolved == true)) end"#,
    )?;
    Ok(rows.trim() == "true")
}

fn query(
    repo: &str,
    number: u32,
    document: &str,
    projection: &str,
) -> Result<String, &'static str> {
    let (owner, name) = repo.split_once('/').ok_or("invalid repository")?;
    if number == 0 || number > i32::MAX as u32 {
        return Err("invalid pull request number");
    }

    // Raw fields preserve numeric repository names. Only the PR number is typed.
    let mut cmd = Command::new("gh");
    cmd.args(["api", "graphql", "--hostname", "github.com"])
        .args(["-f", &format!("query={document}")])
        .args(["-f", &format!("owner={owner}")])
        .args(["-f", &format!("repo={name}")])
        .args(["-F", &format!("number={number}")])
        .args(["--jq", projection]);
    collect(&mut cmd, MAX_BYTES)
}

pub(crate) fn collect(cmd: &mut Command, limit: u64) -> Result<String, &'static str> {
    let mut child = cmd
        .env("GH_PROMPT_DISABLED", "1")
        .env("GH_NO_UPDATE_NOTIFIER", "1")
        .env("NO_COLOR", "1")
        .env_remove("GH_DEBUG")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "could not start GitHub CLI")?;

    let mut snapshot = String::new();
    let read = child
        .stdout
        .take()
        .ok_or(FAILED)?
        .take(limit + 1)
        .read_to_string(&mut snapshot);
    if read.is_err() || snapshot.len() > limit as usize {
        let _ = child.kill();
        let _ = child.wait();
        return Err("invalid or oversized GitHub evidence");
    }

    // A jq or GraphQL error can follow partial stdout. Never accept it.
    let status = child.wait().map_err(|_| FAILED)?;
    if !status.success() || snapshot.is_empty() {
        return Err(FAILED);
    }
    Ok(snapshot)
}
