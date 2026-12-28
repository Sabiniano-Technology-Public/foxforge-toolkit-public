"""Read the native Rust snapshots with an independent SQLite engine."""
import json
import os
from pathlib import Path
import sqlite3
import subprocess
import sys
import tempfile


def cli(args, data, code=0):
    result = subprocess.run([sys.argv[1], "history", *args], input=data, capture_output=True,
                            text=True, timeout=15)
    assert result.returncode == code, (args[0], result.returncode, result.stderr)
    if code:
        assert not result.stdout and "private-name" not in result.stderr
    else:
        assert not result.stderr
    return result.stdout


def check(path, journal, count):
    receipt = json.loads(cli(["sqlite", path], journal))
    size = path.stat().st_size
    assert receipt == dict(schema="foxforge.sqlite.v1", rows=count, bytes=size, authorized=False)
    assert size % 4096 == 0 and 8192 <= size <= 1048576
    if os.name == "posix":
        assert path.stat().st_mode & 0o077 == 0
    with sqlite3.connect(path.as_uri() + "?mode=ro", uri=True) as db:
        assert db.execute("PRAGMA integrity_check").fetchall() == [("ok",)]
        assert db.execute("PRAGMA page_count").fetchone() == (size // 4096,)
        assert db.execute("PRAGMA user_version").fetchone() == (1,)
        assert db.execute("SELECT count(*) FROM observations").fetchone() == (count,)
        if count <= 4:
            with sqlite3.connect(":memory:") as expected:
                expected.executescript(cli(["sql"], journal))
                for table in ("observations", "voice_trend", "review_queue"):
                    query = f"SELECT * FROM {table} ORDER BY 1,2,3"
                    assert db.execute(query).fetchall() == expected.execute(query).fetchall()
        else:
            assert db.execute("SELECT count(*) FROM review_queue").fetchone() == (0,)
            for n in range(1, count + 1):
                found = db.execute(
                    "SELECT epoch, peak_delay_ms, peak_loss_percent FROM observations WHERE rowid=?",
                    (n,),
                ).fetchone()
                assert found == (253402300799 - 4096 + n, 59999.125, 0.001)
    db.close()
    return path.read_bytes()


def observation(t):
    return (f"ffh1\t{'a' * 32}\t{253402300799 - 4096 + t}\tassess\t"
            "source\\tlatency_ms\\tjitter_ms\\tloss_percent\\nmeraki\\t59999.125\\t1\\t0.001\n")


with tempfile.TemporaryDirectory() as work:
    root = Path(work).resolve()
    probe = cli(["record", "west", "42", "meraki"], Path("examples/qos/meraki.json").read_text())
    calls = cli(["record", "west", "46", "calls"], Path("examples/qos/calls.tsv").read_text())
    gap = cli(["record", "east", "47", "meraki"], "[]")
    one = check(root / "one.db", probe, 1)
    assert len(one) == 8192
    path = root / "private-name.db"
    original = check(path, probe + calls + gap, 3)
    assert not any(field in original for field in (b"ffh1", b"startTime", b"goodput", b"2026-01-01"))
    assert check(root / "again.db", gap + calls + probe + calls, 3) == original
    cli(["sqlite", path], gap, 64)
    assert path.read_bytes() == original
    refused = root / "private-name-refused.db"
    for invalid in ("", probe + "private-name", probe + probe.replace("0.12", "1.12")):
        cli(["sqlite", refused], invalid, 64)
        assert not refused.exists()
    for suffix in ("-wal", "-shm", "-journal"):
        sidecar = Path(str(refused) + suffix)
        sidecar.write_bytes(b"preserve")
        cli(["sqlite", refused], probe, 64)
        assert sidecar.read_bytes() == b"preserve" and not refused.exists()
        sidecar.unlink()
    if os.name == "posix":
        refused.symlink_to(root / "missing")
        cli(["sqlite", refused], probe, 64)
        assert refused.is_symlink() and not refused.exists()
    # Cross the first leaf split, row-ID varint transition and maximum journal size.
    samples = [observation(n) for n in range(1, 4097)]
    for count in (28, 29, 30, 127, 128, 129, 4096):
        image = check(root / f"{count}.db", "".join(samples[:count]), count)
    assert len(image) > 8192
print("Native SQLite snapshots passed integrity, parity, B-tree lookup and no-overwrite checks")
