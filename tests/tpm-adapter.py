"""No TPM device, real key, simulator or host toolkit is used by this test."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time


binary = Path(sys.argv[1]).resolve()
KEY = b"fixture-key-only" * 2
PCR = b"P" * 96
PARENT = b"\0\x0b" + b"N" * 32
AK = b"verifier-pinned-public-fixture"


TOOLS = r'''#!/usr/bin/python3 -I
from pathlib import Path
import os
import sys

exe = Path(sys.argv[0])
op = exe.name[5:]
args = sys.argv[1:]
stdin = sys.stdin.buffer.read()
assert set(os.environ) <= {"LC_CTYPE","TPM2TOOLS_TCTI"}
if op == "checkquote":
    assert "TPM2TOOLS_TCTI" not in os.environ
else:
    assert os.environ["TPM2TOOLS_TCTI"] == "device:/dev/tpmrm0"
sys.stderr.write("private-marker")
assert not stdin or op == "create"
pcr = b"P" * 96
parent = "0x81000001"
bank = "sha256:0,2,7"
policy = b"D" * 32
key = b"fixture-key-only" * 2
if op == "readpublic":
    assert args == ["-c",parent,"-n","name"]
    Path("name").write_bytes(b"\0\x0b"+b"N"*32)
elif op == "pcrread":
    assert args == ["-o","current",bank]
    Path("current").write_bytes(pcr)
elif op == "createpolicy":
    assert args == ["--policy-pcr","-l",bank,"-f","pcr.bin","-L","pol"]
    assert Path("pcr.bin").read_bytes() == pcr
    Path("pol").write_bytes(policy)
elif op == "create":
    assert args == ["-C",parent,"-i","-","-L","pol","-u","pub","-r","priv"]
    assert stdin == key and Path("pol").read_bytes() == policy
    public = bytes.fromhex("0008000b000000120020")+policy+bytes.fromhex("00100020")+b"I"*32
    Path("pub").write_bytes(len(public).to_bytes(2,"big")+public)
    Path("priv").write_bytes(b"opaque")
elif op == "load":
    assert args == ["-C",parent,"-u","pub","-r","priv","-c","key.ctx"]
    assert Path("priv").read_bytes() == b"opaque"
    Path("key.ctx").touch()
elif op == "unseal":
    assert args == ["-c","key.ctx","-p","pcr:sha256:0,2,7"]
    assert Path("key.ctx").exists()
    sys.stdout.buffer.write(key)
else:
    assert args[:10] == ["-g","sha256","-l",bank,"-q","nonce","-m","quote","-s","sig"]
    nonce = Path("nonce").read_bytes()
    message = (bytes.fromhex("ff54434780180022000b")+b"Q"*32+b"\0\x20"+nonce+
               bytes(25)+bytes.fromhex("00000001000b038500000020")+b"Z"*32)
    signature = bytes.fromhex("0014000b")+b"S"*256
    if op == "quote":
        assert args[10:] == ["-c","0x81010002"]
        Path("quote").write_bytes(message)
        Path("sig").write_bytes(signature)
    else:
        assert op == "checkquote" and args[10:] == ["-u","ak.pem","-f","pcr.bin"]
        assert Path("pcr.bin").read_bytes() == pcr
        assert Path("ak.pem").read_bytes() == b"verifier-pinned-public-fixture"
        assert Path("quote").read_bytes() == message and Path("sig").read_bytes() == signature
'''


with tempfile.TemporaryDirectory() as folder:
    root = Path(folder)
    tools, policy, tmp = root/"tools", root/"policy", root/"tmp"
    for path in (tools, policy, tmp):
        path.mkdir(mode=0o700)
    for op in "readpublic pcrread createpolicy create load unseal quote checkquote".split():
        program = tools / ("tpm2_" + op)
        program.write_text(TOOLS)
        program.chmod(0o700)
    for path, value in (("pcr.bin", PCR), ("parent.name", PARENT), ("ak.pem", AK)):
        pin = policy/path
        pin.write_bytes(value)
        pin.chmod(0o600)

    def run(*args, data=b"", fail=False):
        result = subprocess.run([binary, *args], capture_output=True, timeout=15, input=data,
                                env=dict(FOXFORGE_TPM_TOOLS=str(tools), TMPDIR=str(tmp),
                                         FOXFORGE_TPM_POLICY=str(policy), EXTRA="private-marker"))
        assert not list(tmp.iterdir())
        for marker in (b"private-marker", KEY, PCR, AK, b"opaque"):
            assert marker not in result.stdout+result.stderr
        assert result.returncode == (64 if fail else 0), (args[0], result.returncode)
        if fail:
            assert not result.stdout and result.stderr
        else:
            summary = json.loads(result.stdout)
            assert summary["authorized"] is False and summary["decision"] == "review_required"
            assert summary["operation"] == args[0] and not result.stderr

    sealed, recovered = root/"sealed", root/"recovered"
    run("seal", sealed, data=KEY[:-1], fail=True)
    run("seal", sealed, data=KEY+b"!", fail=True)
    (policy/"parent.name").write_bytes(PARENT[:-1]+b"M")
    run("seal", sealed, data=KEY, fail=True)
    (policy/"parent.name").write_bytes(PARENT)
    run("seal", sealed, data=KEY)
    run("seal", sealed, data=KEY, fail=True)
    (policy/"pcr.bin").write_bytes(b"F"*96)
    run("recover", sealed, recovered, fail=True)
    (policy/"pcr.bin").write_bytes(PCR)
    public = (sealed/"pub").read_bytes()
    (sealed/"pub").write_bytes(public[:9]+b"\x52"+public[10:])
    run("recover", sealed, recovered, fail=True)
    assert not recovered.exists()
    (sealed/"pub").write_bytes(public)
    run("recover", sealed, recovered)
    assert recovered.read_bytes() == KEY and recovered.stat().st_mode & 0o077 == 0
    run("recover", sealed, recovered, fail=True)

    request, other, evidence = root/"request", root/"other", root/"evidence"
    run("challenge", request)
    run("challenge", request, fail=True)
    run("challenge", other)
    run("quote", request, evidence)
    run("verify", other, evidence, fail=True)
    message = (evidence/"quote").read_bytes()
    (evidence/"quote").write_bytes(message[:108]+b"\x01"+message[109:])
    run("verify", request, evidence, fail=True)
    (evidence/"quote").write_bytes(message)
    (policy/"ak.pem").write_bytes(b"wrong")
    run("verify", request, evidence, fail=True)
    (policy/"ak.pem").write_bytes(AK)
    signature = (evidence/"sig").read_bytes()
    (evidence/"sig").write_bytes(signature[:-1]+b"T")
    run("verify", request, evidence, fail=True)
    (evidence/"sig").write_bytes(signature)
    os.utime(request/"nonce", (time.time()-360,)*2)
    run("verify", request, evidence, fail=True)
    os.utime(request/"nonce")
    run("verify", request, evidence)
    run("verify", request, evidence, fail=True)
print("TPM tool contract, PCR policy, recovery, challenge expiry and replay checks passed")
