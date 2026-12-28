use crate::snapshot::Check;
use crate::{Decision, Snapshot};
use std::fmt::Write;

struct Finding<'a> {
    severity: Decision,
    rule: &'static str,
    action: &'static str,
    name: Option<&'a str>,
}

pub struct Report<'a> {
    input: &'a Snapshot<'a>,
    decision: Decision,
    findings: Vec<Finding<'a>>,
    pub(crate) rows: Vec<(&'a Check<'a>, bool)>,
}

impl<'a> Report<'a> {
    pub(crate) fn new(input: &'a Snapshot<'a>) -> Self {
        Self {
            input,
            decision: Decision::ReviewRequired,
            findings: Vec::new(),
            rows: Vec::new(),
        }
    }

    pub(crate) fn note(
        &mut self,
        severity: Decision,
        rule: &'static str,
        action: &'static str,
        name: Option<&'a str>,
    ) {
        self.decision = self.decision.max(severity);
        self.findings.push(Finding {
            severity,
            rule,
            action,
            name,
        });
    }

    pub fn decision(&self) -> Decision {
        self.decision
    }

    /// Dynamic labels are validated by the snapshot and policy parsers.
    /// No unvalidated free text or subprocess output is interpolated.
    pub fn json(&self) -> String {
        let s = self.input;
        let mut out = format!(
            concat!(
                r#"{{"schema":"foxforge.report.v1","decision":"{}","authorized":false,"#,
                r#""repo":"{}","pr":{},"head":"{}","tested":"{}","state":"{}","draft":{},"#,
                r#""mergeable":"{}","merge_state":"{}","review":"{}","total":{},"#,
                r#""has_more":{},"checks":["#
            ),
            self.decision.name(),
            s.repo,
            s.number,
            s.head,
            s.tested,
            s.state,
            s.draft,
            s.mergeable,
            s.merge_state,
            s.review,
            s.total,
            s.more
        );
        for (i, (check, required)) in self.rows.iter().enumerate() {
            if i != 0 {
                out.push(',');
            }
            write!(
                out,
                r#"{{"kind":"{}","name":"{}","outcome":"{}","required":{}}}"#,
                check.kind, check.name, check.outcome, required
            )
            .unwrap();
        }
        out.push_str("],\"findings\":[");
        for (i, finding) in self.findings.iter().enumerate() {
            if i != 0 {
                out.push(',');
            }
            write!(
                out,
                r#"{{"severity":"{}","rule":"{}","action":"{}""#,
                finding.severity.name(),
                finding.rule,
                finding.action
            )
            .unwrap();
            if let Some(name) = finding.name {
                write!(out, r#","name":"{name}""#).unwrap();
            }
            out.push('}');
        }
        out.push_str("]}");
        out
    }

    pub fn markdown(&self) -> String {
        let s = self.input;
        let mut out = format!(
            "# {} #{}\n\n**{}** · No merge or release authorization.\n\n",
            s.repo,
            s.number,
            self.decision.name()
        );
        writeln!(out, "Head `{}`  ", s.head).unwrap();
        writeln!(out, "Check revision `{}`  ", s.tested).unwrap();
        writeln!(out, "Review {} · Merge state {}", s.review, s.merge_state).unwrap();
        writeln!(out, "\n## Checks ({} of {})\n", self.rows.len(), s.total).unwrap();
        if self.rows.is_empty() {
            out.push_str("No check evidence supplied.\n");
        }
        for (check, required) in &self.rows {
            let level = if *required { "required" } else { "observed" };
            writeln!(
                out,
                "- `{}` · {} · {} · {level}",
                check.name, check.kind, check.outcome
            )
            .unwrap();
        }
        out.push_str("\n## Next steps\n\n");
        if self.findings.is_empty() {
            out.push_str(
                "Ask a human reviewer to verify this revision and the scope of the checks.",
            );
        }
        for finding in &self.findings {
            write!(out, "- **{}** ", finding.rule).unwrap();
            if let Some(name) = finding.name {
                write!(out, "`{name}` ").unwrap();
            }
            writeln!(out, "{}", finding.action).unwrap();
        }
        out.trim_end().to_owned()
    }
}
