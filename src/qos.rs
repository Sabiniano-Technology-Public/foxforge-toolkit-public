//! Offline assessment of one link or one set of endpoint tests.
use foxforge::{Decision, MAX_BYTES};

const INVALID: &str = "invalid QoS evidence (see docs/qos.md)";
const USAGE: &str = "usage: foxforge qos meraki [--window START END] | assess | calls < evidence";
pub(super) const MERAKI_LIMIT: usize = 1024 * 1024;
const MEASUREMENTS: &str = "source\tlatency_ms\tjitter_ms\tloss_percent";
const CALLS: &str = "platform\tdirection\tresult\tone_way_ms\tjitter_ms\tloss_percent";
type Metrics = [Option<f64>; 3];
type ResultOf<T> = Result<T, &'static str>;

#[derive(Default)]
pub(super) struct Report {
    pub(super) source: &'static str,
    pub(super) samples: u32,
    pub(super) incomplete: u32,
    pub(super) violations: u32,
    pub(super) maxima: Metrics,
    directions: [Option<Decision>; 2],
}

fn status(value: Decision) -> &'static str {
    match value {
        Decision::ReviewRequired => "pass",
        Decision::Blocked => "fail",
        Decision::Hold => "pending",
    }
}

impl Report {
    fn record(
        &mut self,
        metrics: Metrics,
        direction: Option<usize>,
        failed: bool,
        pending: bool,
    ) -> ResultOf<()> {
        if self.samples == 4096 {
            return Err(INVALID);
        }
        self.samples += 1;
        let [delay, jitter, loss] = metrics;
        // Uplink probe delay cannot establish one-way mouth-to-ear delay.
        let breach = failed
            || (self.source != "meraki" && delay.is_some_and(|v| v > 150.0))
            || jitter.is_some_and(|v| v >= 30.0)
            || loss.is_some_and(|v| v >= 1.0);
        let partial = pending || metrics.contains(&None);
        self.incomplete += u32::from(partial);
        self.violations += u32::from(breach);
        for (high, reading) in self.maxima.iter_mut().zip(metrics) {
            if reading > *high {
                *high = reading;
            }
        }
        if let Some(i) = direction {
            let outcome = if breach {
                Decision::Blocked
            } else if partial {
                Decision::Hold
            } else {
                Decision::ReviewRequired
            };
            self.directions[i] = self.directions[i].max(Some(outcome));
        }
        Ok(())
    }

    pub(super) fn call_decisions(&self) -> [Decision; 2] {
        self.directions.map(|d| d.unwrap_or(Decision::Hold))
    }

    pub(super) fn directions(&self) -> [&'static str; 2] {
        self.call_decisions().map(status)
    }

    pub(super) fn decision(&self) -> Decision {
        let missing_call =
            matches!(self.source, "cisco" | "teams") && self.directions.contains(&None);
        if self.violations > 0 {
            Decision::Blocked
        } else if self.incomplete > 0 || self.samples == 0 || missing_call {
            Decision::Hold
        } else {
            Decision::ReviewRequired
        }
    }

    pub(super) fn finish(&self) -> (String, u8) {
        let decision = self.decision();
        let [inbound, outbound] = self.directions();
        let [delay, jitter, loss] = self
            .maxima
            .map(|n| n.map_or_else(|| "null".into(), |v| v.to_string()));
        let (probe, one_way) = if self.source == "meraki" {
            (delay.as_str(), "null")
        } else {
            ("null", delay.as_str())
        };
        let json = format!(
            concat!(
                r#"{{"schema":"foxforge.qos.v1","source":"{}","decision":"{}","authorized":false,"#,
                r#""samples":{},"incomplete":{},"violations":{},"max_probe_latency_ms":{},"#,
                r#""max_one_way_ms":{},"max_jitter_ms":{},"max_loss_percent":{},"#,
                r#""inbound":"{}","outbound":"{}"}}"#
            ),
            self.source,
            decision.name(),
            self.samples,
            self.incomplete,
            self.violations,
            probe,
            one_way,
            jitter,
            loss,
            inbound,
            outbound
        );
        (json, super::exit_status(decision))
    }
}

fn digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

fn unsigned(s: &str) -> bool {
    digits(s) && (s.len() == 1 || !s.starts_with('0'))
}

fn number(s: &str, limit: f64, missing: &str) -> ResultOf<Option<f64>> {
    if s == missing {
        return Ok(None);
    }
    let whole = if let Some((whole, decimals)) = s.split_once('.') {
        if !digits(decimals) || decimals.len() > 9 {
            return Err(INVALID);
        }
        whole
    } else {
        s
    };
    if !unsigned(whole) || whole.len() > 5 {
        return Err(INVALID);
    }
    let n = s.parse::<f64>().map_err(|_| INVALID)?;
    (n <= limit).then_some(Some(n)).ok_or(INVALID)
}

fn tsv(input: &str, calls: bool) -> ResultOf<Report> {
    let mut lines = input.lines();
    if lines.next() != Some(if calls { CALLS } else { MEASUREMENTS }) {
        return Err(INVALID);
    }
    let mut report = Report::default();
    for line in lines {
        let mut row = line.split('\t');
        let source = match (calls, row.next()) {
            (true, Some("cisco")) => "cisco",
            (true, Some("teams")) => "teams",
            (false, Some("meraki")) => "meraki",
            (false, Some("one-way")) => "one-way",
            _ => return Err(INVALID),
        };
        if report.samples != 0 && report.source != source {
            return Err("use one QoS source per file");
        }
        report.source = source;
        let (direction, result) = if calls {
            let direction = match row.next() {
                Some("inbound") => 0,
                Some("outbound") => 1,
                _ => return Err(INVALID),
            };
            let result = row
                .next()
                .filter(|s| matches!(*s, "pass" | "pending" | "fail"))
                .ok_or(INVALID)?;
            (Some(direction), result)
        } else {
            (None, "pass")
        };
        let metrics = [
            number(row.next().ok_or(INVALID)?, 60000.0, "-")?,
            number(row.next().ok_or(INVALID)?, 60000.0, "-")?,
            number(row.next().ok_or(INVALID)?, 100.0, "-")?,
        ];
        if row.next().is_some() {
            return Err(INVALID);
        }
        report.record(metrics, direction, result == "fail", result == "pending")?;
    }
    (report.samples > 0).then_some(report).ok_or(INVALID)
}

fn timestamp(s: &str) -> ResultOf<&str> {
    let s = s
        .strip_prefix('"')
        .and_then(|v| v.strip_suffix('"'))
        .ok_or(INVALID)?;
    utc(s)
}

// Only whole-second UTC timestamps. A zero fractional part is equivalent.
pub(super) fn utc(s: &str) -> ResultOf<&str> {
    let s = s
        .strip_suffix('Z')
        .or_else(|| s.strip_suffix("+00:00"))
        .ok_or(INVALID)?;
    let value = if let Some((value, fraction)) = s.split_once('.') {
        if !(1..=9).contains(&fraction.len()) || !fraction.bytes().all(|b| b == b'0') {
            return Err(INVALID);
        }
        value
    } else {
        s
    };
    if value.len() != 19
        || !value
            .bytes()
            .zip(b"0000-00-00T00:00:00")
            .all(|(a, &pattern)| {
                if pattern == b'0' {
                    a.is_ascii_digit()
                } else {
                    a == pattern
                }
            })
    {
        return Err(INVALID);
    }
    let year = value[..4].parse::<u32>().map_err(|_| INVALID)?;
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let last_day = match &value[5..7] {
        "02" if leap => "29",
        "02" => "28",
        "04" | "06" | "09" | "11" => "30",
        "01" | "03" | "05" | "07" | "08" | "10" | "12" => "31",
        _ => return Err(INVALID),
    };
    if year == 0
        || &value[8..10] == "00"
        || &value[8..10] > last_day
        || &value[11..13] > "23"
        || &value[14..16] > "59"
        || &value[17..] > "59"
    {
        return Err(INVALID);
    }
    Ok(value)
}

fn trim(s: &str) -> &str {
    s.trim_matches([' ', '\t', '\n', '\r'])
}

// The accepted JSON grammar is a flat array of allowlisted fields.
// Neither a field name nor a UTC timestamp may contain escapes or delimiters.
pub(super) fn meraki(input: &str, window: Option<(&str, &str)>) -> ResultOf<Report> {
    if input.len() > MERAKI_LIMIT {
        return Err("Meraki input exceeds 1 MiB");
    }
    let (mut previous_end, expected_end) = match window {
        Some((start, end)) => {
            let (start, end) = (utc(start)?, utc(end)?);
            if start >= end {
                return Err("invalid Meraki window");
            }
            (Some(start), Some(end))
        }
        None => (None, None),
    };
    let mut report = Report {
        source: "meraki",
        ..Report::default()
    };
    let array = trim(input)
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .ok_or(INVALID)?;
    let mut rest = trim(array);
    let mut series = None;
    const KEYS: [&str; 7] = [
        r#""startTime""#,
        r#""endTime""#,
        r#""latencyMs""#,
        r#""jitter""#,
        r#""lossPercent""#,
        r#""goodput""#,
        r#""ts""#,
    ];
    while !rest.is_empty() {
        let (object, tail) = rest
            .strip_prefix('{')
            .and_then(|s| s.split_once('}'))
            .ok_or(INVALID)?;
        let mut fields = [None; KEYS.len()];
        for pair in object.split(',') {
            let (key, val) = pair.split_once(':').ok_or(INVALID)?;
            let index = KEYS.iter().position(|k| *k == trim(key)).ok_or(INVALID)?;
            if fields[index].replace(trim(val)).is_some() {
                return Err("duplicate Meraki field");
            }
        }
        let [start, end, latency, jitter, loss, goodput, ts] = fields;
        if *series.get_or_insert(ts.is_some()) != ts.is_some() {
            return Err("use a single Meraki export format");
        }
        rest = trim(tail);
        let gap = if let Some(ts) = ts {
            // Organization timeSeries has points, no interval bounds or jitter.
            let point = timestamp(ts)?;
            if window.is_some()
                || [start, end, jitter, goodput].iter().any(Option::is_some)
                || previous_end.is_some_and(|v| point <= v)
            {
                return Err(INVALID);
            }
            previous_end = Some(point);
            false
        } else {
            let start = timestamp(start.ok_or(INVALID)?)?;
            let end = timestamp(end.ok_or(INVALID)?)?;
            if start >= end
                || previous_end.is_some_and(|v| start < v)
                || expected_end.is_some_and(|v| end > v)
            {
                return Err("invalid, overlapping or out-of-window Meraki intervals");
            }
            if let Some(g) = goodput {
                if g != "null" && (!unsigned(g) || g.parse::<u64>().is_err()) {
                    return Err(INVALID);
                }
            }
            let gap = previous_end.is_some_and(|v| start > v)
                || (rest.is_empty() && expected_end.is_some_and(|v| end < v));
            previous_end = Some(end);
            gap
        };
        let metrics = [
            number(latency.unwrap_or("null"), 60000.0, "null")?,
            number(jitter.unwrap_or("null"), 60000.0, "null")?,
            number(loss.unwrap_or("null"), 100.0, "null")?,
        ];
        report.record(metrics, None, false, gap)?;
        if !rest.is_empty() {
            rest = trim(rest.strip_prefix(',').ok_or(INVALID)?);
            if rest.is_empty() {
                return Err(INVALID);
            }
        }
    }
    Ok(report)
}

pub(super) fn inspect(command: &str, raw: &str) -> ResultOf<Report> {
    if command == "meraki" {
        return meraki(raw, None);
    }
    if raw.len() > MAX_BYTES {
        return Err("QoS input exceeds 64 KiB");
    }
    match command {
        "assess" => tsv(raw, false),
        "calls" => tsv(raw, true),
        _ => Err(USAGE),
    }
}

pub(super) fn evaluate(command: &str, raw: &str) -> ResultOf<(String, u8)> {
    Ok(inspect(command, raw)?.finish())
}

#[cfg(not(target_arch = "wasm32"))]
pub fn run(args: &[String]) -> ResultOf<(String, u8)> {
    match args {
        [cmd] if cmd == "meraki" => evaluate(cmd, &super::read_bounded(MERAKI_LIMIT)?),
        [cmd, flag, start, end] if cmd == "meraki" && flag == "--window" => {
            let raw = super::read_bounded(MERAKI_LIMIT)?;
            Ok(meraki(&raw, Some((start, end)))?.finish())
        }
        [cmd] if matches!(cmd.as_str(), "assess" | "calls") => {
            evaluate(cmd, &super::read_snapshot()?)
        }
        _ => Err(USAGE),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXPORT: &str = include_str!("../examples/qos/meraki.json");
    const SERIES: &str = include_str!("../examples/qos/series.json");
    const CALL_LOG: &str = include_str!("../examples/qos/calls.tsv");
    const READINGS: &str = include_str!("../examples/qos/measurements.tsv");

    #[test]
    fn native_uplink_report_never_claims_one_way_measurements() {
        let raw = EXPORT.replace("45.6", "320.5");
        let (json, code) = evaluate("meraki", &raw).unwrap();
        assert_eq!(code, 0);
        assert_eq!(
            json,
            concat!(
                r#"{"schema":"foxforge.qos.v1","source":"meraki","decision":"review_required","authorized":false,"#,
                r#""samples":2,"incomplete":0,"violations":0,"max_probe_latency_ms":320.5,"#,
                r#""max_one_way_ms":null,"max_jitter_ms":8,"max_loss_percent":0.5,"#,
                r#""inbound":"pending","outbound":"pending"}"#
            )
        );
        assert!(!json.contains("2026"));
    }

    #[test]
    fn window_checks_outer_gaps_without_counting_a_sample_twice() {
        let start = "2026-01-01T00:00:00Z";
        let end = "2026-01-01T00:02:00.000+00:00";
        let earlier = "2025-12-31T23:59:59Z";
        let later = "2026-01-01T00:02:01Z";
        let test = |a, b| meraki(EXPORT, Some((a, b))).unwrap().incomplete;
        assert_eq!(test(start, end), 0);
        assert_eq!(test(earlier, end), 1);
        assert_eq!(test(start, later), 1);
        assert_eq!(test(earlier, later), 2);
        let single = concat!(
            r#"[{"startTime":"2026-01-01T00:00:00Z","#,
            r#""endTime":"2026-01-01T00:01:00Z","lossPercent":1}]"#
        );
        let result = meraki(single, Some((earlier, later))).unwrap();
        assert_eq!(result.incomplete, 1);
        assert_eq!(result.decision(), Decision::Blocked);
        assert!(meraki(EXPORT, Some((start, start))).is_err());
        assert!(meraki(EXPORT, Some((end, start))).is_err());
        assert!(meraki(EXPORT, Some(("invalid", end))).is_err());
        let mid = "2026-01-01T00:01:00Z";
        assert!(meraki(EXPORT, Some((mid, end))).is_err());
        assert!(meraki(EXPORT, Some((start, mid))).is_err());
        assert!(meraki(SERIES, Some((start, end))).is_err());
    }

    #[test]
    fn organization_points_never_supply_jitter_or_one_way_delay() {
        let report = meraki(SERIES, None).unwrap();
        assert_eq!(report.decision(), Decision::Hold);
        assert_eq!(report.incomplete, 2);
        assert_eq!(report.maxima, [Some(32.1), None, Some(0.25)]);
        let failed = SERIES.replace("0.25", "1");
        assert_eq!(evaluate("meraki", &failed).unwrap().1, 1);
        for raw in [
            SERIES.replace("00:01:00", "00:00:00"),
            SERIES.replace("00:00:00", "00:02:00"),
            SERIES.replace("0.25", "0.25,\"jitter\":null"),
            SERIES.replace("0.25", "0.25,\"ip\":\"private\""),
            SERIES.replace("0.25", "0.25,\"ts\":\"2026-01-01T00:00:01Z\""),
            format!(r#"[{{"timeSeries":{SERIES}}}]"#),
            EXPORT.replace('[', r#"[{"ts":"2025-12-31T23:59:59Z"},"#),
        ] {
            assert!(meraki(&raw, None).is_err());
        }
    }

    #[test]
    fn absent_metrics_and_gaps_hold_but_known_failures_win() {
        let gap = EXPORT.replace("00:01:00Z\",\"endTime", "00:01:05Z\",\"endTime");
        for raw in [
            String::from("[]"),
            gap,
            EXPORT.replace("\"jitter\":8", "\"jitter\":null"),
            EXPORT.replace(",\"jitter\":8", ""),
        ] {
            assert_eq!(evaluate("meraki", &raw).unwrap().1, 2);
        }
        let loss = EXPORT.replace("45.6", "null").replace("0.5,", "100,");
        let (json, code) = evaluate("meraki", &loss).unwrap();
        assert_eq!(code, 1);
        assert!(json.contains(r#""incomplete":1,"violations":1"#));
    }

    #[test]
    fn only_flat_sanitized_meraki_exports_are_accepted() {
        for raw in [
            EXPORT.replace("45.6", "\"45.6\""),
            EXPORT.replace("45.6", "4.2,\"latencyMs\":5"),
            EXPORT.replace("45.6", "1,\"serial\":\"sensitive\""),
            EXPORT.replace("goodput", "unknown"),
            EXPORT.replace("1200", "0.5"),
            EXPORT.replace("2026-01-01", "2026-02-29"),
            EXPORT.replace("2026-01-01", "2026-λ-01"),
            EXPORT.replace("00:02:00", "00:01:00"),
            EXPORT.replace("00:01:00Z\",\"endTime", "00:00:30Z\",\"endTime"),
            EXPORT.replace(']', ",]"),
            EXPORT.replace(']', "]{}"),
            EXPORT.replace('{', "{{"),
            EXPORT.replace('}', "}\u{00a0}"),
        ] {
            let message = evaluate("meraki", &raw).unwrap_err();
            assert!(!message.contains("sensitive"));
        }
        assert_eq!(
            evaluate("meraki", &EXPORT.replace('Z', ".000+00:00"))
                .unwrap()
                .1,
            0
        );
    }

    #[test]
    fn measurements_apply_exact_thresholds_without_averaging() {
        assert_eq!(evaluate("assess", READINGS).unwrap().1, 2);
        let baseline = format!("{MEASUREMENTS}\r\none-way\t150\t29.999\t0.999\r\n");
        assert_eq!(evaluate("assess", &baseline).unwrap().1, 0);
        for values in ["150.001\t1\t0", "100\t30\t0", "0\t0\t1"] {
            let raw = format!("{baseline}one-way\t{values}");
            assert_eq!(evaluate("assess", &raw).unwrap().1, 1);
        }
        let probes = baseline.replace("one-way", "meraki").replace("150", "250");
        assert_eq!(evaluate("assess", &probes).unwrap().1, 0);
    }

    #[test]
    fn require_both_call_directions_and_keep_worst_outcome() {
        let (json, code) = evaluate("calls", CALL_LOG).unwrap();
        assert_eq!(code, 1);
        assert!(json.contains(r#""inbound":"pass","outbound":"fail""#));
        let inbound = "teams\tinbound\tpass\t100\t10\t0";
        let first = format!("{CALLS}\n{inbound}");
        assert_eq!(evaluate("calls", &first).unwrap().1, 2);
        let retry = format!("{first}\n{}", inbound.replace("pass", "pending"));
        let waiting = inspect("calls", &retry).unwrap();
        assert_eq!(waiting.call_decisions(), [Decision::Hold; 2]);
        assert_eq!(waiting.incomplete, 1);
        let both = format!("{first}\n{}", inbound.replace("inbound", "outbound"));
        assert_eq!(evaluate("calls", &both).unwrap().1, 0);
        for change in [both.replace("pass", "pending"), both.replace("100", "-")] {
            assert_eq!(evaluate("calls", &change).unwrap().1, 2);
        }
        let retest = format!("{}\n{inbound}", both.replacen("pass", "fail", 1));
        let (json, code) = evaluate("calls", &retest).unwrap();
        assert_eq!(code, 1);
        assert!(json.contains(r#""inbound":"fail","outbound":"pass""#));
    }

    #[test]
    fn reject_malformed_unbounded_or_mixed_evidence() {
        for v in [
            "NaN", "inf", "-1", "101", "1e1", "00", "0.", ".2", "1\tmore", "", "+1",
        ] {
            assert!(evaluate("assess", &format!("{MEASUREMENTS}\none-way\t2\t2\t{v}")).is_err());
        }
        for raw in [
            READINGS.replacen("one-way", "meraki", 1),
            READINGS.replace("110", "60001"),
            READINGS.replace("loss_percent", "loss_ratio"),
            MEASUREMENTS.to_owned(),
            " ".repeat(MAX_BYTES + 1),
            format!("{MEASUREMENTS}\n{}", "meraki\t0\t0\t0\n".repeat(4097)),
        ] {
            assert!(evaluate("assess", &raw).is_err());
        }
        assert!(evaluate("calls", &CALL_LOG.replacen("cisco", "teams", 1)).is_err());
        assert!(evaluate("calls", &CALL_LOG.replace("pass", "maybe")).is_err());
        assert!(evaluate("calls", &CALL_LOG.replace("inbound", "sideways")).is_err());
        assert!(evaluate("live", EXPORT).is_err());
    }
}
