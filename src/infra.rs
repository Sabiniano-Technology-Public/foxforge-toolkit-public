//! Offline, read-only assessment of one rollout wave.
use crate::{Decision, MAX_BYTES};
use std::collections::BTreeSet;
use std::fmt::Write;

const INVALID: &str = "invalid foxinfra-v1 evidence";
const CHECKS: [&str; 6] = [
    "Network", "Sign-in", "Inbound", "Outbound", "Rollback", "Support",
];
const GUIDE: [&str; 6] = [
    "Verify connectivity from the user device.",
    "Sign in and open the required application.",
    "Call in and confirm the correct desk answers.",
    "Place an outgoing call and verify two-way audio.",
    "Confirm a tested recovery path and owner.",
    "Confirm the support team has the handoff.",
];

#[derive(Debug)]
struct Site<'a> {
    id: &'a str,
    planned: u32,
    verified: u32,
    checks: [&'a str; 6],
}

#[derive(Debug)]
pub struct Wave<'a> {
    id: &'a str,
    expected_sites: usize,
    expected_users: u32,
    planned: u32,
    verified: u32,
    sites: Vec<Site<'a>>,
    decision: Decision,
}

fn label(value: &str) -> bool {
    (1..=32).contains(&value.len())
        && value.as_bytes()[0].is_ascii_lowercase()
        && value
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
}

fn count(value: &str) -> Result<u32, &'static str> {
    let n = value.parse::<u32>().map_err(|_| INVALID)?;
    (n.to_string() == value).then_some(n).ok_or(INVALID)
}

impl<'a> Wave<'a> {
    pub fn parse(input: &'a str) -> Result<Self, &'static str> {
        if input.len() > MAX_BYTES {
            return Err(INVALID);
        }
        let mut lines = input.lines();
        let mut header = lines.next().ok_or(INVALID)?.split('\t');
        if header.next() != Some("foxinfra-v1") {
            return Err(INVALID);
        }
        let id = header.next().filter(|s| label(s)).ok_or(INVALID)?;
        let expected_sites = count(header.next().ok_or(INVALID)?)? as usize;
        let expected_users = count(header.next().ok_or(INVALID)?)?;
        if header.next().is_some() || !(1..=256).contains(&expected_sites) || expected_users == 0 {
            return Err(INVALID);
        }
        let mut result = Self {
            id,
            expected_sites,
            expected_users,
            planned: 0,
            verified: 0,
            sites: Vec::new(),
            decision: Decision::ReviewRequired,
        };
        let mut ids = BTreeSet::new();
        for line in lines {
            let mut fields = line.split('\t');
            let id = fields.next().filter(|s| label(s)).ok_or(INVALID)?;
            let planned = count(fields.next().ok_or(INVALID)?)?;
            let verified = count(fields.next().ok_or(INVALID)?)?;
            if !ids.insert(id) || ids.len() > expected_sites || verified > planned || planned == 0 {
                return Err(INVALID);
            }
            result.planned = result.planned.checked_add(planned).ok_or(INVALID)?;
            if result.planned > expected_users {
                return Err(INVALID);
            }
            result.verified += verified;
            let mut checks = [""; 6];
            for check in &mut checks {
                *check = fields.next().ok_or(INVALID)?;
                result.decision = result.decision.max(match *check {
                    "pass" => Decision::ReviewRequired,
                    "pending" => Decision::Hold,
                    "fail" => Decision::Blocked,
                    _ => return Err(INVALID),
                });
            }
            if fields.next().is_some() {
                return Err(INVALID);
            }
            result.sites.push(Site {
                id,
                planned,
                verified,
                checks,
            });
        }
        if result.sites.len() < expected_sites || result.verified < expected_users {
            result.decision = result.decision.max(Decision::Hold);
        }
        Ok(result)
    }

    /// Supplement a site without letting a successful probe clear an existing hold.
    pub fn constrain_quality(
        &mut self,
        id: &str,
        network: Decision,
        calls: [Decision; 2],
    ) -> Result<(), &'static str> {
        let site = self
            .sites
            .iter_mut()
            .find(|s| s.id == id)
            .ok_or("unknown evidence site")?;
        for (index, outcome) in [(0, network), (2, calls[0]), (3, calls[1])] {
            self.decision = self.decision.max(outcome);
            let check = &mut site.checks[index];
            match outcome {
                Decision::Blocked => *check = "fail",
                Decision::Hold if *check == "pass" => *check = "pending",
                _ => {}
            }
        }
        Ok(())
    }

    pub fn decision(&self) -> Decision {
        self.decision
    }

    // Only validated ASCII identifiers, fixed enums and integers reach either renderer.
    pub fn json(&self) -> String {
        let mut out = format!(
            concat!(
                r#"{{"schema":"foxforge.infra.v1","wave":"{}","decision":"{}","authorized":false,"#,
                r#""expected_sites":{},"expected_users":{},"planned":{},"verified":{},"sites":["#
            ),
            self.id,
            self.decision.name(),
            self.expected_sites,
            self.expected_users,
            self.planned,
            self.verified
        );
        for (i, site) in self.sites.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            write!(
                out,
                r#"{{"id":"{}","planned":{},"verified":{},"checks":{{"#,
                site.id, site.planned, site.verified
            )
            .unwrap();
            for (j, (name, value)) in CHECKS.iter().zip(site.checks).enumerate() {
                if j > 0 {
                    out.push(',');
                }
                write!(out, r#""{name}":"{value}""#).unwrap();
            }
            out.push_str("}}");
        }
        out.push_str("]}");
        out
    }

    fn panel(&self) -> String {
        let (class, title) = match self.decision {
            Decision::Blocked => ("fail", "Blocked"),
            Decision::Hold => ("pending", "On hold"),
            Decision::ReviewRequired => ("pass", "Human review required"),
        };
        let mut out = format!(
            concat!(
                "<section><header><h2>{}</h2><strong class=\"{}\">{}</strong></header>",
                "<p>{} of {} people verified &middot; {} of {} sites reported</p>",
                "<div class=\"grid\"><table><thead><tr><th>Site</th><th>Verified</th>"
            ),
            self.id,
            class,
            title,
            self.verified,
            self.expected_users,
            self.sites.len(),
            self.expected_sites
        );
        for name in CHECKS {
            write!(out, "<th>{name}</th>").unwrap();
        }
        out.push_str("</tr></thead><tbody>");
        let mut actions = String::new();
        if self.sites.len() != self.expected_sites || self.planned != self.expected_users {
            actions.push_str("<li>Reconcile the reported sites and headcounts with the plan.</li>");
        }
        for site in &self.sites {
            write!(
                out,
                "<tr><th>{}</th><td>{}/{}</td>",
                site.id, site.verified, site.planned
            )
            .unwrap();
            if site.verified < site.planned {
                write!(
                    actions,
                    "<li><b>{}</b> Verify the remaining {} people.</li>",
                    site.id,
                    site.planned - site.verified
                )
                .unwrap();
            }
            for (state, action) in site.checks.iter().zip(GUIDE) {
                write!(out, "<td class=\"{state}\">{state}</td>").unwrap();
                if *state != "pass" {
                    write!(actions, "<li><b>{}</b> {action}</li>", site.id).unwrap();
                }
            }
            out.push_str("</tr>");
        }
        if actions.is_empty() {
            actions
                .push_str("<li>Ask the change owner to review the scope and test evidence.</li>");
        }
        write!(
            out,
            "</tbody></table></div><h3>Next steps</h3><ul>{actions}</ul></section>"
        )
        .unwrap();
        out
    }

    pub fn html(&self) -> String {
        document("Rollout assessment", &self.panel())
    }
}

fn document(title: &str, body: &str) -> String {
    include_str!("rollout.html")
        .replace("{title}", title)
        .replace("{body}", body)
}

pub fn demo() -> Result<String, &'static str> {
    let mut body =
        String::from("<p>Fictional data. Select a scenario to compare the evidence.</p>");
    for (i, (label, input)) in [
        ("Pilot", include_str!("../fixtures/infra-pilot.tsv")),
        ("Incomplete", include_str!("../fixtures/infra-hold.tsv")),
        ("Failed call", include_str!("../fixtures/infra-block.tsv")),
    ]
    .iter()
    .enumerate()
    {
        let selected = if i == 0 { " checked" } else { "" };
        write!(
            body,
            "<input type=\"radio\" id=\"s{i}\" name=\"view\"{selected}><label for=\"s{i}\">{label}</label>"
        )
        .unwrap();
        body.push_str(&Wave::parse(input)?.panel());
    }
    Ok(document("Remote work readiness", &body))
}
