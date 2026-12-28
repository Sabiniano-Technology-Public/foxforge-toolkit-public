use std::io::Write;
use std::process::{Command, Output, Stdio};

const READY: &str = include_str!("../fixtures/ready.tsv");
const HELD: &str = include_str!("../fixtures/held.tsv");
const FAILED: &str = include_str!("../fixtures/failed.tsv");
const HEAD: &str = "0123456789abcdef0123456789abcdef01234567";
const MARKER: &str = "private-marker";

fn run(args: &[&str], input: &str) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_foxforge"))
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    // Invalid commands and bounded readers may close the pipe before a write finishes.
    let sent = stdin.write_all(input.as_bytes());
    drop(stdin);
    let out = child.wait_with_output().unwrap();
    if let Err(error) = sent {
        assert_eq!(error.kind(), std::io::ErrorKind::BrokenPipe);
        assert_eq!(out.status.code(), Some(64));
        assert!(out.stdout.is_empty());
    }
    out
}

fn assess(input: &str, options: &[&str], code: i32) -> String {
    let mut args = vec!["github", "assess"];
    args.extend_from_slice(options);
    let out = run(&args, input);
    assert_eq!(out.status.code(), Some(code));
    String::from_utf8(out.stdout).unwrap()
}

fn rejected(args: &[&str], input: &str) {
    let out = run(args, input);
    assert_eq!(out.status.code(), Some(64));
    assert!(out.stdout.is_empty());
    assert!(!out.stderr.is_empty());
    assert!(!String::from_utf8_lossy(&out.stderr).contains(MARKER));
}

#[test]
fn offline_reports_agree_and_replay_deterministically() {
    for (input, code, decision) in [
        (READY, 0, "review_required"),
        (HELD, 2, "hold"),
        (FAILED, 1, "blocked"),
    ] {
        let json = assess(input, &[], code);
        assert!(json.contains(&format!(r#""decision":"{decision}""#)));
        assert_eq!(json, assess(input, &[], code));
        let markdown = assess(input, &["--format", "markdown"], code);
        assert!(markdown.contains(HEAD));
        assert!(markdown.contains(decision));
    }
}

#[test]
fn missing_expected_checks_and_explicit_lab_holds_prevent_clearance() {
    for flags in [
        ["--require", "tests", "--require", "integration"],
        ["--hold", "lab", "--hold", "packaging"],
    ] {
        let report = assess(READY, &flags, 2);
        assert!(report.contains(r#""decision":"hold""#));
    }
}

#[test]
fn malformed_and_oversized_snapshots_do_not_echo_input() {
    for input in [
        READY.replace("foxforge-v1", MARKER),
        READY.replace("42", MARKER),
        READY.replace(HEAD, MARKER),
        READY.replace("true", MARKER),
        READY.replace("check\t", "check\tprivate-marker\t"),
        format!("{MARKER}{}", "x".repeat(65_537 - MARKER.len())),
    ] {
        rejected(&["github", "assess"], &input);
    }
}

#[test]
fn unsupported_commands_and_options_are_rejected() {
    rejected(&["github", "merge", MARKER], "");
    rejected(&["github", "assess", "--format", MARKER], "");
    rejected(&["github", "assess", "--require"], "");
}

#[test]
fn repository_arguments_are_validated_before_collection() {
    rejected(&["github", "repo", "../private-marker"], "");
    rejected(&["github", "repo", "demo/tools", "--format", MARKER], "");
    rejected(&["github", "repo", "demo/tools", "--write"], "");
}

#[test]
fn factory_contract_matches_all_scenarios_without_authority() {
    let rows = include_str!("../fixtures/guard-v1.tsv");
    assert_eq!(rows.lines().count(), 28);
    for row in rows.lines() {
        let fields: Vec<_> = row.split('\t').collect();
        let [id, decision, reason, count, values @ ..] = fields.as_slice() else {
            panic!("incomplete scenario");
        };
        assert!(matches!(values.len(), 32 | 64));
        let mut payload = String::new();
        for record in values.chunks(32) {
            payload.push_str(&format!("foxguard-v1\t{}\n", record.join("\t")));
        }
        let output = run(&["guard", "factory"], &payload);
        let code = match *decision {
            "plan" => 0,
            "deny" => 1,
            "hold" => 2,
            _ => panic!("invalid decision"),
        };
        assert_eq!(output.status.code(), Some(code), "{id}");
        assert_eq!(
            String::from_utf8(output.stdout).unwrap().trim(),
            format!(
                r#"{{"schema":"foxforge.guard.v1","mode":"factory","decision":"{decision}","reason":"{reason}","authorized":false,"plans":{count}}}"#
            ),
            "{id}"
        );
    }
}

#[test]
fn invalid_guard_records_and_commands_fail_closed() {
    rejected(&["guard", "factory"], MARKER);
    rejected(&["guard", "pre-push"], MARKER);
    rejected(&["guard", "audit", "../demo", HEAD, HEAD], "");
    rejected(&["guard", "github", "demo/tools", "8", HEAD, HEAD, "1"], "");
    let row = include_str!("../fixtures/guard-v1.tsv")
        .lines()
        .next()
        .unwrap();
    let body = row.split('\t').skip(4).collect::<Vec<_>>().join("\t");
    let good = format!("foxguard-v1\t{body}\n");
    for input in [
        good.replace("true", "yes"),
        good.replace("pass", MARKER),
        good.repeat(3),
        format!("{good}{}", good.replace("event-52", "other")),
    ] {
        rejected(&["guard", "factory"], &input);
    }
}

const PILOT: &str = include_str!("../fixtures/infra-pilot.tsv");
const HOLD: &str = include_str!("../fixtures/infra-hold.tsv");
const BLOCK: &str = include_str!("../fixtures/infra-block.tsv");

#[test]
fn rollout_decisions_match_in_both_formats() {
    for (input, code, decision, action) in [
        (PILOT, 0, "review_required", "change owner"),
        (HOLD, 2, "hold", "remaining 20"),
        (BLOCK, 1, "blocked", "correct desk"),
    ] {
        let report = run(&["infra", "assess"], input);
        assert_eq!(report.status.code(), Some(code));
        let json = String::from_utf8(report.stdout).unwrap();
        assert!(json.contains(&format!(r#""decision":"{decision}""#)));
        assert!(json.contains(r#""authorized":false"#));
        let html = run(&["infra", "assess", "--format", "html"], input);
        assert_eq!(html.status.code(), Some(code));
        assert!(String::from_utf8(html.stdout).unwrap().contains(action));
    }
}

#[test]
fn rollout_fails_closed_on_partial_and_conflicting_evidence() {
    let check = |s: &str| run(&["infra", "assess"], s).status.code().unwrap();
    assert_eq!(check(PILOT.lines().next().unwrap()), 2);
    assert_eq!(check(&PILOT.replace("\t100\n", "\t101\n")), 2);
    assert_eq!(check(&PILOT.replace("\t2\t", "\t3\t")), 2);
    assert_eq!(check(&PILOT.replacen("pass", "pending", 1)), 2);
    assert_eq!(check(&HOLD.replacen("pass", "fail", 1)), 1);
    assert_eq!(check(&PILOT.replace('\n', "\r\n")), 0);
    for bad in [
        PILOT.replace("south", "north"),
        PILOT.replace("north", "<script>"),
        PILOT.replace("pilot-01", "private-marker!"),
        PILOT.replace("40\t40", "40\t41"),
        PILOT.replace("40\t40", "0\t0"),
        PILOT.replace("100", "99"),
        PILOT.replace("100", "4294967296"),
        PILOT.replace("\t2\t", "\t257\t"),
        PILOT.replace("pass", "PASS"),
        PILOT.replace("pass\tpass", "pass"),
        PILOT.replace("pass", "pass\textra"),
        format!("{PILOT}{}", "x".repeat(65537)),
    ] {
        rejected(&["infra", "assess"], &bad);
    }
    rejected(&["infra", "apply"], PILOT);
    rejected(&["infra", "demo", "--write"], "");
}

#[test]
fn rollout_demo_is_an_offline_replay() {
    let out = run(&["infra", "demo"], "");
    assert!(out.status.success());
    let html = String::from_utf8(out.stdout).unwrap();
    assert!(html.contains("Fictional data"));
    assert_eq!(html.matches("<section>").count(), 3);
    assert!(html.contains("default-src 'none'"));
    for forbidden in ["<script", "https://", "http://", "src="] {
        assert!(!html.contains(forbidden));
    }
}

#[test]
fn rollout_adds_link_and_directional_evidence_without_clearing_existing_holds() {
    let mut args = vec![
        "infra",
        "assess",
        "--meraki",
        "north",
        "2026-01-01T00:00:00Z",
        "2026-01-01T00:02:00Z",
        "examples/qos/meraki.json",
    ];
    assert_eq!(run(&args, PILOT).status.code(), Some(0));
    let pending = PILOT.replacen("pass", "pending", 1);
    assert_eq!(run(&args, &pending).status.code(), Some(2));
    args[5] = "2026-01-01T00:03:00Z";
    let hold = run(&args, PILOT);
    assert_eq!(hold.status.code(), Some(2));
    let text = String::from_utf8(hold.stdout).unwrap();
    assert_eq!(text.matches(r#""Network":"pending""#).count(), 1);
    args.extend(["--calls", "south", "examples/qos/calls.tsv"]);
    let report = run(&args, PILOT);
    assert_eq!(report.status.code(), Some(1));
    let text = String::from_utf8(report.stdout).unwrap();
    assert!(text.contains(r#""Inbound":"pass","Outbound":"fail""#));
    args.extend(["--format", "html"]);
    let html = run(&args, PILOT);
    assert_eq!(html.status.code(), Some(1));
    assert!(String::from_utf8(html.stdout).unwrap().contains("two-way"));
    args[3] = MARKER;
    rejected(&args, PILOT);
    rejected(&["infra", "assess", "--calls", "north", MARKER], PILOT);
}
