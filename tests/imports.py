"""Exercise raw inputs through the installed CLI and verify the public JSON contract."""
import json
from datetime import datetime, timedelta
from pathlib import Path
import subprocess
import sys

def check(args, file, code, expected):
    data = Path('examples', file).read_bytes()
    out = subprocess.run([sys.argv[1], *args.split()], input=data, capture_output=True, timeout=5)
    assert out.returncode == code and not out.stderr, (args, out.returncode)
    report = json.loads(out.stdout)
    assert report['authorized'] is False and expected.items() <= report.items(), args
    for suffix in (b'unexpected-identifying-field', bytes(65537)):
        bad = subprocess.run([sys.argv[1], *args.split()], input=data+suffix, capture_output=True, timeout=5)
        assert bad.returncode == 64 and not bad.stdout and suffix not in bad.stderr, args

check('qos meraki', 'qos/meraki.json', 0, dict(samples=2, max_one_way_ms=None, max_probe_latency_ms=45.6))
check('qos meraki --window 2026-01-01T00:00:00Z 2026-01-01T00:03:00Z',
      'qos/meraki.json', 2, dict(samples=2, incomplete=1, decision='hold'))
check('qos meraki', 'qos/series.json', 2,
      dict(samples=2, max_jitter_ms=None, max_probe_latency_ms=32.1, decision='hold'))
check('qos assess', 'qos/measurements.tsv', 2, dict(incomplete=1, decision='hold'))
check('qos calls', 'qos/calls.tsv', 1, dict(outbound='fail', inbound='pass'))
check('inventory aws --expect 3', 'inventory/aws.txt', 0, dict(rows=3))
check('inventory windows --expect 3', 'inventory/windows.csv', 2, dict(rows=2))

def minute(i):
    return (datetime(2026, 1, 1) + timedelta(minutes=i)).isoformat() + 'Z'

def daily_export(count):
    return json.dumps([dict(startTime=minute(i), endTime=minute(i+1),
                            latencyMs=36, lossPercent=0.1, jitter=5, goodput=300)
                       for i in range(count)]).encode()

probe = [sys.argv[1], 'qos', 'meraki']
day = daily_export(1440)
result = subprocess.run(probe + ['--window', minute(0), minute(1440)], input=day,
                        capture_output=True, check=True, timeout=5)
report = json.loads(result.stdout)
assert report['samples'] == 1440 and report['incomplete'] == 0
assert b'2026-' not in result.stdout and not result.stderr
for bad in (day.ljust(1024*1024+1), daily_export(4097), b'[{"serial":"private-value"}]'):
    result = subprocess.run(probe, input=bad, capture_output=True, timeout=5)
    assert result.returncode == 64 and not result.stdout and b'private-value' not in result.stderr

import sqlite3
import base64
import hashlib
import re
for mode in ('refs','access','quorum'):
    check('policy ' + mode, 'policy/' + mode + '.tsv', 0, dict(decision="review_required"))
check("net path desk-1 voice-1","net/topology.tsv",0,dict(path=['desk-1','poe-1','meraki-1','vpn-1','voice-1']))
check("net rtcp 8000","net/receiver.hex",0,dict(decision="review_required"))

def call(args, data=b''):
    return subprocess.run([sys.argv[1], *args.split()], input=data, capture_output=True, check=True, timeout=5).stdout

m = call("history record site-a 42 meraki", Path('examples/qos/meraki.json').read_bytes())
c = call("history record site-a 84 calls", Path('examples/qos/calls.tsv').read_bytes())
h = call("history merge", c+m+c)
assert h == m+c
assert call('history search blocked', h) == c
assert json.loads(call('history reports', h).splitlines()[1])['report']['decision'] == 'blocked'
with sqlite3.connect(':memory:') as db:
    db.executescript(call('history sql', h).decode())
    assert db.execute("select source,decision from review_queue").fetchall() == [('cisco','blocked')]
    assert db.execute("select worst_delay_ms from voice_trend where source='meraki'").fetchall() == [(45.6,)]
page = call("workspace")
script = re.search(b"<script>(.*?)</script>",page,re.S).group(1)
assert b"script-src 'sha256-"+base64.b64encode(hashlib.sha256(script).digest())+b"'" in page
assert [d["decision"] for d in json.loads(re.search(b'<template id="samples">(.*?)</template>',page,re.S).group(1))] == ['review_required','hold','blocked']
print('CLI and SQLite integration passed')
