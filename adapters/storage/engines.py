"""Private engine bridge embedded in foxforge-storage. Only Rust supplies rows."""
import hashlib
import json
import math
import os
from pathlib import Path
import re
import sqlite3
import subprocess
import sys
import tempfile
import time
import uuid


LIMIT = 1024 * 1024
VERSION = 0x46465331
SCHEMA = (
    """CREATE TABLE observations(
        id INTEGER PRIMARY KEY, site TEXT, epoch INTEGER, source TEXT,
        decision TEXT, samples INTEGER, incomplete INTEGER, violations INTEGER,
        latency REAL, jitter REAL, loss REAL, inbound TEXT, outbound TEXT,
        raw TEXT, UNIQUE(site,epoch,source))""",
    "CREATE INDEX timeline ON observations(site,source,epoch)",
    "CREATE VIRTUAL TABLE vectors USING rtree(id,x0,x1,y0,y1,z0,z1)",
    """CREATE TABLE follows(parent INTEGER PRIMARY KEY, child INTEGER UNIQUE,
                            elapsed INTEGER, changed INTEGER)""",
    """CREATE TABLE cache(id INTEGER, kind TEXT, hits TEXT, PRIMARY KEY(id,kind))""",
)


def require(test):
    if not test:
        raise ValueError()


def configured(name):
    path = Path(os.environ[name])
    require(path.is_absolute())
    return path


def emit(**values):
    print(json.dumps(dict(schema="foxforge.storage.v1", authorized=False, **values),
                     separators=(",", ":"), allow_nan=False), end="")


def database(name, create):
    path = Path(name).absolute()
    require(not path.is_symlink() and (path.is_file() or (create and not path.exists())))
    db = sqlite3.connect(path.as_uri() + ("?mode=rwc" if create else "?mode=rw"),
                         uri=True, timeout=10)
    db.execute("PRAGMA trusted_schema=OFF")
    db.execute("BEGIN IMMEDIATE")
    version, = db.execute("PRAGMA application_id").fetchone()
    if create and not version and not db.execute("SELECT 1 FROM sqlite_master").fetchone():
        for statement in SCHEMA:
            db.execute(statement)
        db.execute(f"PRAGMA application_id={VERSION}")
    else:
        require(version == VERSION)
    return db


def merge(db, incoming):
    added = 0
    for record in incoming.splitlines():
        raw, body = record.split("\0")
        doc = json.loads(body)
        row = doc["report"]
        source = row["source"]
        key = doc["site"], doc["epoch"], source
        old = db.execute("SELECT raw FROM observations WHERE site=? AND epoch=? AND source=?",
                         key).fetchone()
        if old:
            require(old == (raw,))
            continue
        delay = row["max_probe_latency_ms" if source == "meraki" else "max_one_way_ms"]
        jitter, loss = row["max_jitter_ms"], row["max_loss_percent"]
        directions = row["inbound"], row["outbound"]
        inserted = db.execute(
            "INSERT INTO observations VALUES(NULL,?,?,?,?,?,?,?,?,?,?,?,?,?)",
            (*key, row["decision"], row["samples"], row["incomplete"], row["violations"],
             delay, jitter, loss, *directions, raw))
        added += 1
        if (not row["incomplete"] and None not in (delay, jitter, loss)
                and (source not in ("cisco", "teams") or "pending" not in directions)):
            x, y, z = delay / 150, jitter / 30, loss
            db.execute("INSERT INTO vectors VALUES(?,?,?,?,?,?,?)",
                       (inserted.lastrowid, x, x, y, y, z, z))
    count, size = db.execute(
        "SELECT count(*),sum(length(CAST(raw AS BLOB))+1) FROM observations").fetchone()
    require(0 < count <= 4096 and size <= LIMIT)
    if added:
        # A late observation may split any previous edge and change any nearest set.
        db.execute("DELETE FROM cache")
        db.execute("DELETE FROM follows")
        db.execute("""INSERT INTO follows
            SELECT parent,id,epoch-prior,decision!=state FROM (
              SELECT id,epoch,decision,lag(id) OVER w AS parent,
                     lag(epoch) OVER w AS prior,lag(decision) OVER w AS state
              FROM observations WINDOW w AS (PARTITION BY site,source ORDER BY epoch)
            ) WHERE parent IS NOT NULL""")
    return dict(added=added, count=count)


def nearest(db, point, source):
    identity, delay, jitter, loss = point
    require(db.execute("SELECT 1 FROM vectors WHERE id=?", (identity,)).fetchone())
    x, y, z = delay / 150, jitter / 30, loss
    radius = 0.25
    while True:
        # R*Tree bounds use outward-rounded floats. Refine against the original doubles.
        rows = db.execute("""SELECT site,epoch,decision,latency,jitter,loss
            FROM vectors v CROSS JOIN observations o ON o.id=v.id
            WHERE x0<=? AND x1>=? AND y0<=? AND y1>=? AND z0<=? AND z1>=?
                  AND source=? AND o.id!=?""",
                          (x+radius, x-radius, y+radius, y-radius, z+radius, z-radius,
                           source, identity))
        hits = sorted((math.dist((x, y, z), (a / 150, b / 30, c)), epoch, site, state)
                      for site, epoch, state, a, b, c in rows)[:10]
        if radius >= 4096 or (len(hits) == 10 and hits[-1][0] <= radius):
            break
        radius *= 2
    return [dict(site=s, epoch=t, source=source, decision=d, distance=round(r, 6))
            for r, t, s, d in hits]


def query(db, kind, site, epoch, source):
    point = db.execute("""SELECT id,latency,jitter,loss FROM observations
                          WHERE site=? AND epoch=? AND source=?""",
                       (site, epoch, source)).fetchone()
    require(point)
    key = point[0], kind
    cached = db.execute("SELECT hits FROM cache WHERE id=? AND kind=?", key).fetchone()
    if cached:
        return dict(cached=True, hits=json.loads(cached[0]))
    if kind == "similar":
        hits = nearest(db, point, source)
    else:
        rows = db.execute("""WITH RECURSIVE path(id,depth,elapsed,changed) AS (
            VALUES (?,0,0,0) UNION ALL
            SELECT child,depth+1,f.elapsed,f.changed FROM follows f JOIN path
              ON parent=path.id WHERE depth<32
        ) SELECT epoch,decision,elapsed,changed FROM path JOIN observations USING(id)
          WHERE depth>0 ORDER BY depth""", (point[0],))
        hits = [dict(site=site, epoch=t, source=source, decision=d,
                     elapsed_seconds=gap, changed=bool(changed)) for t, d, gap, changed in rows]
    if db.execute("SELECT count(*) FROM cache").fetchone()[0] >= 128:
        db.execute("DELETE FROM cache WHERE rowid=(SELECT min(rowid) FROM cache)")
    db.execute("INSERT INTO cache VALUES(?,?,?)", (*key, json.dumps(hits)))
    return dict(cached=False, hits=hits)


def benchmark(rows, token):
    sys.path.insert(0, str(configured("FOXFORGE_TANTIVY_DIR")))
    import tantivy
    texts = [(identity, " ".join(re.findall("[a-z0-9]+", " ".join(fields))))
             for identity, *fields in rows]
    expected = sorted(i for i, body in texts if token in body.split())
    clock = time.perf_counter_ns
    start = clock()
    fts = sqlite3.connect(":memory:")
    fts.execute("CREATE VIRTUAL TABLE docs USING fts5(body)")
    fts.executemany("INSERT INTO docs(rowid,body) VALUES (?,?)", texts)
    fts.commit()
    fts_build = clock() - start
    start = clock()
    builder = tantivy.SchemaBuilder()
    builder.add_text_field("body")
    builder.add_text_field("identity", stored=True)
    index = tantivy.Index(builder.build())
    writer = index.writer()
    for identity, body in texts:
        writer.add_document(tantivy.Document(body=[body], identity=[str(identity)]))
    writer.commit()
    writer.wait_merging_threads()
    index.reload()
    searcher = index.searcher()
    tantivy_build = clock() - start

    def compare(search):
        require(search() == expected)
        elapsed = []
        for _ in range(11):
            start = clock()
            results = search()
            elapsed.append(clock() - start)
            require(results == expected)
        return sorted(elapsed)[5]

    def sqlite_lookup():
        return sorted(row[0] for row in fts.execute(
            "SELECT rowid FROM docs WHERE docs MATCH ?", ('"' + token + '"',)))

    def tantivy_lookup():
        query = index.parse_query(token, ["body"])
        return sorted(int(searcher.doc(hit)["identity"][0])
                      for _, hit in searcher.search(query, len(texts)).hits)

    return dict(documents=len(texts), matches=len(expected), rounds=11,
                fts5=dict(build_ns=fts_build, median_query_ns=compare(sqlite_lookup)),
                tantivy=dict(build_ns=tantivy_build, median_query_ns=compare(tantivy_lookup)))


def lake(rows, directory):
    sys.path.insert(0, str(configured("FOXFORGE_ARROW_DIR")))
    import pyarrow as pa
    import pyarrow.parquet as pq
    types = {"long": pa.int64(), "double": pa.float64(), "string": pa.string()}
    columns = dict(site="string", epoch="long", source="string", decision="string",
                   samples="long", incomplete="long", violations="long",
                   latency_ms="double", jitter_ms="double", loss_percent="double",
                   inbound="string", outbound="string")
    schema = pa.schema([(key, types[value]) for key, value in columns.items()])
    table = pa.Table.from_arrays([pa.array(values, type=field.type)
                                  for values, field in zip(zip(*rows), schema)], schema=schema)
    dest = Path(directory).absolute()
    dest.mkdir(mode=0o700)
    log, readers = dest / "_delta_log", dest / "_readers"
    log.mkdir()
    readers.mkdir()
    part = dest / "part.parquet"
    arrow = readers / "observations.arrow"
    pq.write_table(table, str(part), compression="snappy")
    with pa.ipc.new_file(str(arrow), schema) as writer:
        writer.write_table(table)
    require(pa.ipc.open_file(str(arrow)).read_all().equals(table))
    require(pq.ParquetFile(str(part)).read().equals(table))
    # Fixed SQL and relative names avoid interpreting user paths as SQL.
    result = subprocess.run(
        [configured("FOXFORGE_DUCKDB"), "-batch", "-bail", "-csv", "-noheader",
         "_readers/observations.duckdb"], cwd=dest, timeout=30, capture_output=True,
        env={"HOME": str(readers), "PATH": os.defpath}, check=True,
        input=b"""SET autoinstall_known_extensions=false;
            SET threads=2;
            CREATE TABLE observations AS SELECT * FROM read_parquet('part.parquet');
            SELECT count(*),count(latency_ms) FROM observations;""")
    require(result.stdout.strip() == f"{len(rows)},{sum(r[7] is not None for r in rows)}".encode())
    fields = [dict(name=name, type=kind, nullable=True, metadata={})
              for name, kind in columns.items()]
    actions = [
        {"protocol": dict(minReaderVersion=1, minWriterVersion=2)},
        {"metaData": dict(id=str(uuid.uuid4()), format=dict(provider="parquet", options={}),
                          schemaString=json.dumps(dict(type="struct", fields=fields)),
                          partitionColumns=[], configuration={})},
        {"add": dict(path=part.name, size=part.stat().st_size, partitionValues={},
                     modificationTime=part.stat().st_mtime_ns // 1_000_000, dataChange=True)},
    ]
    pending = log / ".pending"
    pending.write_text("".join(json.dumps(a) + "\n" for a in actions), encoding="utf8")
    pending.rename(log / "00000000000000000000.json")
    return dict(rows=len(rows), delta_version=0, formats=["arrow", "parquet", "duckdb"])


PREFIX = "foxforge-v1-"
OBJECT = re.compile(PREFIX + r"([a-z][a-z0-9-]{0,31})-([a-f0-9]{64})\.ffh")


def digest(data):
    require(0 < len(data) <= LIMIT)
    return hashlib.sha256(data).hexdigest()


def local(path, verb, key, data):
    require(path.is_dir() and not path.is_symlink())
    if verb == "peers":
        names = []
        for entry in path.iterdir():
            if entry.name.startswith(PREFIX):
                require(len(names) < 256 and entry.is_file() and not entry.is_symlink())
                names.append(entry.name)
        return names
    target = path / key
    if verb == "put":
        # Link a complete file atomically. Never truncate a peer's existing object.
        with tempfile.NamedTemporaryFile(dir=path) as tmp:
            tmp.write(data)
            tmp.flush()
            os.fsync(tmp.fileno())
            try:
                os.link(tmp.name, target)
            except FileExistsError:
                pass
    require(target.is_file() and not target.is_symlink())
    with target.open("rb") as src:
        return src.read(LIMIT + 1)


def remote(bucket, verb, key, data):
    require(re.fullmatch(r"[a-z0-9][a-z0-9-]{1,61}[a-z0-9]", bucket))
    require(bucket == os.environ["FOXFORGE_REPLICA_BUCKET"])

    def aws(command, *args):
        return subprocess.run(
            [configured("FOXFORGE_AWS"), "s3api", command, "--bucket", bucket,
             "--no-cli-pager", "--output", "json", *args],
            stdin=subprocess.DEVNULL, capture_output=True, timeout=30, check=True).stdout

    if verb == "peers":
        listing = json.loads(aws("list-objects-v2", "--prefix", PREFIX, "--max-keys",
                                 "256", "--no-paginate"))
        require(listing["IsTruncated"] is False)
        return [item["Key"] for item in listing.get("Contents", [])]
    with tempfile.TemporaryDirectory() as tmp:
        target = Path(tmp) / "download"
        if verb == "put":
            body = Path(tmp) / "upload"
            body.write_bytes(data)
            try:
                aws("put-object", "--key", key, "--if-none-match", "*", "--body", str(body))
            except subprocess.CalledProcessError as failure:
                # A retry is successful only if the existing bytes verify below.
                require(b"PreconditionFailed" in failure.stderr)
        aws("get-object", "--key", key, "--range", f"bytes=0-{LIMIT}", str(target))
        with target.open("rb") as src:
            return src.read(LIMIT + 1)


def transfer(verb, store, peer=None, sha=None):
    data = sys.stdin.buffer.read(LIMIT + 1)
    if verb == "put":
        sha = digest(data)
    key = f"{PREFIX}{peer}-{sha}.ffh"
    require(verb == "peers" or OBJECT.fullmatch(key))
    if store.startswith("s3://"):
        value = remote(store[5:], verb, key, data)
    else:
        value = local(Path(store), verb, key, data)
    if verb == "peers":
        require(len(value) <= 256)
        peers = []
        for name in sorted(value):
            match = OBJECT.fullmatch(name)
            require(match)
            peers.append(dict(peer=match[1], sha256=match[2]))
        emit(objects=peers)
    else:
        require(digest(value) == sha)
        if verb == "get":
            sys.stdout.buffer.write(value)
        else:
            emit(peer=peer, sha256=sha, size=len(data))


def main(cmd, path, *args):
    os.umask(0o077)
    if cmd in ("put", "get", "peers"):
        return transfer(cmd, path, *args)
    with database(path, cmd == "sync") as db:
        if cmd == "sync":
            result = merge(db, sys.stdin.buffer.read().decode())
        elif cmd == "journal":
            rows = db.execute("SELECT raw FROM observations ORDER BY epoch,site,source")
            sys.stdout.buffer.write("\n".join(r[0] for r in rows).encode())
            return
        elif cmd in ("similar", "trace"):
            result = query(db, cmd, *args)
        elif cmd == "benchmark":
            rows = db.execute("SELECT id,site,source,decision,inbound,outbound FROM observations").fetchall()
        elif cmd == "lake":
            rows = db.execute("""SELECT site,epoch,source,decision,samples,incomplete,violations,
                latency,jitter,loss,inbound,outbound FROM observations ORDER BY epoch,site,source""").fetchall()
        else:
            raise ValueError()
    db.close()
    if cmd == "benchmark":
        result = benchmark(rows, *args)
    elif cmd == "lake":
        result = lake(rows, *args)
    emit(**result)


main(*sys.argv[1:])
