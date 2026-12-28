"""Assert the exact read-only devnet request without a network connection."""
import json
from pathlib import Path
import subprocess
import sys
import tempfile


def address(data):
    alphabet = "123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz"
    result = ""
    number = int.from_bytes(data, "big")
    while number:
        number, remainder = divmod(number, 58)
        result = alphabet[remainder] + result
    return "1" * (len(data) - len(data.lstrip(b"\x00"))) + result


TRANSPORT = r'''#!/usr/bin/python3 -I
import json
import os
from pathlib import Path
import sys

root = Path(__file__).parent
(root / "called").touch()
assert set(os.environ) <= {"LC_CTYPE"}
assert sys.argv[1:] == [
    "--disable", "--silent", "--fail", "--globoff", "--proto", "=https",
    "--noproxy", "*", "--no-location", "--connect-timeout", "5", "--max-time", "15",
    "--max-filesize", "4096", "--data-binary", "@-", "--header", "Content-Type: application/json",
    "--write-out", "\n%{response_code}\n%{content_type}", "--url", "https://api.devnet.solana.com"]
assert json.load(sys.stdin) == json.loads((root / "request").read_bytes())
(root / "checked").touch()
sys.stderr.write("private-marker")
sys.stdout.buffer.write((root / "reply").read_bytes())
sys.exit(int((root / "status").read_text()))
'''

binary = Path(sys.argv[1]).resolve()
account = address(bytes(range(32)))
maximum = str(2**64 - 1)
response = ('{"id":1, "result":{"value":18446744073709551615,'
            '"context":{"apiVersion":"3.0.1","slot":134}}, "jsonrpc":"2.0"}')


with tempfile.TemporaryDirectory() as work:
    root = Path(work)
    curl, called, checked = root/"curl", root/"called", root/"checked"
    curl.write_text(TRANSPORT)
    curl.chmod(0o700)

    def run(body=response, key=account, commitment="finalized", status=0,
            http="200", mime="application/json; charset=utf-8", fail=False, launch=True):
        called.unlink(missing_ok=True)
        checked.unlink(missing_ok=True)
        params = [key, {"commitment": commitment}]
        request = dict(method="getBalance", jsonrpc="2.0", id=1, params=params)
        (root/"request").write_text(json.dumps(request))
        (root/"reply").write_text(f"{body}\n{http}\n{mime}")
        (root/"status").write_text(str(status))
        result = subprocess.run([binary, "--live", commitment], input=(key+"\n").encode(),
                                capture_output=True, timeout=10, env={
                                    "FOXFORGE_SOLANA_CURL": str(curl),
                                    "HTTPS_PROXY": "https://invalid.invalid",
                                    "SSLKEYLOGFILE": "private-marker",
                                })
        assert called.exists() == checked.exists() == launch
        assert b"private-marker" not in result.stdout+result.stderr
        assert result.returncode == (64 if fail else 0)
        if fail:
            assert result.stderr and not result.stdout
            return
        assert not result.stderr and key.encode() not in result.stdout
        data = json.loads(result.stdout)
        assert data["authorized"] is False and data["cluster"] == "devnet"
        assert data["commitment"] == commitment and data["slot"] == "134"
        return data["lamports"]

    assert run() == maximum
    zero = response.replace(maximum, "0").replace('"apiVersion":"3.0.1",', "")
    assert run(zero, key=address(bytes(32)), commitment="confirmed") == "0"
    assert run(key=address(bytes([255])*32)) == maximum
    for key in ("", "1"*31, "1"*33, "0"*44, "z"*44, account+"\n", "private-marker"):
        run(key=key, launch=False, fail=True)
    run(commitment="processed", launch=False, fail=True)
    for invalid in (response.replace('"id":1', '"id":2'), response.replace(maximum, "-1"),
                    response.replace(maximum, str(2**64)), response.replace(maximum, "1e3"),
                    response.replace(maximum, "01"), response.replace(maximum, '"123"'),
                    response.replace('"id":1', '"id":1,"id":1'),
                    response.replace('"slot":134', '"slot":134,"slot":0'),
                    response.replace('"slot":134', '"slot":null'),
                    response.replace('"id":1,', ''), response[:-1], response + "{}",
                    '{"error":{"message":"private-marker"},"jsonrpc":"2.0","id":1}',
                    response + " "*4096):
        run(invalid, fail=True)
    run(status=1, fail=True)
    run(http="302", fail=True)
    run(http="206", fail=True)
    run(mime="text/html", fail=True)
print("Devnet getBalance transport, canonical addresses and exact lamport bounds passed")
