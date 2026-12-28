# Review link quality and test calls offline

Run each command on a separate saved observation. The examples are fictional. The second command exits 2 and the third exits 1, both with JSON on stdout.

```sh
foxforge qos meraki < examples/qos/meraki.json
foxforge qos assess < examples/qos/measurements.tsv
foxforge qos calls < examples/qos/calls.tsv
```

Use one link, measurement source and review window per file. Keep site aliases, dates, authorizations and original records separately in the approved evidence store. Remove identifiers, addresses, caller details, payloads, API keys and request metadata before import. Do not commit real exports. These commands read stdin and write a summary without contacting a device or retaining samples.

## Meraki uplink history

Use the response array from Cisco's [Get Device Loss and Latency History](https://developer.cisco.com/meraki/api-v1/get-device-loss-and-latency-history/) for a single uplink and destination. The [sample JSON](../examples/qos/meraki.json) demonstrates the exact supported subset. No API request, credentials or serial number are needed in FoxForge.

- Each object requires `startTime` and `endTime` in chronological order. Use UTC whole seconds such as `2026-01-01T00:01:00Z`. A zero fractional part and `+00:00` are accepted. Times may be shifted by a constant to redact dates. Keep interval durations and gaps intact.
- `latencyMs` and `jitter` are milliseconds. `lossPercent` is a percentage. Absent or null readings hold the review. Optional `goodput` accepts an unsigned 64-bit integer or null and is discarded.
- The importer rejects overlaps, duplicate or unknown keys, quoted numbers, escapes and nested data. An empty array or gap puts the review on hold unless a known failure blocks it.

The [example](../examples/qos/meraki.json) reports the worst observed probe delay of 45.6 ms, jitter of 8 ms and loss of 0.5%. These maxima can come from different intervals. Probe latency is reported separately from one-way delay. An uplink probe cannot prove a call reached the right desk or that the audio was clear.

### Verify the expected interval

Supply both boundaries in UTC to catch missing intervals at the beginning and end of a device export. If you shifted the dates for privacy, shift these boundaries equally. Times on the command line may appear in process listings and shell history.

```sh
foxforge qos meraki --window 2026-01-01T00:00:00Z 2026-01-01T00:03:00Z < examples/qos/meraki.json
```

The sample covers the first two minutes. The missing third minute puts the last sample on hold. A sample outside the window or an end at or before the start is invalid. Without `--window`, FoxForge checks only the gaps between supplied intervals. A continuous series alone cannot establish the requested sampling resolution or freshness.

### Review an organization uplink series

From [Get Organization Devices Uplinks Loss and Latency](https://developer.cisco.com/meraki/api-v1/get-organization-devices-uplinks-loss-and-latency/), extract **only the `timeSeries` array for one uplink and destination**. The outer response contains network identifiers, serials and addresses. FoxForge rejects it. Use the [fictional series](../examples/qos/series.json) as a guide.

```sh
foxforge qos meraki < examples/qos/series.json
```

Each point requires a unique `ts` in strictly increasing UTC order. The only other allowed keys are `lossPercent` and `latencyMs`. This format lacks jitter and interval boundaries, so a high loss reading blocks review and all other results hold. Use device history for `--window`. Never mix points and intervals.

## Normalized TSV

Use UTF-8 with literal tabs, one exact header and at least one row. Both LF and CRLF are accepted. Keep all columns. Write `-` for an unavailable metric.

| Command | Required columns in order | Values |
| --- | --- | --- |
| [assess](../examples/qos/measurements.tsv) | source, latency_ms, jitter_ms, loss_percent | Use `meraki` for probe delay or `one-way` for a measured one-way path. |
| [calls](../examples/qos/calls.tsv) | platform, direction, result, one_way_ms, jitter_ms, loss_percent | Use `cisco` or `teams`, `inbound` or `outbound`, and `pass`, `pending` or `fail`. |

For call evidence, normalize an authorized, saved test log. Confirm that the right endpoint answered and that both people heard the call. Enter only measured one-way delay. If a report contains only round-trip time, enter `-` for one-way delay. Keep Cisco and Teams in separate files. Repeated rows count separately and the worst result in each direction wins. The command evaluates supplied results without placing calls or reading raw vendor call records.

## Input limits

All modes accept up to 4,096 samples. Direct Meraki JSON imports accept up to 1 MiB, enough for a typical day of 1,440 minute intervals. TSV input and individual [history records](history.md) are limited to 64 KiB per observation. History replay checks internal gaps only. Preserve a separate windowed report for the handoff if coverage matters.

Durations range from 0 to 60,000 ms and loss from 0 to 100 percent. For 1% loss enter `1`. Use unsigned decimal numbers with up to nine fractional digits and no exponent or redundant leading zeros.

## Decisions and handoff

- **1 blocked** if any test fails, measured one-way delay exceeds 150 ms, jitter reaches 30 ms or loss reaches 1%. The last two thresholds also flag uplink observations for investigation. The one-way limit never applies to uplink probes.
- **2 hold** if evidence is incomplete, a call is pending, or either direction is absent in call mode.
- **0 review_required** if all supplied checks meet these screening targets. This cannot authorize a rollout.
- **64 invalid input** for an invalid invocation, malformed evidence or an exceeded limit. Discard output.

The `foxforge.qos.v1` report counts samples with missing readings, a preceding gap or a pending result in `incomplete`. A missing tail of the expected window counts against the last sample. It counts samples with a failure or threshold breach in `violations`. A sample may contribute once to both. An absent direction is pending without adding a sample. Maxima use available values only and are null when unavailable. Non-call reports leave inbound and outbound pending.

Review the report alongside the [wave roster](../tracks/infra.md). Investigate a failed link test before marking Network as passed. Verify inbound and outbound with endpoint tests. Keep the original reports to establish source, scope and freshness, which FoxForge cannot independently establish.
