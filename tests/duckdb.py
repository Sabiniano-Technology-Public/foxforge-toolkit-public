"""Exercise the SQL from the installed public CLI in a disposable DuckDB process."""
import csv
import io
import os
from pathlib import Path
import subprocess
import sys
import tempfile

cli, duckdb = (Path(arg).resolve() for arg in sys.argv[1:])


def history(args, raw):
    return subprocess.run(
        [cli, "history", *args], input=raw, capture_output=True, check=True, timeout=10
    ).stdout


probe = Path("examples/qos/meraki.json").read_bytes()
calls = Path("examples/qos/calls.tsv").read_bytes()
journal = (
    history(["record", "west", "1", "meraki"], probe)
    + history(["record", "west", "2", "meraki"], b"[]")
    + history(["record", "west", "3", "calls"], calls)
)
script = history(["sql"], journal)
query = b"""
SELECT site, source, windows, blocked, held, observed_windows, p95_peak_jitter_ms,
       p95_peak_delay_ms, p95_peak_loss_percent FROM voice_trend ORDER BY site, source;
"""
with tempfile.TemporaryDirectory() as home:
    result = subprocess.run(
        [duckdb, "-batch", "-bail", "-csv", "-noheader", ":memory:"],
        input=b"SET enable_external_access=false;\n" + script + query,
        cwd=home, env={**os.environ, "HOME": home}, capture_output=True, timeout=20,
    )
    assert result.returncode == 0, result.stderr.decode()
rows = list(csv.reader(io.StringIO(result.stdout.decode())))
expected = list(csv.DictReader(io.StringIO(history(["trend"], journal).decode()), delimiter="\t"))
assert len(rows) == len(expected) == 2
for actual, row in zip(rows, expected):
    assert actual[:2] == [row["site"], row["source"]]
    fields = ("windows", "blocked", "held", "observed_windows", "p95_peak_jitter_ms",
              "p95_peak_delay_ms", "p95_peak_loss_percent")
    assert [float(x) for x in actual[2:]] == [float(row[key]) for key in fields]
print("DuckDB and Rust agree on call outcomes, missing intervals and all peak percentiles")
