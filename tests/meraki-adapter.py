"""Offline parser parity plus a compile-time fake for every --live test."""
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

PRODUCTION, FAKE = map(Path, sys.argv[1:])
RULES = ["rules", "L_112233"]
DEVICE = ["history", "Q123-ABCD-5678", "wan2", "192.0.2.1",
          "2026-01-01T00:00:00Z", "2026-01-01T00:02:00Z"]
KEY = b"0"*40
rules = Path("examples/net/rules.json").read_bytes()
history = Path("examples/qos/meraki.json").read_bytes()

# Check the production artifact without ever passing --live to it.
def invoke(exe, args, data, code):
    result = subprocess.run([exe.resolve(), *args], input=data, capture_output=True, timeout=5,
                            env={"PATH": "/nonexistent", "HTTPS_PROXY": "https://invalid.invalid",
                                 "MERAKI_DASHBOARD_API_KEY": "unused", "SSLKEYLOGFILE": "unused"})
    assert result.returncode == code, (args[0], result.returncode, code)
    for marker in (KEY, b"916472", b"L_112233", b"Q123", b"private", b"192.0.2.1"):
        assert marker not in result.stdout + result.stderr
    if code == 64:
        assert not result.stdout and result.stderr
        return
    assert not result.stderr
    summary = json.loads(result.stdout)
    assert summary["authorized"] is False
    return summary


saved_rules = invoke(PRODUCTION, ["rules"], rules, 0)
saved_history = invoke(PRODUCTION, ["history", *DEVICE[-2:]], history, 0)
assert saved_rules["rules"] == 3 and saved_history["samples"] == 2
invoke(PRODUCTION, RULES, KEY, 64)
invoke(PRODUCTION, ["rules"], b'{"private":1}', 64)
invoke(PRODUCTION, ["history", *DEVICE[-2:]], b'[]', 2)

# Installed only beside the test binary in a private temporary directory.
# Fail unless the complete argument list, stdin header and environment match.
FAKE_SCRIPT = r'''#!/usr/bin/python3 -I
import os
from pathlib import Path
import sys

root = Path(__file__).parent
(root/"called").touch()
args = sys.argv[1:]
assert set(os.environ) <= {"LC_CTYPE"}
assert sys.stdin.buffer.read() == b"Authorization: Bearer " + b"0"*40 + b"\n"
target = (root/"expected").read_text()
limit = "65536" if "/networks/" in target else "1048576"
assert args == [
    "--disable", "--silent", "--fail", "--globoff", "--proto", "=https", "--noproxy", "*",
    "--no-location", "--max-redirs", "0", "--connect-timeout", "5", "--max-time", "30",
    "--request", "GET", "--header", "Accept: application/json", "--header", "@-",
    "--include", "--write-out", "\n%{response_code}", "--max-filesize", limit, "--url", target]
(root/"checked").touch()
sys.stderr.write("private")
sys.stdout.buffer.write((root/"reply").read_bytes())
sys.exit(int((root/"status").read_text()))
'''


def response(data, code=200, more=b""):
    return (f"HTTP/2 {code}\r\nContent-Type: application/json; charset=utf-8\r\n".encode()
            + more + b"\r\n" + data + f"\n{code}".encode())


with tempfile.TemporaryDirectory() as folder:
    root = Path(folder)
    binary = root / "meraki-test"
    shutil.copyfile(FAKE, binary)
    binary.chmod(0o700)
    curl = root / "fake-curl"
    curl.write_text(FAKE_SCRIPT)
    curl.chmod(0o700)

    def get(args, reply, code, key=KEY, status=0, launched=True):
        for name in ("called", "checked"):
            (root/name).unlink(missing_ok=True)
        target = "https://api.meraki.com/api/v1/"
        if args[0] == "rules":
            target += "networks/L_112233/switch/qosRules"
        else:
            target += ("devices/Q123-ABCD-5678/lossAndLatencyHistory?ip=192.0.2.1&uplink=wan2"
                       "&t0=2026-01-01T00:00:00Z&t1=2026-01-01T00:02:00Z&resolution=60")
        (root/"expected").write_text(target)
        (root/"status").write_text(str(status))
        (root/"reply").write_bytes(reply)
        report = invoke(binary, ["--live", *args], key, code)
        assert (root/"called").exists() == launched
        assert (root/"checked").exists() == launched
        return report

    size = f"Content-Length: {len(rules)}\r\n".encode()
    assert get(RULES, response(rules, more=size), 0, KEY+b"\r\n") == saved_rules
    assert get(DEVICE, response(history), 0, KEY+b"\n") == saved_history
    assert get(DEVICE, response(history.replace(b"0.12", b"2.5")), 1)["violations"] == 1
    assert get(DEVICE, response(history.replace(b"00:02:00", b"00:01:45")), 2)["incomplete"] == 1
    get(DEVICE, response(history.replace(b"00:02:00", b"00:03:00")), 64)
    first, second = json.loads(history)
    first["endTime"] = second["endTime"]
    get(DEVICE, response(json.dumps([first]).encode()), 64)
    get(RULES, response(rules), 64, status=7)
    for status in (206, 301, 302, 307, 401, 429, 500):
        get(RULES, response(rules, status), 64)
    for header in (b'LiNk: <https://private.invalid>; rel="next"', b"Content-Range: 1-2/3",
                   b"X-Next-Page: 2", b"Content-Length: 1", b"Content-Type: application/json",
                   b"Location: https://private.invalid"):
        get(RULES, response(rules, more=header+b"\r\n"), 64)
    for bad in (response(rules)[:-4], response(rules).replace(b"application/json", b"text/html"),
                response(rules.ljust(65537)), response(b"x"*100000), response(b"\xff"),
                response(b'{"private":"bad"}'), response(rules) + b"\n302"):
        get(RULES, bad, 64)
    for key in (b"", b"0"*39, b"x"*40, b"1"*40, KEY+b"\nX", KEY+b"\n\n"):
        get(RULES, b"", 64, key=key, launched=False)
    for malformed in (["rules", "N_1/../x"], ["rules", "L_1?key=1"], ["rules", "--url"],
                      ["rules", "https://example.invalid"], [*RULES, "--extra"]):
        get(malformed, b"", 64, launched=False)
    for position, value in ((1, "private"), (2, "wan2&uplink=wan1"), (3, "192.0.2.1#x"),
                            (4, "2026-02-29T00:00:00Z"), (4, DEVICE[-1]),
                            (5, "2026-01-01T00:01:00Z&x"), (5, "2026-01-02T00:01:00Z"),
                            (5, "2026-01-01T00:01:01Z")):
        malformed = DEVICE.copy()
        malformed[position] = value
        get(malformed, b"", 64, launched=False)
print("Meraki saved-export and synthetic transport tests passed")
