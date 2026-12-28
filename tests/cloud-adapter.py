"""Offline POSIX CLI contract. No real provider, credential or network is needed."""
import json
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory


binary = Path(sys.argv[1]).resolve(strict=True)
commands = {
    "aws": ["ec2", "describe-instances", "--query",
            "Reservations[].Instances[].[State.Name || 'None']", "--output", "text",
            "--no-cli-pager"],
    "az": ["vm", "list", "--show-details", "--query",
           "[].{state: powerState || 'VM unknown'}", "--output", "tsv"],
}
graph = [
    "rest", "--method", "get", "--url",
    "https://graph.microsoft.com/v1.0/users?$select=accountEnabled&$top=999",
    "--query",
    "!contains(keys(@), 'error') && [contains(keys(@), '@odata.nextLink'), \"@odata.nextLink\", map(&accountEnabled, value)]",
    "--output", "json",
]
shim = r"""
import json, os, sys, time
from pathlib import Path
home = Path(os.environ["HOME"])
assert sys.stdin.read() == ""
assert "FAKE_SECRET" not in os.environ
assert "AWS_ENDPOINT_URL" not in os.environ
assert "PYTHONPATH" not in os.environ
name = Path(sys.argv[0]).name
if name == "aws":
    assert os.environ["AWS_PROFILE"] == "fictional"
    assert os.environ["AWS_EC2_METADATA_DISABLED"] == "true"
    assert os.environ["AWS_IGNORE_CONFIGURED_ENDPOINT_URLS"] == "true"
    assert "AZURE_CONFIG_DIR" not in os.environ
else:
    assert os.environ["AZURE_CONFIG_DIR"] == str(home)
    assert os.environ["AZURE_EXTENSION_USE_DYNAMIC_INSTALL"] == "no"
    assert os.environ["AZURE_AUTO_UPGRADE_ENABLE"] == "no"
    assert "AWS_PROFILE" not in os.environ
called = home / "called"
index = len(called.read_text().splitlines()) if called.exists() else 0
with called.open("a") as f:
    print(json.dumps([name, *sys.argv[1:]]), file=f)
mode = (home / "mode").read_text().splitlines()[index]
sys.stdout.buffer.write((home / str(index)).read_bytes())
sys.stdout.buffer.flush()
if mode == "timeout":
    time.sleep(10)
elif mode == "error":
    sys.exit(2)
elif mode == "warning":
    print("private-marker", file=sys.stderr)
"""


def page(rows, url=None):
    return json.dumps([url is not None, url, rows]).encode() + b"\n"


def check(args, data=b"", status=64, mode="ok", invoked=True, more=()):
    called = home / "called"
    called.unlink(missing_ok=True)
    (home / "0").write_bytes(data)
    for index, (_, body, _) in enumerate(more, 1):
        (home / str(index)).write_bytes(body)
    (home / "mode").write_text("\n".join([mode, *(m for _, _, m in more)]))
    result = subprocess.run([binary, *args.split()], cwd=home, env=env,
                            input=b"private-marker", capture_output=True, timeout=5)
    assert result.returncode == status, (args, result.returncode)
    assert b"private-marker" not in result.stdout + result.stderr
    assert called.exists() == invoked, args
    if invoked:
        tool = "aws" if " aws " in args else "az"
        query = graph if " entra " in args else commands[tool]
        expected = [[tool, *query]]
        expected.extend([tool, *graph[:4], url, *graph[5:]] for url, _, _ in more)
        assert [json.loads(line) for line in called.read_text().splitlines()] == expected
    if status == 64:
        assert not result.stdout and result.stderr
        if mode == "timeout":
            assert b"timed out" in result.stderr
        return
    assert not result.stderr
    report = json.loads(result.stdout)
    assert report["schema"] == "foxforge.inventory.v1"
    assert report["format"] == args.split()[1] and report["authorized"] is False
    assert report["decision"] == {0: "review_required", 2: "hold"}[status]
    return report


with TemporaryDirectory() as tmp:
    home = Path(tmp).resolve()
    env = {"PATH": str(home), "HOME": str(home), "AZURE_CONFIG_DIR": str(home),
           "AWS_PROFILE": "fictional", "AWS_ENDPOINT_URL": "https://example.invalid/",
           "FAKE_SECRET": "private-marker", "PYTHONPATH": "private-marker"}
    aws = "--live aws --expect 2"
    azure = "--live azure --expect 2"
    entra = "--live entra --expect 2"
    data = b"running\nstopped\n"
    check(aws, invoked=False)
    for tool in commands:
        script = home / tool
        script.write_text(f"#!{sys.executable} -I\n" + shim)
        script.chmod(0o700)

    for args in ("", "aws --expect 2", "--live aws", "--live aws --expect 0",
                 "--live az --expect 2", aws + " --expect-active 3",
                 aws + " --timeout 0", azure + " --timeout 61",
                 aws + " --profile private-marker", aws + " --expect 1",
                 "--live aws --expect 2;private-marker"):
        check(args, invoked=False)

    env["AWS_ROLE_ARN"] = "private-marker"
    check(aws, invoked=False)
    del env["AWS_ROLE_ARN"]
    a = check(aws + " --expect-active 1", data, 0)
    assert a["rows"] == 2 and a["metrics"]["running"] == 1
    b = check(azure + " --timeout 4", b"VM running\r\nVM deallocated\r\n", 0)
    assert b["metrics"]["not_running"] == 1
    check(aws, b"running\n", 2)
    check(aws + " --expect-active 2", data, 2)
    assert check(azure, b"VM running\nVM unknown\n", 2)["incomplete"]
    assert check(aws, b"None\nstopped\n", 2)["incomplete"]
    for output in (b"", b"running\nstopped", b"private-marker\nrunning\n",
                   data + b"\xff\n", b"running\n" * 8193):
        check(aws, output)
    check(aws, data, mode="error")
    check(aws, data, mode="warning")
    check("--live entra", invoked=False)
    check("--live entra --expect 13105", invoked=False)
    accounts = b"[\r\n false,\r\n null,\r\n [true, false]\r\n]\r\n"
    c = check(entra + " --expect-active 1", accounts, 0)
    assert c["metrics"]["enabled"] == 1 and c["metrics"]["disabled"] == 1
    check(entra + " --expect-active 2", accounts, 2)
    check(entra, page([True]), 2)
    assert check(entra, page([False, None]), 2)["metrics"]["unknown"] == 1
    for output in (b"false\n", page([]), page([1, False]), page(["true", False]),
                   b"[false,null,[tr ue,null]]\n", b"[false,null,[true,]]\n",
                   b"[true,null,[true,false]]\n", b"[false,\"\",[true,false]]\n",
                   accounts + b"[]\n", page([True] * 1000)):
        check(entra, output)
    url = graph[4] + "&$skiptoken=private-marker%2B%2F%3D"
    other = url.replace("$", "%24") + "z"
    for bad in ("", "private-marker", url.replace("https:", "http:"),
                url.replace(".com/", ".com.evil.invalid/"), url.replace(".com/", ".com@x/"),
                url.replace("users?", "users/../me?"), url.replace("999", "1000"),
                url + "&$skiptoken=z", url + "&$expand=x", url + "#fragment",
                url + "%0d", url + " ", url.replace("accountEnabled", "displayName")):
        check(entra, page([True, False], bad))
    first = page([True] * 999, url)
    combined = check("--live entra --expect 1000 --expect-active 999", first, 0,
                     more=[(url, page([], other), "ok"), (other, page([False]), "ok")])
    saved = subprocess.run([binary.with_name("foxforge"), "inventory", "entra", "--expect",
                            "1000", "--expect-active", "999"], check=True, capture_output=True,
                           input=b"AccountEnabled\n" + b"true\n" * 999 + b"false\n", timeout=5)
    assert combined == json.loads(saved.stdout)
    for failure in ("error", "warning"):
        check(entra, page([True], url), more=[(url, page([False]), failure)])
    check(entra, page([True], url), more=[(url, page([False], url), "ok")])
    check(entra, page([True], url), more=[(url, page([None]), "ok")], status=2)
    check(entra, page([True], url), more=[(url, b"false\n", "ok")])
    check(entra, page([], url + "0"), more=[
        (url + str(i), page([True], url + str(i + 1)), "ok") for i in range(15)])
    check(entra, page([False] * 999, url + "0"), more=[
        (url + str(i), page([False] * 999, url + str(i + 1)), "ok") for i in range(10)])
    check(aws + " --timeout 1", data, mode="timeout")

print("Cloud adapter passed isolated provider, completeness, redaction and timeout checks")
