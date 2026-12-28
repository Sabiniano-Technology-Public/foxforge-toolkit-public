"""Exercise two independent stores, competing writers and disposable object replicas."""
from concurrent.futures import ThreadPoolExecutor
import hashlib
import json
import os
from pathlib import Path
import sqlite3
import subprocess
import sys
import tempfile


binary = Path(sys.argv[1]).resolve()
settings = {key: os.environ[key] for key in
            ("PATH", "FOXFORGE_TANTIVY_DIR", "FOXFORGE_ARROW_DIR", "FOXFORGE_DUCKDB")
            if key in os.environ}


def run(*args, data="", invalid=False, extra=None):
    result = subprocess.run([binary, *args], input=data.encode(), timeout=60,
                            env={**settings, **(extra or {})}, capture_output=True)
    assert b"private-marker" not in result.stderr + result.stdout
    assert result.returncode == (64 if invalid else 0), (args[0], result.returncode, result.stderr)
    if invalid:
        assert result.stderr and not result.stdout
        return
    assert not result.stderr
    if args[0] == "journal":
        return result.stdout.decode()
    value = json.loads(result.stdout)
    assert value["schema"] == "foxforge.storage.v1" and value["authorized"] is False
    return value


def observation(site, epoch, delay, loss="0", source="meraki"):
    body = (r"source\tlatency_ms\tjitter_ms\tloss_percent\n"
            + rf"{source}\t{delay}\t1\t{loss}")
    return f"ffh1\t{site}\t{epoch}\tassess\t{body}\n"


# Fully local stand-in for the S3 API, including argument and conflict checks.
AWS = r'''#!/usr/bin/python3 -I
import json
from pathlib import Path
import sys

root = Path(__file__).parent
_, api, action, *args = sys.argv
assert api == "s3api"
assert args[:5] == ["--bucket","fictional-test","--no-cli-pager","--output","json"]
args = args[5:]
if action == "list-objects-v2":
    assert args == ["--prefix","foxforge-v1-","--max-keys","256","--no-paginate"]
    print(json.dumps(dict(IsTruncated=False,Contents=[dict(Key=f.name) for f in root.glob("*.ffh")])))
else:
    assert args[0] == "--key" and args[1].startswith("foxforge-v1-writer-")
    target = root/args[1]
    if action == "put-object":
        assert args[2:5] == ["--if-none-match","*","--body"]
        if target.exists():
            sys.exit("PreconditionFailed")
        target.write_bytes(Path(args[5]).read_bytes())
    else:
        assert action == "get-object" and args[2:4] == ["--range","bytes=0-1048576"]
        Path(args[4]).write_bytes(target.read_bytes())
'''


with tempfile.TemporaryDirectory() as work:
    root = Path(work)
    a, b = root / "a.sqlite", root / "b.sqlite"
    first = observation("alpha", 1, 100)
    second = observation("alpha", 2, 115)
    third = observation("alpha", 3, 100, "1")
    missing = observation("alpha", 4, "-")
    other = observation("beta", 5, 100, source="one-way")
    run("sync", a, data="private-marker", invalid=True)
    assert not a.exists()
    assert run("sync", a, data=third + first + first)["added"] == 2
    key = [a, "alpha", "1", "meraki"]
    assert run("trace", *key)["hits"][0]["elapsed_seconds"] == 2
    assert run("trace", *key)["cached"]
    assert run("similar", *key)["hits"][0]["distance"] == 1.0
    with ThreadPoolExecutor(4) as writers:
        results = list(writers.map(lambda s: run("sync", a, data=s)["added"],
                                   [second, missing, other, second]))
    assert sorted(results) == [0, 1, 1, 1]
    assert run("sync", a, data=second)["added"] == 0
    expected = first + second + third + missing + other
    assert run("journal", a) == expected
    run("sync", a, data=observation("new", 1, 9) + observation("alpha", 3, 1), invalid=True)
    assert run("journal", a) == expected
    near = run("similar", *key)
    assert not near["cached"] and [p["distance"] for p in near["hits"]] == [0.1, 1.0]
    assert run("similar", *key)["cached"]
    trace = run("trace", *key)
    assert not trace["cached"]
    assert [p["changed"] for p in trace["hits"]] == [False, True, True]
    assert [p["decision"] for p in trace["hits"]] == ["review_required", "blocked", "hold"]
    run("similar", a, "alpha", "4", "meraki", invalid=True)
    run("trace", a, "unknown", "1", "meraki", invalid=True)
    with sqlite3.connect(a) as db:
        assert db.execute("SELECT count(*) FROM vectors").fetchone() == (4,)
        assert db.execute("SELECT count(*) FROM follows").fetchone() == (3,)

    bag = root / "objects"
    bag.mkdir()
    assert run("peers", bag)["objects"] == []
    run("push", a, bag, "../escape", invalid=True)
    run("push", a, "s3://fictional-test", "writer", invalid=True)
    sha = hashlib.sha256(expected.rstrip("\n").encode()).hexdigest()
    assert run("push", a, bag, "writer")["sha256"] == sha
    assert run("push", a, bag, "writer")["sha256"] == sha
    assert run("peers", bag)["objects"] == [dict(peer="writer", sha256=sha)]
    assert run("pull", b, bag, "writer", sha)["added"] == 5
    assert run("pull", b, bag, "writer", sha)["added"] == 0
    assert run("journal", b) == expected
    stored = next(bag.glob("*.ffh"))
    stored.write_bytes(b"private-marker")
    run("pull", b, bag, "writer", sha, invalid=True)
    run("push", a, bag, "writer", invalid=True)
    malformed = hashlib.sha256(stored.read_bytes()).hexdigest()
    stored.rename(bag / f"foxforge-v1-writer-{malformed}.ffh")
    run("pull", b, bag, "writer", malformed, invalid=True)
    assert run("journal", b) == expected

    aws = root / "aws"
    aws.write_text(AWS)
    aws.chmod(0o700)
    remote = "s3://fictional-test"
    env = dict(FOXFORGE_AWS=str(aws), FOXFORGE_REPLICA_BUCKET="fictional-test")
    assert run("push", b, remote, "writer", extra=env)["sha256"] == sha
    assert run("push", b, remote, "writer", extra=env)["sha256"] == sha
    assert run("peers", remote, extra=env)["objects"] == [dict(peer="writer", sha256=sha)]
    assert run("pull", root/"replica", remote, "writer", sha, extra=env)["added"] == 5
    run("peers", "s3://other", invalid=True, extra=env)

    run("benchmark", a, "bad*", invalid=True)
    run("benchmark", a, "alpha", invalid=True, extra={"FOXFORGE_TANTIVY_DIR": "relative"})
    if "FOXFORGE_TANTIVY_DIR" in settings or os.environ.get("GITHUB_ACTIONS"):
        for token, hits in (("alpha", 4), ("blocked", 1), ("missing", 0)):
            report = run("benchmark", a, token)
            assert report["documents"] == 5 and report["matches"] == hits
            for engine in ("fts5", "tantivy"):
                assert min(report[engine].values()) > 0
            print("Compared FTS5 and Tantivy", report)
    target = root/"lake"
    run("lake", a, target, invalid=True, extra={"FOXFORGE_ARROW_DIR": "relative"})
    if "FOXFORGE_ARROW_DIR" in settings or os.environ.get("GITHUB_ACTIONS"):
        assert run("lake", a, target)["rows"] == 5
        run("lake", a, target, invalid=True)
        actions = [json.loads(line) for line in
                   (target/"_delta_log"/"00000000000000000000.json").read_text().splitlines()]
        assert actions[0]["protocol"] == {"minReaderVersion": 1, "minWriterVersion": 2}
        add = actions[-1]["add"]
        assert (target/add["path"]).stat().st_size == add["size"]
        sys.path.insert(0, settings["FOXFORGE_ARROW_DIR"])
        import pyarrow as pa
        import pyarrow.parquet as pq
        ipc = pa.ipc.open_file(str(target/"_readers"/"observations.arrow")).read_all()
        assert pq.ParquetFile(str(target/add["path"])).read().equals(ipc)
        assert ipc["latency_ms"].null_count == 1 and "raw" not in ipc.column_names
        assert [f["name"] for f in json.loads(actions[1]["metaData"]["schemaString"])["fields"]] == ipc.column_names
        assert (target/"_readers"/"observations.duckdb").stat().st_size > 0
        print("Verified Arrow, Delta commit, Parquet and DuckDB")
print("Concurrent sync, vector and graph indexes, cache and object replicas passed")
