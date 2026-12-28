"""Compare Rust journal analytics with a temporary SQL snapshot, using fictional data."""
import csv
import io
import json
from pathlib import Path
import sqlite3
import subprocess
import sys


def run(args, data, code=0):
    p = subprocess.run([sys.argv[1], "history", *args.split()], input=data,
                       text=True, capture_output=True, timeout=10)
    assert p.returncode == code, (args, p.returncode, p.stderr)
    if code:
        assert not p.stdout and "do-not-echo" not in p.stderr
    else:
        assert not p.stderr
    return p.stdout


def table(text):
    return list(csv.DictReader(io.StringIO(text), delimiter="\t"))


def check_sql(db, trends):
    assert db.execute(
        "SELECT source,inbound,outbound FROM review_queue WHERE decision='blocked'"
    ).fetchall() == [("cisco", "pass", "fail")]
    for row in trends:
        for key, value in row.items():
            observed = db.execute(
                f"SELECT {key} FROM voice_trend WHERE site=? AND source=?",
                (row["site"], row["source"]),
            ).fetchone()[0]
            if key in ("site", "source"):
                assert value == observed
            elif value == "-":
                assert observed is None
            else:
                assert float(value) == observed, (key, value, observed)


header = "source\tlatency_ms\tjitter_ms\tloss_percent\n"
probes = [
    run(f"record west-1 {t} assess", f"{header}meraki\t{t+80}\t{t}\t0.{t:02}\n")
    for t in range(1, 21)
]
missing = run("record west-1 21 meraki", "[]")
call = Path("examples/qos/calls.tsv").read_text(encoding="utf-8")
failed = run("record west-2 21 calls", call)
one_way = run("record west-1 1 assess", header + "one-way\t98\t7\t0\n")
inbound = run("record west-2 22 calls", "\n".join(call.splitlines()[:2]))
archive = "".join(reversed(probes)) + missing + failed + one_way + inbound + probes[0]
journal = run("merge", archive)
assert run("merge", journal) == journal
assert run("search site=west-1 source=meraki since=20 before=21", archive) == probes[-1]
assert run("search west decision=blocked", journal) == failed
assert run("search decision=hold", journal) == missing + inbound
assert run("search site=west-1 since=21", journal) == missing
bundle = run("reports --workspace", run("search site=west-1 source=meraki", journal))
reports = json.loads(bundle)
assert len(reports) == 21 and len(bundle.encode()) <= 131072
assert all(r["authorized"] is False and "site" not in r and "epoch" not in r for r in reports)
assert [r["max_jitter_ms"] for r in reports] == list(range(1, 21)) + [None]
neighbors = table(run("similar west-1 1 meraki", journal))
assert [int(r["epoch"]) for r in neighbors] == list(range(2, 12))
assert all(r["source"] == "meraki" for r in neighbors)

# Reject invalid combinations and corrupt transfers before returning any output.
for args in ("search before=01", "search site=west", "search unknown=v", "reports --workspace",
             "similar west-2 22 cisco", "similar west-1 21 meraki"):
    run(args, journal, 64)
run("merge", journal + missing[:-3] + "do-not-echo", 64)
run("sql", journal + probes[0].replace("west-1", "do-not-echo'"), 64)
run("sql", journal + run("record west-1 1 meraki", "[]"), 64)
run("sql", "ffh1\tx\t1\tmeraki\t" + " " * 65535 + "[]", 64)
many = "".join(f"ffh1\tx\t{n}\tmeraki\t[]\n" for n in range(1, 4097))
run("reports --workspace", many, 64)
run("merge", many + "ffh1\tx\t4097\tmeraki\t[]\n", 64)
assert run("merge", many) == many

trends = table(run("trend", journal))
assert len(trends) == 3
assert trends[0]["p95_peak_jitter_ms"] == "19" and trends[0]["observed_windows"] == "20"
assert trends[0]["p95_peak_delay_ms"] == "99" and trends[0]["p95_peak_loss_percent"] == "0.19"
assert table(run("trend", missing))[0]["p95_peak_jitter_ms"] == "-"
sql = run("sql", journal)
assert "loss_percent\\t" not in sql and "ffh1" not in sql
with sqlite3.connect(":memory:") as db:
    db.executescript(sql[:sql.rindex("COMMIT;")])
    db.rollback()
    assert db.execute("SELECT name FROM sqlite_master").fetchall() == []
    db.executescript(sql)
    check_sql(db, trends)
    if db.execute("SELECT sqlite_compileoption_used('ENABLE_FTS5')").fetchone()[0]:
        with sqlite3.connect(":memory:") as indexed:
            indexed.executescript(run("sql --fts5", journal))
            assert indexed.execute(
                "SELECT site FROM search_index WHERE search_index MATCH 'cisco AND fail'"
            ).fetchall() == [("west-2",)]
        print("SQLite FTS5 search passed")
    else:
        print("SQLite FTS5 unavailable, full-text check skipped")
print("Journal replay, recovery, filters, trends, similarity, browser export and SQLite passed")

if sys.argv[2:] == ["--duckdb"]:
    import duckdb
    with duckdb.connect(":memory:") as db:
        db.execute(sql)
        check_sql(db, trends)
    print("DuckDB snapshot passed")

# A reviewed replacement clears that source only. All windows remain in the metrics.
bad = run("record east 1 meraki", "[]")
good = run("record east 2 meraki", Path("examples/qos/meraki.json").read_text())
call = run("record east 1 calls", Path("examples/qos/calls.tsv").read_text())
west = run("record west 1 meraki", "[]")
assert table(run("queue", bad + good)) == []
assert table(run("queue", good + west + call + bad)) == [
    dict(site="east", epoch="1", source="cisco", decision="blocked"),
    dict(site="west", epoch="1", source="meraki", decision="hold"),
]
assert run("metrics", good + west + call + bad + west).splitlines() == [
    "# TYPE foxforge_qos_windows gauge",
    'foxforge_qos_windows{source="cisco",decision="blocked"} 1',
    'foxforge_qos_windows{source="meraki",decision="hold"} 2',
    'foxforge_qos_windows{source="meraki",decision="review_required"} 1',
]
