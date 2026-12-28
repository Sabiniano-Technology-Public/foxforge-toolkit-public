"""Synthetic Cisco MS rule exports through the installed Rust CLI."""
import json
from pathlib import Path
import subprocess
import sys


def audit(data, code=0):
    raw = data if isinstance(data, bytes) else json.dumps(data).encode()
    result = subprocess.run([sys.argv[1], "qos", "rules"], input=raw,
                            capture_output=True, timeout=5)
    assert result.returncode == code, (result.returncode, code)
    assert b"916472" not in result.stdout + result.stderr
    assert b"private" not in result.stdout + result.stderr
    if code == 64:
        assert not result.stdout and result.stderr
        return
    assert not result.stderr
    r = json.loads(result.stdout)
    assert r["schema"] == "foxforge.meraki-rules.v1"
    assert r["authorized"] is False
    assert r["decision"] == {0: "review_required", 2: "hold"}[code]
    return r


fixture = json.loads(Path("examples/net/rules.json").read_bytes())
report = audit(fixture)
assert report["rules"] == 3 and report["any_vlan"] == 1 and report["distinct_vlans"] == 1
assert report["source_limited"] == 2 and report["destination_limited"] == 3
assert report["trust"] == report["mark_46"] == report["mark_zero"] == 1
assert report["tcp"] == 1 and report["udp"] == 2 and report["first_pair"] is None
assert audit([], 2)["rules"] == 0

base = dict(vlan=4094, protocol="TCP", dscp=63)
wild = dict(vlan=None, protocol="ANY", dscp=-1, srcPort=None, dstPortRange=None)
assert audit([wild])["any_protocol"] == 1
assert audit([base, wild], 2)["action_overlaps"] == 1
assert audit([base, base], 2)["duplicate_pairs"] == 1
assert audit([base, dict(base, protocol="UDP", dscp=0)])["action_overlaps"] == 0
assert audit([base, dict(base, vlan=1, dscp=0)])["action_overlaps"] == 0
assert audit([dict(base, srcPort=1), dict(base, srcPort=65535, dscp=0)])["rules"] == 2
assert audit([dict(base, srcPortRange="1-65535")])["source_limited"] == 0
both = dict(base, srcPort=2000, srcPortRange="70-80", dstPort=3000, dstPortRange="3000-3100")
assert audit([both], 2)["ambiguous"] == 1
assert audit([dict(base, vlan=i) for i in range(1, 513)])["rules"] == 512
audit([base] * 513, 64)
audit([fixture[0], fixture[0]], 64)
for change in (
    dict(networkId="private"), dict(protocol="ICMP"), dict(protocol="ANY", dstPort=53),
    dict(id="private"), dict(id=916472), dict(id=""), dict(id="1"*33),
    dict(vlan=0), dict(vlan=4095), dict(vlan="1"), dict(dscp=-2), dict(dscp=64),
    dict(dscp=None), dict(dscp=1.5), dict(dscp="46"), dict(srcPort=0),
    dict(dstPort=65536), dict(srcPortRange="80-79"), dict(srcPortRange="1-65536"),
    dict(dstPortRange="01-2"), dict(dstPortRange="1-2-3"), dict(srcPort=["private"])
):
    audit([{**base, **change}], 64)
for key in base:
    audit([{k: v for k, v in base.items() if k != key}], 64)
for bad in (
    b"{}", b"[{}]", b"[] trailing", b"[]".ljust(65537), b"\xff",
    b'[{"vlan":1,"vlan":null,"protocol":"UDP","dscp":0}]',
    b'[{"vlan":1,"protocol":"UDP","dscp":+1}]',
    b'[{"vlan":1,"protocol":"UDP","dscp":01}]',
    b'[{"vlan":1,"protocol":"UDP","dscp":0},]',
):
    audit(bad, 64)
print("Meraki switch QoS rules passed")
