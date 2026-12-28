# Save a SQLite snapshot without installing SQLite

`foxforge history sqlite NEW_PATH` creates a standalone SQLite 3 database from a [validated QoS journal](history.md). The Rust executable writes the database directly. It needs no database server, Python runtime, shell command or SQLite installation. Use any compatible SQLite reader for later queries. The executable itself cannot run queries or edit databases.

## Create and inspect an example

These commands use the fictional Meraki and Cisco captures. The POSIX shell creates a fresh private directory. Use a directory you control and a new file name for each export.

```sh
set -eu
umask 077
work=$(mktemp -d)
foxforge history record desk-a 1767225720 meraki < examples/qos/meraki.json > "$work/history.tsv"
foxforge history record desk-a 1767225900 calls < examples/qos/calls.tsv >> "$work/history.tsv"
foxforge history sqlite "$work/review.db" < "$work/history.tsv"
```

The receipt includes the number of rows, file size in bytes and `authorized: false`. Exit 0 confirms the snapshot was written. It grants no approval for the captured observations. The example includes a blocked outbound call.

With an optional SQLite reader supporting window functions, verify integrity and list evidence needing attention.

```sh
sqlite3 -readonly "$work/review.db" 'PRAGMA integrity_check'
sqlite3 -readonly "$work/review.db" 'SELECT site,epoch,source,decision,outbound FROM review_queue'
sqlite3 -readonly "$work/review.db" 'SELECT site,source,p95_peak_jitter_ms FROM voice_trend'
```

Expect `ok` from the first check and a Cisco row with `blocked` and `fail` from the second. Compare the row count and date range with the original journal before relying on the report.

## What is stored

- `observations` contains one row per unique site, epoch and source. Rows include the decision, sample and issue counts, peak delay, peak jitter, peak loss and both call directions. Missing metrics are SQL NULL. Meraki delay is probe latency. Other sources report one-way delay.
- `review_queue` selects blocked and held rows. `voice_trend` groups by site and source, computing percentiles and coverage using the same definitions as [the history commands](history.md).
- The file omits raw captures and interval timestamps. Site aliases, observation epochs and results are still **unencrypted**. Store them with the same care as the journal. Remove expired copies from the device and backups according to the applicable retention rules.
- The snapshot has no secondary indexes or triggers. FoxForge checks key uniqueness before writing. Use `history sql --fts5` for an optional full-text index. Keep the journal for replay because a snapshot cannot reconstruct the original samples.

## Limits and recovery

Each export accepts at most 1 MiB of journal input and 4,096 distinct observations. Duplicate rows collapse. A conflicting key or invalid record fails before file creation. Existing files, symbolic links and SQLite sidecars at the requested name prevent creation. On Unix the new file has owner-only permissions. On other systems use a private directory with suitable access controls.

Exit 64 indicates an error. If a write fails or is interrupted, a partial file may remain. Discard only the newly created partial copy, retain the journal and run the export again at a fresh path. Avoid concurrent access until the command finishes.

The [writer](../src/sqlite.rs) implements a bounded subset of the [SQLite database file format](https://www.sqlite.org/fileformat2.html) with 4 KiB pages. For an independent check using Python's SQLite reader, run `python3 -IB tests/sqlite.py ./target/debug/foxforge` from the project root after building the CLI.
