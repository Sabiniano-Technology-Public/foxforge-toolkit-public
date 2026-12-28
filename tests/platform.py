"""Offline inventory checks for a compiled FoxForge executable."""
import json
from pathlib import Path
import subprocess
import sys


def inventory(args, data, code=0, **metrics):
    result = subprocess.run(
        [sys.argv[1], "inventory", *args.split()],
        input=data.encode(), capture_output=True, timeout=5,
    )
    assert result.returncode == code, (args, result.returncode)
    for marker in (b"demo-", b"KB123456", b"/nix/store/", b"example.org"):
        assert marker not in result.stderr + result.stdout, args
    if code == 64:
        assert not result.stdout and result.stderr, args
        return
    assert not result.stderr, args
    report = json.loads(result.stdout)
    assert report["schema"] == "foxforge.inventory.v1"
    assert report["format"] == args.split()[0]
    assert report["authorized"] is False
    assert report["decision"] == {0: "review_required", 2: "hold"}[code]
    assert metrics.items() <= report["metrics"].items(), args
    return report


pair = Path("examples/inventory/packages.tsv").read_text(encoding="utf-8")
report = inventory("dpkg --expect 2 --compare", pair, 2,
                   retained=1, added=1, removed=1, installed=2)
assert report["rows"] == 2 and report["incomplete"] is False
broken = pair.replace("installed", "unpacked", 1)
assert inventory("dpkg --compare", broken, 2, baseline_incomplete=True)["incomplete"]
inventory("dpkg", "demo-tool\t\tnot-installed", installed=0)
inventory("dpkg", "demo-tool\t\tinstalled", 64)

for fmt, rows, metric in (
    ("pacman", ["demo-a 1", "demo-b 2"], "installed"),
    ("rpm", ["demo-a\t1-2\ti686", "demo-a\t1-2\tx86_64"], "installed"),
    ("pkg", ["demo-a\t1.0_1,2", "demo-b\t2"], "installed"),
    ("pkgutil", ["org.example.demo-agent", "org.example.demo-kit"], "receipts"),
    ("hotfix", ["KB123456", "KB123457"], "hotfixes"),
    ("nix", [f"/nix/store/{n:032}-demo-tool" for n in (1, 2)], "store_paths"),
):
    body = "\r\n".join(rows)
    inventory(fmt, body, **{metric: 2})
    payload = "\ufeff" + body + "\r\n---\r\n" + "\n".join(reversed(rows))
    inventory(fmt + " --compare", payload, retained=2, added=0, removed=0)
    inventory(fmt + " --compare", body + "\n---\n" + rows[1], 2, removed=1, added=0)
    inventory(fmt + " --compare", payload + "\n" + rows[0], 64)
    inventory(fmt + " --compare", body + "\n---\n", 64)
    inventory(fmt + " --compare", payload + "\n---\n" + body, 64)
    inventory(fmt + " --compare", body, 64)
    inventory(fmt + " --expect-active 1", body, 64)

inventory("hotfix", "KB123456\tuser@example.org", 64)
inventory("pkgutil", "user@example.org", 64)
inventory("pkg", "demo-a\t1.2_3,bad", 64)
inventory("dpkg", "demo-a\t1,2\tinstalled", 64)
inventory("ad --expect 2 --expect-active 0", "Enabled\nFalse\nFalse", disabled=2)
inventory("entra --expect-active 1", "AccountEnabled\nTrue\nnull", 2, unknown=1)
inventory("aws --expect-active 2", "running\nstopped", 2, running=1, expected_active=2)
inventory("azure --expect-active 1 --window 9 12 3", "VM running", running=1)
inventory("aws --compare", "running\n---\nrunning", 64)
inventory("aws --expect 1 --expect-active 2", "running", 64)
inventory("ad --expect-active 1 --expect-active 1", "Enabled\nTrue", 64)
print("Offline software comparison and state expectations passed")
