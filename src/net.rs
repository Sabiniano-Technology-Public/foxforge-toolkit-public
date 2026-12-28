//! Topology and receiver-report evidence from redacted files.
use foxforge::{Decision, MAX_BYTES};
use std::collections::{btree_map::Entry, BTreeMap, VecDeque};
use std::fmt::Write;

const USAGE: &str = "usage: foxforge net map | path FROM TO | rtcp CLOCK_HZ < evidence";
const INVALID: &str = "invalid topology evidence (see docs/net.md)";
const BAD_RR: &str = "invalid sanitized RTCP receiver report (see docs/net.md)";
type Graph<'a> = BTreeMap<&'a str, BTreeMap<&'a str, &'a str>>;
type Output = Result<(String, u8), &'static str>;

fn alias(id: &str) -> bool {
    let Some((role, number)) = id.split_once('-') else {
        return false;
    };
    matches!(
        role,
        "desk"
            | "pc"
            | "poe"
            | "meraki"
            | "vpn"
            | "voice"
            | "app"
            | "router"
            | "switch"
            | "ap"
            | "gateway"
            | "wan"
    ) && (1..=4).contains(&number.len())
        && !number.starts_with('0')
        && number.bytes().all(|b| b.is_ascii_digit())
}

fn topology(raw: &str) -> Result<Graph<'_>, &'static str> {
    let mut lines = raw.lines();
    if raw.len() > MAX_BYTES || lines.next() != Some("from\tto\tstate") {
        return Err(INVALID);
    }
    let mut graph = Graph::new();
    for (i, line) in lines.enumerate() {
        let mut fields = line.split('\t');
        let a = fields.next().filter(|id| alias(id)).ok_or(INVALID)?;
        let b = fields.next().filter(|id| alias(id)).ok_or(INVALID)?;
        let state = fields
            .next()
            .filter(|s| matches!(*s, "up" | "down" | "pending"))
            .ok_or(INVALID)?;
        if i >= 1024
            || a == b
            || fields.next().is_some()
            || graph.entry(a).or_default().insert(b, state).is_some()
        {
            return Err(INVALID);
        }
        graph.entry(b).or_default().insert(a, state);
    }
    if !(2..=256).contains(&graph.len()) {
        return Err(INVALID);
    }
    Ok(graph)
}

fn dot(graph: &Graph<'_>) -> String {
    let mut out = String::from("strict graph topology {\n  rankdir=LR;\n");
    for (&a, neighbors) in graph {
        for (&b, &state) in neighbors {
            if a < b {
                let style = match state {
                    "up" => "solid",
                    "down" => "dashed",
                    _ => "dotted",
                };
                writeln!(
                    out,
                    "  \"{a}\" -- \"{b}\" [label=\"{state}\", style={style}];"
                )
                .unwrap();
            }
        }
    }
    out.push('}');
    out
}

// Breadth-first traversal. Sorted neighbors break ties deterministically.
fn route<'a>(
    graph: &Graph<'a>,
    from: &'a str,
    to: &str,
    include_pending: bool,
) -> Option<Vec<&'a str>> {
    let mut parent = BTreeMap::from([(from, from)]);
    let mut queue = VecDeque::from([from]);
    while let Some(node) = queue.pop_front() {
        for (&next, &state) in &graph[node] {
            if state == "down" || (state == "pending" && !include_pending) {
                continue;
            }
            if let Entry::Vacant(entry) = parent.entry(next) {
                entry.insert(node);
                if next == to {
                    let mut path = vec![next];
                    let mut current = next;
                    while current != from {
                        current = parent[current];
                        path.push(current);
                    }
                    path.reverse();
                    return Some(path);
                }
                queue.push_back(next);
            }
        }
    }
    None
}

fn path(graph: &Graph<'_>, from: &str, to: &str) -> Output {
    if from == to || !graph.contains_key(from) || !graph.contains_key(to) {
        return Err("choose two different endpoints in this topology");
    }
    let (decision, path) = if let Some(confirmed) = route(graph, from, to, false) {
        (Decision::ReviewRequired, confirmed)
    } else if route(graph, from, to, true).is_some() {
        (Decision::Hold, Vec::new())
    } else {
        (Decision::Blocked, Vec::new())
    };
    let nodes = path
        .iter()
        .map(|id| format!(r#""{id}""#))
        .collect::<Vec<_>>()
        .join(",");
    let json = format!(
        r#"{{"schema":"foxforge.path.v1","decision":"{}","authorized":false,"from":"{from}","to":"{to}","path":[{nodes}]}}"#,
        decision.name()
    );
    Ok((json, super::exit_status(decision)))
}

// RFC 3550 sections 6.4.1 and 6.4.2. Input is one isolated RR, not a
// compound datagram. Retain no SSRC, sequence number or timestamp metadata.
fn receiver(clock: &str, raw: &str) -> Output {
    let hz = clock.parse::<u32>().map_err(|_| USAGE)?;
    if !(1000..=384000).contains(&hz) || hz.to_string() != clock || raw.len() > MAX_BYTES {
        return Err(BAD_RR);
    }
    let mut words = raw.split_ascii_whitespace();
    let mut word = || {
        let token = words.next().ok_or(BAD_RR)?;
        if token.len() != 8 || !token.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(BAD_RR);
        }
        u32::from_str_radix(token, 16).map_err(|_| BAD_RR)
    };
    let header = word()?;
    let count = (header >> 24) & 31;
    let length = 1 + count * 6;
    if header != (0x80c90000 | (count << 24) | length) || word()? != 0 {
        return Err(BAD_RR);
    }
    let mut reports = String::new();
    let mut decision = if count == 0 {
        Decision::Hold
    } else {
        Decision::ReviewRequired
    };
    for alias in 1..=count {
        if word()? != alias {
            return Err(BAD_RR);
        }
        let loss = word()?;
        let fraction = loss >> 24;
        let cumulative = ((loss << 8) as i32) >> 8;
        if word()? != 0 {
            return Err(BAD_RR);
        }
        let jitter = word()?;
        if word()? != 0 || word()? != 0 {
            return Err(BAD_RR);
        }
        let jitter_ms = f64::from(jitter) * 1000.0 / f64::from(hz);
        let loss_floor = f64::from(fraction) * 100.0 / 256.0;
        // The transmitted loss byte is truncated. A value of 2 spans 1%.
        if fraction >= 3 || jitter_ms >= 30.0 {
            decision = Decision::Blocked;
        } else if fraction == 2 {
            decision = decision.max(Decision::Hold);
        }
        if alias > 1 {
            reports.push(',');
        }
        write!(
            reports,
            r#"{{"block":{alias},"loss_floor_percent":{loss_floor},"cumulative_lost":{cumulative},"jitter_ms":{jitter_ms}}}"#
        ).unwrap();
    }
    if words.next().is_some() {
        return Err(BAD_RR);
    }
    let json = format!(
        r#"{{"schema":"foxforge.rtcp.v1","decision":"{}","authorized":false,"clock_hz":{hz},"reports":[{reports}]}}"#,
        decision.name()
    );
    Ok((json, super::exit_status(decision)))
}

pub fn run(args: &[String]) -> Output {
    let parts: Vec<_> = args.iter().map(String::as_str).collect();
    match parts.as_slice() {
        ["map"] => Ok((dot(&topology(&super::read_snapshot()?)?), 0)),
        ["path", from, to] => path(&topology(&super::read_snapshot()?)?, from, to),
        ["rtcp", clock] => receiver(clock, &super::read_snapshot()?),
        _ => Err(USAGE),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAP: &str = include_str!("../examples/net/topology.tsv");
    const RR: &str = include_str!("../examples/net/receiver.hex");

    #[test]
    fn map_draws_each_link_once_and_finds_a_confirmed_route() {
        let graph = topology(MAP).unwrap();
        let rendered = dot(&graph);
        assert_eq!(rendered.matches(" -- ").count(), 8);
        assert!(rendered.contains("label=\"pending\", style=dotted"));
        assert!(rendered.contains("label=\"down\", style=dashed"));
        let (json, code) = path(&graph, "desk-1", "voice-1").unwrap();
        assert_eq!(code, 0);
        assert!(json.contains(r#""path":["desk-1","poe-1","meraki-1","vpn-1","voice-1"]"#));
        assert_eq!(path(&graph, "voice-1", "desk-1").unwrap().1, 0);
        assert_eq!(path(&graph, "desk-1", "app-1").unwrap().1, 1);
        assert!(path(&graph, "desk-1", "desk-1").is_err());
        assert!(path(&graph, "api-key", "desk-1").is_err());
    }

    #[test]
    fn pending_is_never_a_shortcut() {
        let raw = format!("{MAP}desk-1\tvoice-1\tpending\n");
        let graph = topology(&raw).unwrap();
        assert_eq!(route(&graph, "desk-1", "voice-1", false).unwrap().len(), 5);
        let held = raw.replace("\tup", "\tdown");
        let (json, code) = path(&topology(&held).unwrap(), "desk-1", "voice-1").unwrap();
        assert_eq!(code, 2);
        assert!(json.contains(r#""path":[]"#));
        let shorter = raw.replace("pending", "up");
        let graph = topology(&shorter).unwrap();
        assert_eq!(route(&graph, "desk-1", "voice-1", false).unwrap().len(), 2);
    }

    #[test]
    fn rejects_bad_links_and_unredacted_endpoints() {
        for bad in [
            "desk-1\tpoe-1\tup",
            "poe-1\tdesk-1\tdown",
            "ap-1\tap-1\tup",
            "pc-1\tvpn-1\tunknown",
            "phone.example.invalid\tpc-1\tup",
            "desk-01\tpc-1\tup",
            "desk-2\tpc-1\tup\textra",
            "desk-2\";\tpc-1\tup",
        ] {
            assert!(topology(&format!("{MAP}{bad}")).is_err());
        }
        let mut large = String::from("from\tto\tstate\n");
        for id in 1..=256 {
            writeln!(large, "poe-1\tdesk-{id}\tup").unwrap();
        }
        assert!(topology(&large).is_err());
    }

    #[test]
    fn rr_decodes_fixed_point_loss_signed_count_and_jitter_ticks() {
        let (json, code) = receiver("8000", RR).unwrap();
        assert_eq!(code, 0);
        assert!(
            json.contains(r#""loss_floor_percent":0.390625,"cumulative_lost":3,"jitter_ms":10"#)
        );
        let duplicates = RR.replace("01000003", "00ffffff");
        let (json, code) = receiver("16000", &duplicates).unwrap();
        assert_eq!(code, 0);
        assert!(json.contains(r#""cumulative_lost":-1,"jitter_ms":5"#));
    }

    #[test]
    fn rr_uncertainty_holds_and_failure_dominates() {
        assert_eq!(receiver("8000", "80c90001 00000000").unwrap().1, 2);
        let uncertain = RR.replace("01000003", "02000003");
        assert_eq!(receiver("8000", &uncertain).unwrap().1, 2);
        let loss = RR.replace("01000003", "03000003");
        assert_eq!(receiver("8000", &loss).unwrap().1, 1);
        let jitter = RR.replace("00000050", "000000f0");
        assert_eq!(receiver("8000", &jitter).unwrap().1, 1);
        let two = format!(
            "{}00000002 02000003 00000000 00000050 00000000 00000000",
            loss.replace("81c90007", "82c9000d")
        );
        assert_eq!(receiver("8000", &two).unwrap().1, 1);
    }

    #[test]
    fn rr_rejects_bad_framing_or_metadata() {
        for bad in [
            RR.replace("81c90007", "81c80007"),
            RR.replace("81c90007", "a1c90007"),
            RR.replace("81c90007", "81c90008"),
            RR.replace("81c90007", "82c9000d"),
            RR.replace("00000001", "deadbeef"),
            RR.replacen("00000000", "00000002", 1),
            RR.replace("00000050", "0000000z"),
            format!("{RR} 00000000"),
        ] {
            assert!(receiver("8000", &bad).is_err());
        }
        assert!(receiver("0", RR).is_err());
        assert!(receiver("8000", &" ".repeat(MAX_BYTES + 1)).is_err());
    }
}
