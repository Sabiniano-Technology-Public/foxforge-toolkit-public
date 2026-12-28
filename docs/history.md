# Compare saved QoS observations

The Rust CLI can replay a portable journal, select a date range, compare peaks and prepare a [browser workspace](workspace.md). It needs no database or live connection. Successful history commands exit 0 even when they contain blocked calls. Read the [QoS decisions](qos.md) before acting. Invalid input, conflicting data and searches with no matches exit 64.

## Record and replay

Run these commands from the repository root in a POSIX shell. They use fictional observations and put the results in a temporary directory.

```sh
set -eu
umask 077
work=$(mktemp -d)
foxforge history record desk-a 1767225720 meraki < examples/qos/meraki.json > "$work/a.tsv"
foxforge history record desk-a 1767225900 calls < examples/qos/calls.tsv > "$work/b.tsv"
cat "$work/b.tsv" "$work/a.tsv" | foxforge history merge > "$work/history.tsv"
foxforge history reports < "$work/history.tsv"
foxforge history trend < "$work/history.tsv"
foxforge history search site=desk-a decision=blocked < "$work/history.tsv"
foxforge history reports --workspace < "$work/history.tsv" > "$work/review.json"
```

The example shows one Meraki probe window and one blocked Cisco call test. The browser bundle contains just the two summaries in chronological order. It omits the alias, epoch and original measurements. The default `reports` output keeps the alias and epoch alongside each summary, one JSON object per line.

**Keep the journal private.** Each `ffh1` TSV row contains the site alias, Unix time, import command and **original sanitized input**, including interval times. Tabs and newlines are escaped and CRLF becomes LF. Store it outside source control and delete it and all copies when retention expires. Start with a fictional alias of 1–32 lowercase ASCII letters, digits or hyphens, beginning with a letter. Use whole Unix seconds from 1 to 253402300799 without leading zeros. This is a user-supplied observation time, independent of the probe timestamps.

Use `meraki`, `calls` or `assess` with the matching [input format](qos.md). One journal entry accepts at most 64 KiB. Use `qos meraki` directly for larger exports or an expected start and end. Journal replay only evaluates the supplied intervals. Save any separate window check with the original evidence.

**Merge and recover.** Validate a new journal into a separate file before replacing the prior copy. Keep a backup until the record counts and time range have been checked. Never redirect output onto the input path. Every read revalidates the observations, sorts by time, alias and source, drops identical duplicate rows and rejects different rows with the same key. Resolve a conflict against the original captures. If a write was interrupted, replay a known complete backup and merge any complete new observations. A well-formed partial export or a missing row cannot be detected from the journal alone. Keep each input at or below 1 MiB and 4,096 unique records. Partition by site or period as needed.

## Search, compare and share

- `history search desk meraki` returns journal rows matching both case-sensitive substrings in the site, source or decision. Use up to eight terms, each at most 40 bytes. The exact filters are `site=`, `source=` and `decision=`. Use `since=` for an inclusive lower bound and `before=` for an exclusive upper bound in Unix seconds. For example, `history search since=1767225800 before=1767226000` selects the call test above. Search results include the sanitized input.
- `history reports --workspace` requires one site and up to 200 records. Filter first when sharing a subset. Import the resulting JSON into an empty browser session.
- `history trend` groups by site and source. Each row counts blocked and held windows and reports the nearest-rank 95th percentile of each window's maximum delay, jitter and loss. Each observed peak has equal weight, even for different window lengths. Missing peaks are excluded. A dash means no measured values. The count columns are `observed_windows` for jitter, `delay_windows` for delay and `loss_windows` for loss. Meraki delay is probe latency. Other sources use one-way delay.
- `history similar desk-a 1767225720 meraki` finds up to ten other complete observations from the same source across sites. Use `meraki`, `one-way`, `cisco` or `teams` as the source. The example journal only has one probe, so it returns just the header. The distance is Euclidean on the peaks scaled by 150 ms for delay, 30 ms for jitter and one percentage point for loss. These scales make the figures comparable. They do not impose a latency limit on probes. A similar measurement can have a different call outcome.

## Optional SQL analysis

`history sql` writes a transaction for a new empty database. The CLI itself never opens a database. The SQL includes aggregate readings, aliases, epochs and call directions. It leaves out the original payloads. Run the generated file in a separate, trusted local environment. Stop on errors and discard a failed import.

```sh
foxforge history sql < "$work/history.tsv" > "$work/snapshot.sql"
sqlite3 -bail "$work/review.db" < "$work/snapshot.sql"
sqlite3 "$work/review.db" 'SELECT site, source, outbound FROM review_queue'
```

The `observations` table contains one row per observation. The `review_queue` view shows blocked and held observations. The `voice_trend` view computes the same statistics as the Rust CLI, plus worst peaks and total incomplete samples. It uses SQL window functions.

For a SQLite build with FTS5, create a separate indexed snapshot. Rebuild it after changing the journal. The index does not follow database edits.

```sh
foxforge history sql --fts5 < "$work/history.tsv" > "$work/indexed.sql"
sqlite3 -bail "$work/indexed.db" < "$work/indexed.sql"
sqlite3 "$work/indexed.db" "SELECT site FROM search_index WHERE search_index MATCH 'cisco AND fail'"
```

To test the default SQL with DuckDB, run the optional second backend check in an environment with the DuckDB Python package already installed. It compares SQL trends and the review queue against the same fictional Rust outputs. The standard test only needs Python with SQLite. Neither engine is bundled.

```sh
python3 -IB tests/history.py ./target/debug/foxforge
python3 -IB tests/history.py ./target/debug/foxforge --duckdb
```

## Triage and measurement

```sh
foxforge history queue < "$work/history.tsv"
foxforge history metrics < "$work/history.tsv"
foxforge history sqlite "$work/review.local.db" < "$work/history.tsv"
```

The **queue** is a current work list rebuilt from the journal. It selects the latest observation per site and source. Blocked items come before holds, oldest first within each group. A later reviewable observation removes that pair from this view only. Check prior failures and confirm the measurement scope before closing any work. The SQL view `review_queue` includes historical failures as well.

**Metrics** emits Prometheus text gauges for the number of distinct observed windows per source and decision, including historical observations. The output omits aliases, timestamps and raw measurements. Only populated groups appear. Nothing is transmitted.

**SQLite** creates a [new database file](sqlite.md) directly with Rust. The separate `sql` command writes a script for an existing engine.

For a standalone DuckDB CLI on Linux, the following integration check uses a temporary home directory, an in-memory database and fictional records. It verifies the resulting counts and percentiles independently.

```sh
python3 -IB tests/duckdb.py ./target/debug/foxforge /path/to/duckdb
```
