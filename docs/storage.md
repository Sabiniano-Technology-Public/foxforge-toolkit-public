# Store and replicate reviewed QoS history

Build the opt-in Rust companion with `cargo build --offline --locked --features adapter-storage --bin foxforge-storage`. The default CLI stays independent of storage engines. The companion invokes a trusted local `python3 -ISB` with an embedded bridge. Use a current Python with SQLite, R*Tree and FTS5 support. No package installation occurs at runtime.

Use trusted private local directories and synthetic aliases. Both the database and each replica contain **the full sanitized journal**, including original interval measurements. Keep these out of version control, use encrypted storage and restrict access and retention. Only open databases created here under your control. Never supply another party's engine directory, executable or database.

## Local workflow

```sh
set -eu
umask 077
work=$(mktemp -d)
mkdir "$work/objects"
db="$work/review.db"
foxforge history record alpha 1 meraki < examples/qos/meraki.json > "$work/first"
foxforge history record alpha 2 meraki < examples/qos/meraki.json > "$work/second"
cat "$work/first" "$work/second" | foxforge-storage sync "$db"
foxforge-storage similar "$db" alpha 1 meraki
foxforge-storage trace "$db" alpha 1 meraki
foxforge-storage journal "$db" | foxforge history queue
foxforge-storage push "$db" "$work/objects" writer
foxforge-storage peers "$work/objects"
```

- `sync DB` accepts a [journal](history.md) on stdin. Rust merges, checks and derives QoS reports. SQLite serializes concurrent writers with an immediate transaction and a ten-second busy timeout. Existing identical observations are idempotent. Any different row for the same site, second and source rejects the entire incoming batch. Resolve conflicts with the original evidence. Keep each store within 4,096 distinct records and 1 MiB including the journal line endings.
- `similar DB SITE EPOCH SOURCE` searches a persistent three-dimensional R*Tree. It expands the search area and refines exact distances using the original readings. The ten closest complete windows use the same source and scales as the core. An incomplete target fails. A complete target with no neighbors returns an empty list.
- `trace DB SITE EPOCH SOURCE` follows up to 32 subsequent observations for that site and source. Each edge records elapsed seconds and whether the decision changed. Inserting a late window rebuilds the timeline. Both queries share a persistent 128-result FIFO cache invalidated transactionally whenever observations change.
- `journal DB` exports the revalidated canonical text. Other successes return JSON with `authorized=false`. Exit 0 indicates a successful operation even for blocked evidence. Invalid input, conflicts, missing engines and storage errors exit 64 without printing raw diagnostics.

## Optional engines

Point `FOXFORGE_TANTIVY_DIR` at an absolute directory containing a trusted extracted Tantivy Python wheel compatible with the interpreter. Run `foxforge-storage benchmark "$db" meraki` to compare in-memory Tantivy and SQLite FTS5 indexes on the same aliases, sources, decisions and call directions. Use a single lowercase alphanumeric token starting with a letter. The benchmark checks both identity sets against exact token matching. It reports build times and median times for eleven searches after warmup, including result materialization. Results depend on the machine and local sample.

For `foxforge-storage lake "$db" "$work/table"`, set `FOXFORGE_ARROW_DIR` to an equivalent PyArrow directory and `FOXFORGE_DUCKDB` to the absolute DuckDB CLI path. A new, unpartitioned Delta Lake snapshot contains one Parquet part with nullable summaries. The `_readers` directory has an Arrow IPC file and a standalone DuckDB database. The adapter verifies the Arrow and Parquet round trips and checks DuckDB counts before publishing the version-zero log. Latency is probe delay for Meraki and one-way delay for the other sources. Raw inputs are excluded. Use a new destination for each export and discard failed directories. This writer supports initial snapshots only, with no catalog or concurrent Delta updates.

## Replication

`push DB STORE PEER` publishes an immutable journal snapshot. `peers STORE` discovers writer aliases and object hashes from a dedicated prefix, limited to 256 snapshots. Choose a trusted digest and use `pull OTHER_DB STORE PEER SHA256` to verify the fetched bytes, replay the journal through Rust and merge it atomically. Repeat in both directions for offline writers. Hashes detect corruption. The listing and peer labels cannot authenticate a sender or guarantee freshness. Verify provenance separately.

STORE can be a private local object directory. A remote store requires an explicit `s3://BUCKET`, a matching `FOXFORGE_REPLICA_BUCKET` and a trusted absolute `FOXFORGE_AWS` path to AWS CLI v2 supporting conditional writes. The operator manages the AWS profile externally. Restrict the role to listing the `foxforge-v1-` prefix and reading and conditionally creating its objects in a private bucket. A push transfers the entire sanitized journal and reads it back to verify. No deletes or bucket configuration changes are issued. Retry after a failed response with the original content.

Run `python3 -IB tests/storage-adapter.py ./target/debug/foxforge-storage` in a disposable environment. Tests exercise the local object directory and a fixture-only AWS CLI double. CI requires the optional engines. Outside CI their comparisons run when their respective directories are set. No live bucket, remote identity, independent Delta reader or production workload is tested.
