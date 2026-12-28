//! Offline audit of one network's Meraki MS switch QoS classifiers.
use foxforge::{Decision, MAX_BYTES};
use std::collections::BTreeSet;

const INVALID: &str = "invalid Meraki switch QoS rules (see docs/rules.md)";
type Parsed<T> = Result<T, &'static str>;
type Ports = (u16, u16);
const ANY: Ports = (1, u16::MAX);

fn trim(s: &str) -> &str {
    s.trim_matches([' ', '\n', '\r', '\t'])
}

fn quoted(s: &str) -> Parsed<&str> {
    s.strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .ok_or(INVALID)
}

fn number(s: &str, min: u16, max: u16) -> Parsed<u16> {
    let n = s.parse::<u16>().map_err(|_| INVALID)?;
    if !(min..=max).contains(&n) || n.to_string() != s {
        return Err(INVALID);
    }
    Ok(n)
}

fn ports(single: Option<&str>, range: Option<&str>) -> Parsed<(Ports, bool)> {
    let single = single.map(|v| number(v, 1, u16::MAX)).transpose()?;
    if let Some(raw) = range {
        let (a, b) = quoted(raw)?.split_once('-').ok_or(INVALID)?;
        let low = number(a, 1, u16::MAX)?;
        let high = number(b, low, u16::MAX)?;
        // No precedence is assumed if both a port and range are specified.
        return Ok(((low, high), single.is_some()));
    }
    Ok((single.map_or(ANY, |p| (p, p)), false))
}

#[derive(PartialEq)]
struct Rule<'a> {
    vlan: Option<u16>,
    protocol: &'a str,
    src: Ports,
    dst: Ports,
    dscp: i16,
    ambiguous: bool,
}

impl Rule<'_> {
    fn intersects(&self, other: &Self) -> bool {
        let overlap = |a: Ports, b: Ports| a.0 <= b.1 && b.0 <= a.1;
        let any = self.protocol == "ANY" || other.protocol == "ANY";
        (self.vlan.is_none() || other.vlan.is_none() || self.vlan == other.vlan)
            && (any || self.protocol == other.protocol)
            && overlap(self.src, other.src)
            && overlap(self.dst, other.dst)
    }
}

// No accepted key or scalar can contain escapes, commas, colons or braces.
fn rule<'a>(object: &'a str, ids: &mut BTreeSet<&'a str>) -> Parsed<Rule<'a>> {
    const KEYS: [&str; 8] = [
        "id",
        "vlan",
        "protocol",
        "srcPort",
        "srcPortRange",
        "dstPort",
        "dstPortRange",
        "dscp",
    ];
    let mut fields = [None; KEYS.len()];
    for pair in object.split(',') {
        let (key, value) = pair.split_once(':').ok_or(INVALID)?;
        let name = quoted(trim(key))?;
        let i = KEYS.iter().position(|k| *k == name).ok_or(INVALID)?;
        if fields[i].replace(trim(value)).is_some() {
            return Err(INVALID);
        }
    }
    let [id, vlan, protocol, src, src_range, dst, dst_range, dscp] = fields;
    if let Some(raw) = id {
        let id = quoted(raw)?;
        if !(1..=32).contains(&id.len())
            || !id.bytes().all(|b| b.is_ascii_digit())
            || !ids.insert(id)
        {
            return Err(INVALID);
        }
    }
    let vlan = match vlan.ok_or(INVALID)? {
        "null" => None,
        v => Some(number(v, 1, 4094)?),
    };
    let protocol = quoted(protocol.ok_or(INVALID)?)?;
    let selectors = [src, src_range, dst, dst_range].map(|v| v.filter(|s| *s != "null"));
    match protocol {
        "ANY" if selectors.iter().all(Option::is_none) => {}
        "TCP" | "UDP" => {}
        _ => return Err(INVALID),
    }
    let [src, src_range, dst, dst_range] = selectors;
    let (src, mixed_src) = ports(src, src_range)?;
    let (dst, mixed_dst) = ports(dst, dst_range)?;
    let dscp = match dscp.ok_or(INVALID)? {
        "-1" => -1,
        n => number(n, 0, 63)? as i16,
    };
    Ok(Rule {
        vlan,
        protocol,
        src,
        dst,
        dscp,
        ambiguous: mixed_src || mixed_dst,
    })
}

fn parse(input: &str) -> Parsed<Vec<Rule<'_>>> {
    if input.len() > MAX_BYTES {
        return Err(INVALID);
    }
    let array = trim(input)
        .strip_prefix('[')
        .and_then(|v| v.strip_suffix(']'))
        .ok_or(INVALID)?;
    let mut rest = trim(array);
    let mut rules = Vec::new();
    let mut ids = BTreeSet::new();
    while !rest.is_empty() {
        if rules.len() == 512 {
            return Err(INVALID);
        }
        let (object, tail) = rest
            .strip_prefix('{')
            .and_then(|s| s.split_once('}'))
            .ok_or(INVALID)?;
        rules.push(rule(object, &mut ids)?);
        rest = trim(tail);
        if !rest.is_empty() {
            rest = trim(rest.strip_prefix(',').ok_or(INVALID)?);
            if rest.is_empty() {
                return Err(INVALID);
            }
        }
    }
    Ok(rules)
}

pub(super) fn audit(input: &str) -> Parsed<(String, u8)> {
    let rules = parse(input)?;
    let mut duplicate_pairs = 0;
    let mut action_overlaps = 0;
    let mut first_pair = String::from("null");
    for (i, a) in rules.iter().enumerate() {
        for (j, b) in rules[..i].iter().enumerate() {
            if a.ambiguous || b.ambiguous {
                continue;
            }
            if a == b {
                duplicate_pairs += 1;
            } else if a.dscp != b.dscp && a.intersects(b) {
                action_overlaps += 1;
            } else {
                continue;
            }
            if first_pair == "null" {
                first_pair = format!("[{},{}]", j + 1, i + 1);
            }
        }
    }
    let count = |f: fn(&Rule) -> bool| rules.iter().filter(|r| f(r)).count();
    let ambiguous = count(|r| r.ambiguous);
    let decision = if rules.is_empty() || ambiguous + duplicate_pairs + action_overlaps > 0 {
        Decision::Hold
    } else {
        Decision::ReviewRequired
    };
    let vlans: BTreeSet<_> = rules.iter().filter_map(|r| r.vlan).collect();
    let json = format!(
        concat!(
            r#"{{"schema":"foxforge.meraki-rules.v1","decision":"{}","authorized":false,"#,
            r#""rules":{},"distinct_vlans":{},"any_vlan":{},"any_protocol":{},"tcp":{},"udp":{},"#,
            r#""source_limited":{},"destination_limited":{},"#,
            r#""trust":{},"mark_zero":{},"mark_46":{},"#,
            r#""ambiguous":{},"duplicate_pairs":{},"action_overlaps":{},"first_pair":{}}}"#
        ),
        decision.name(),
        rules.len(),
        vlans.len(),
        count(|r| r.vlan.is_none()),
        count(|r| r.protocol == "ANY"),
        count(|r| r.protocol == "TCP"),
        count(|r| r.protocol == "UDP"),
        count(|r| !r.ambiguous && r.src != ANY),
        count(|r| !r.ambiguous && r.dst != ANY),
        count(|r| r.dscp == -1),
        count(|r| r.dscp == 0),
        count(|r| r.dscp == 46),
        ambiguous,
        duplicate_pairs,
        action_overlaps,
        first_pair
    );
    Ok((json, super::exit_status(decision)))
}

#[cfg(not(target_arch = "wasm32"))]
pub fn run() -> Parsed<(String, u8)> {
    audit(&super::read_snapshot()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    const INPUT: &str = include_str!("../examples/net/rules.json");

    #[test]
    fn imports_scoped_and_wildcard_rules_without_exporting_selectors() {
        let (json, code) = audit(INPUT).unwrap();
        assert_eq!(code, 0);
        assert!(json.contains(r#""trust":1,"mark_zero":1,"mark_46":1"#));
        assert!(!json.contains("16384"));
        assert!(!json.contains("916472"));
        assert_eq!(audit("[]").unwrap().1, 2);
    }

    #[test]
    fn detects_order_sensitive_actions_on_inclusive_endpoints() {
        let changed = INPUT.replace("20000-21000", "19000-21000");
        let (json, code) = audit(&changed).unwrap();
        assert_eq!(code, 2);
        assert!(json.contains(r#""action_overlaps":1,"first_pair":[1,2]"#));
        let other_vlan = changed.replacen("null", "200", 1);
        assert_eq!(audit(&other_vlan).unwrap().1, 0);
    }
}
