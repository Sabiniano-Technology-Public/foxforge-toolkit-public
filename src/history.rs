//! Portable, reproducible journal of sanitized QoS evidence.
#[path = "sqlite.rs"]
mod sqlite;

use super::qos::{inspect, Report};
use foxforge::{Decision, MAX_BYTES};
use std::collections::BTreeMap;
use std::fmt::Write;

type ResultOf<T> = Result<T, &'static str>;
const INVALID: &str = "invalid history record";
const USAGE: &str = "history record SITE EPOCH meraki|calls|assess, merge, reports [--workspace], trend, metrics, queue, search TERM..., similar SITE EPOCH SOURCE, sqlite NEW_PATH, sql [--fts5]";
const LIMIT: usize = 1024 * 1024;

struct Row<'a> {
    site: &'a str,
    time: u64,
    observation: Report,
    line: &'a str,
}

fn epoch_seconds(s: &str) -> ResultOf<u64> {
    let time = s.parse::<u64>().map_err(|_| INVALID)?;
    if !(1..=253402300799).contains(&time) || time.to_string() != s {
        return Err(INVALID);
    }
    Ok(time)
}

fn parse(line: &str) -> ResultOf<Row<'_>> {
    let fields: Vec<_> = line.splitn(5, '\t').collect();
    let ["ffh1", site, epoch, command, payload] = fields.as_slice() else {
        return Err(INVALID);
    };
    let time = epoch_seconds(epoch)?;
    if !(1..=32).contains(&site.len())
        || !site.as_bytes()[0].is_ascii_lowercase()
        || !site
            .bytes()
            .all(|v| v.is_ascii_lowercase() || v.is_ascii_digit() || v == b'-')
        || payload.len() > MAX_BYTES * 2
        || payload.contains(['\t', '\r'])
    {
        return Err(INVALID);
    }
    // No backslashes are valid in any accepted observation before escaping.
    let raw = payload.replace("\\t", "\t").replace("\\n", "\n");
    if raw.len() > MAX_BYTES || raw.contains('\\') {
        return Err(INVALID);
    }
    let observation = inspect(command, &raw)?;
    Ok(Row {
        site,
        time,
        observation,
        line,
    })
}

fn records(input: &str) -> ResultOf<Vec<Row<'_>>> {
    let mut map = BTreeMap::new();
    for line in input.lines() {
        let row = parse(line)?;
        let key = (row.time, row.site, row.observation.source);
        if map.insert(key, row).is_some_and(|prev| prev.line != line) {
            return Err("conflicting records for one site, time and source");
        }
        if map.len() > 4096 {
            return Err("too many history records");
        }
    }
    if map.is_empty() {
        return Err(INVALID);
    }
    Ok(map.into_values().collect())
}

fn p95(mut peaks: Vec<f64>) -> String {
    if peaks.is_empty() {
        return "-".to_owned();
    }
    peaks.sort_by(f64::total_cmp);
    peaks[(peaks.len() * 95).div_ceil(100) - 1].to_string()
}

fn trend(rows: &[Row<'_>]) -> String {
    let mut groups = BTreeMap::new();
    for r in rows {
        groups
            .entry((r.site, r.observation.source))
            .or_insert_with(Vec::new)
            .push(r);
    }
    let mut out = concat!(
        "site\tsource\twindows\tfirst_epoch\tlast_epoch\tblocked\theld",
        "\tp95_peak_jitter_ms\tobserved_windows\tp95_peak_delay_ms\tdelay_windows",
        "\tp95_peak_loss_percent\tloss_windows"
    )
    .to_owned();
    for ((site, source), group) in groups {
        let mut blocked = 0;
        let mut held = 0;
        let mut peaks = [Vec::new(), Vec::new(), Vec::new()];
        for r in &group {
            match r.observation.decision() {
                Decision::Blocked => blocked += 1,
                Decision::Hold => held += 1,
                Decision::ReviewRequired => {}
            }
            for (values, reading) in peaks.iter_mut().zip(r.observation.maxima) {
                values.extend(reading);
            }
        }
        write!(
            out,
            "\n{site}\t{source}\t{}\t{}\t{}\t{blocked}\t{held}",
            group.len(),
            group[0].time,
            group.last().unwrap().time
        )
        .unwrap();
        let [delay, jitter, loss] = peaks;
        for metric in [jitter, delay, loss] {
            let count = metric.len();
            write!(out, "\t{}\t{count}", p95(metric)).unwrap();
        }
    }
    out
}

fn similar(rows: &[Row<'_>], site: &str, epoch: &str, source: &str) -> ResultOf<String> {
    let point = |r: &Row<'_>| {
        let obs = &r.observation;
        if obs.incomplete > 0
            || (matches!(obs.source, "cisco" | "teams") && obs.directions().contains(&"pending"))
        {
            return None;
        }
        let [delay, jitter, loss] = obs.maxima;
        Some([delay? / 150.0, jitter? / 30.0, loss?])
    };
    let time = epoch_seconds(epoch)?;
    let target = rows
        .iter()
        .find(|r| r.site == site && r.time == time && r.observation.source == source)
        .ok_or(INVALID)?;
    let [x, y, z] = point(target).ok_or("target needs complete readings")?;
    let mut hits = Vec::new();
    for r in rows {
        if r.observation.source != source || r.line == target.line {
            continue;
        }
        if let Some([a, b, c]) = point(r) {
            hits.push((
                ((a - x).powi(2) + (b - y).powi(2) + (c - z).powi(2)).sqrt(),
                r,
            ));
        }
    }
    hits.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out = "site\tepoch\tsource\tdistance".to_owned();
    for (d, r) in hits.into_iter().take(10) {
        write!(out, "\n{}\t{}\t{}\t{:.6}", r.site, r.time, source, d).unwrap();
    }
    Ok(out)
}

fn sql(rows: &[Row<'_>], fts: bool) -> String {
    let mut text = include_str!("history.sql").to_owned();
    for r in rows {
        let obs = &r.observation;
        let state = obs.decision().name();
        let [inbound, outbound] = obs.directions();
        let [latency, jitter, loss] = obs
            .maxima
            .map(|x| x.map_or_else(|| "NULL".to_owned(), |v| v.to_string()));
        // Site is an ASCII label. All other text values come from closed enums.
        writeln!(
            text,
            "INSERT INTO observations VALUES ('{}',{},'{}','{state}',{},{},{},{latency},{jitter},{loss},'{inbound}','{outbound}');",
            r.site, r.time, obs.source, obs.samples, obs.incomplete, obs.violations
        )
        .unwrap();
    }
    if fts {
        text.push_str(concat!(
            "CREATE VIRTUAL TABLE search_index USING fts5(",
            "site,source,decision,inbound,outbound,epoch UNINDEXED);\n",
            "INSERT INTO search_index SELECT site,source,decision,inbound,outbound,epoch ",
            "FROM observations;\n"
        ));
    }
    text.push_str("COMMIT;");
    text
}

fn search(rows: &[Row<'_>], terms: &[&str]) -> ResultOf<String> {
    if !(1..=8).contains(&terms.len()) {
        return Err(USAGE);
    }
    let mut hits: Vec<_> = rows.iter().collect();
    for term in terms {
        if term.is_empty() || term.len() > 40 {
            return Err(USAGE);
        }
        match term.split_once('=') {
            Some(("site", value)) => hits.retain(|r| r.site == value),
            Some(("source", value)) => hits.retain(|r| r.observation.source == value),
            Some(("decision", value)) => hits.retain(|r| r.observation.decision().name() == value),
            Some(("since", value)) => {
                let time = epoch_seconds(value)?;
                hits.retain(|r| r.time >= time);
            }
            Some(("before", value)) => {
                let time = epoch_seconds(value)?;
                hits.retain(|r| r.time < time);
            }
            Some(_) => return Err(USAGE),
            None => hits.retain(|r| {
                r.site.contains(*term)
                    || r.observation.source.contains(*term)
                    || r.observation.decision().name().contains(*term)
            }),
        }
    }
    if hits.is_empty() {
        return Err("no matching history");
    }
    Ok(hits
        .into_iter()
        .map(|r| r.line)
        .collect::<Vec<_>>()
        .join("\n"))
}

fn metrics(rows: &[Row<'_>]) -> String {
    let mut counts = BTreeMap::new();
    for row in rows {
        let obs = &row.observation;
        let key = (obs.source, obs.decision().name());
        *counts.entry(key).or_insert(0_u32) += 1;
    }
    let mut out = String::from("# TYPE foxforge_qos_windows gauge");
    for ((source, decision), n) in counts {
        write!(
            out,
            r#"
foxforge_qos_windows{{source="{source}",decision="{decision}"}} {n}"#
        )
        .unwrap();
    }
    out
}

fn queue(rows: &[Row<'_>]) -> String {
    use foxforge::Decision;
    // The journal is sorted by time. A later observation replaces only its own source.
    let mut latest = BTreeMap::new();
    for row in rows {
        latest.insert((row.site, row.observation.source), row);
    }
    let mut items = Vec::new();
    for ((site, source), row) in latest {
        let decision = row.observation.decision();
        if decision != Decision::ReviewRequired {
            items.push((std::cmp::Reverse(decision), row.time, site, source));
        }
    }
    items.sort_unstable();
    let mut out = String::from("site\tepoch\tsource\tdecision");
    for (decision, time, site, source) in items {
        write!(out, "\n{site}\t{time}\t{source}\t{}", decision.0.name()).unwrap();
    }
    out
}

pub(super) fn process(args: &[&str], input: &str) -> ResultOf<String> {
    if input.len() > LIMIT {
        return Err("history exceeds 1 MiB");
    }
    if let ["record", site, epoch, cmd] = args {
        if site.contains(['\t', '\r', '\n'])
            || epoch.contains(['\t', '\r', '\n'])
            || cmd.contains(['\t', '\r', '\n'])
            || input.contains('\\')
            || input.len() > MAX_BYTES
        {
            return Err(INVALID);
        }
        let raw = input.replace("\r\n", "\n");
        if raw.contains('\r') {
            return Err(INVALID);
        }
        let payload = raw.replace('\t', "\\t").replace('\n', "\\n");
        let row = format!("ffh1\t{site}\t{epoch}\t{cmd}\t{payload}");
        parse(&row)?;
        return Ok(row);
    }
    let rows = records(input)?;
    match args {
        ["merge"] => Ok(rows.iter().map(|r| r.line).collect::<Vec<_>>().join("\n")),
        ["trend"] => Ok(trend(&rows)),
        ["queue"] => Ok(queue(&rows)),
        ["metrics"] => Ok(metrics(&rows)),
        ["sqlite", path] => sqlite::save(&rows, path),
        ["sql"] | ["sql", "--fts5"] => Ok(sql(&rows, args.len() == 2)),
        ["reports", "--workspace"] => {
            if rows.len() > 200 || rows.iter().any(|r| r.site != rows[0].site) {
                return Err("workspace requires one site and at most 200 reports");
            }
            let reports = rows
                .iter()
                .map(|r| r.observation.finish().0)
                .collect::<Vec<_>>();
            Ok(format!("[{}]", reports.join(",")))
        }
        ["reports"] => Ok(rows
            .iter()
            .map(|r| {
                format!(
                    r#"{{"site":"{}","epoch":{},"report":{}}}"#,
                    r.site,
                    r.time,
                    r.observation.finish().0
                )
            })
            .collect::<Vec<_>>()
            .join("\n")),
        ["similar", site, time, source] => similar(&rows, site, time, source),
        ["search", terms @ ..] => search(&rows, terms),
        _ => Err(USAGE),
    }
}

pub fn run(args: &[String]) -> ResultOf<(String, u8)> {
    use std::io::{self, IsTerminal, Read};
    if io::stdin().is_terminal() {
        return Err(USAGE);
    }
    let mut input = String::new();
    io::stdin()
        .lock()
        .take((LIMIT + 1) as u64)
        .read_to_string(&mut input)
        .map_err(|_| INVALID)?;
    let fields = args.iter().map(String::as_str).collect::<Vec<_>>();
    Ok((process(&fields, &input)?, 0))
}

#[cfg(test)]
mod tests {
    use super::*;
    const EXAMPLE: &str = include_str!("../examples/qos/meraki.json");
    #[test]
    fn replay_and_conflicts() {
        let a = process(&["record", "alpha", "1", "meraki"], EXAMPLE).unwrap();
        let b = process(
            &["record", "alpha", "2", "meraki"],
            &EXAMPLE.replace("0.12", "1.12"),
        )
        .unwrap();
        let journal = format!("{b}\n{a}\n{b}");
        assert_eq!(process(&["merge"], &journal).unwrap(), format!("{a}\n{b}"));
        assert_eq!(process(&["search", "blocked"], &journal).unwrap(), b);
        assert!(process(&["trend"], &journal)
            .unwrap()
            .contains("alpha\tmeraki\t2\t1\t2\t1\t0\t8\t2"));
        assert!(process(&["similar", "alpha", "1", "meraki"], &journal)
            .unwrap()
            .contains("0.620000"));
        assert!(process(&["merge"], &format!("{a}\n{}", a.replace("0.12", "1.12"))).is_err());
        assert!(process(&["record", "a'", "2", "meraki"], EXAMPLE).is_err());
        assert!(process(&["record", "a\t1", "2", "meraki"], EXAMPLE).is_err());
        assert!(process(&["sql"], "").is_err());
        assert!(process(&["trend"], &"x".repeat(LIMIT + 1)).is_err());
    }
}
