"""Exercise production command construction with isolated fictional native clients."""
import io
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tarfile
import tempfile

binary = Path(sys.argv[1]).resolve()
core = binary.with_name("foxforge")
powershell = ["powershell.exe", "-NoProfile", "-NonInteractive", "-Command"]
stop = "$ErrorActionPreference='Stop'; "
policy = ("Package files:\n 100 /var/lib/dpkg/status\n     release a=now\n"
          " 500 https://demo-private.example suite/main amd64 Packages\n"
          "     origin demo-private.example\nPinned packages:\n")
display = ("interface: 'wl_compositor', version:  5, name:  1\n"
           "interface: 'wl_output', version:  4, name:  2\n"
           "    name: 'demo-private'\n")
image = "* demo-private " + "a" * 64 + ".0\n    origin refspec: demo-private\n"
nix = "/nix/store/" + "1" * 32 + "-demo-private\n"
cases = {
    "win-services": (powershell + [stop + "Get-Service | ForEach-Object { [string]$_.Status }"],
                     "Running\r\nStopped\r\n", 2),
    "win-devices": (powershell + [stop + "Get-PnpDevice -PresentOnly | ForEach-Object { [string]$_.Status }"],
                    "OK\r\n", 1),
    "win-build": (powershell + [stop + "(Get-CimInstance Win32_OperatingSystem).BuildNumber"],
                  "22000\r\n", 1),
    "mac-keychains": (["security", "list-keychains", "-d", "user"],
                      '    "/Users/demo-private/login.keychain-db"\n', 1),
    "mac-signature": (["codesign", "--verify", "--strict", "/System/Applications/Calculator.app"], "", 1),
    "mac-version": (["sw_vers", "-productVersion"], "15.2.1\n", 1),
    "arch-packages": (["pacman", "-Qk"], "demo-private: 7 total files, 0 missing files\n", 1),
    "wayland-outputs": (["wayland-info"], display, 1),
    "arch-snapshots": (["snapper", "--csvout", "--no-headers", "list", "--columns", "number"],
                       "0\n5*\n6\n", 2),
    "arch-rollback": (["snapper", "status", "5..0"], "c..... /demo-private\n", 1),
    "debian-packages": (["dpkg-query", "-W", r"--showformat=${db:Status-Status}\n"], "installed\n", 1),
    "debian-repos": (["apt-cache", "-o", "Dir::Cache::pkgcache=", "-o",
                      "Dir::Cache::srcpkgcache=", "policy"], policy, 1),
    "debian-vms": (["virsh", "--readonly", "--connect", "qemu:///system",
                    "list", "--id", "--state-running"], "4\n19\n", 2),
    "rhel-images": (["ostree", "admin", "status"], image, 1),
    "rhel-policy": (["getenforce"], "Enforcing\n", 1),
    "freebsd-jails": (["jls", "jid"], "3\n7\n", 2),
    "freebsd-pf": (["pfctl", "-s", "info"], "Status: Enabled for 0 days\nDebug: Urgent\n", 1),
    "freebsd-pools": (["zpool", "list", "-H", "-o", "health"], "ONLINE\n", 1),
    "nix-eval": (["nix-instantiate", "--eval", "--strict", "--expr", "builtins.currentSystem"],
                 '"x86_64-linux"\n', 1),
    "nix-store": (["nix-store", "--query", "--requisites", "/run/current-system"], nix, 1),
    "nix-caches": (["nix", "--extra-experimental-features", "nix-command",
                    "config", "show", "substituters"], "https://demo-private.example\n", 1),
    "minix-runtime": (["foxforge-minix-probe"], "MINIX3 runtime=ok pipe=ok\n", 1),
}


def check(arguments, data="", code=0, **expect):
    result = subprocess.run([binary, *arguments], cwd=root, env=environment,
                            input=data.encode(), capture_output=True, timeout=7)
    assert result.returncode == code, (arguments, result.returncode)
    assert b"demo-private" not in result.stdout + result.stderr, arguments
    if code == 64:
        assert result.stderr and not result.stdout
        return
    assert not result.stderr
    report = json.loads(result.stdout)
    assert report["schema"] == "foxforge.platform.v1"
    assert report["query"] == arguments[1] and report["action"] == arguments[0][2:]
    assert report["live"] == (arguments[0] == "--live")
    assert report["authorized"] is False
    assert report["decision"] == {0: "review_required", 1: "blocked", 2: "hold"}[code]
    assert expect.items() <= report.items(), (arguments, expect, report)
    return report


def script(name, source):
    path = root / name
    path.write_text(source, encoding="utf-8")
    path.chmod(0o700)


def client(argv, body, extra=""):
    script(argv[0], f"""#!{sys.executable} -I
import os, sys
assert sys.argv[1:] == {argv[1:]!r}
assert not sys.stdin.read() and "FOX_PRIVATE" not in os.environ
assert os.environ["LC_ALL"] == "C"
sys.stdout.buffer.write({body.encode()!r})
{extra}
""")


def offline(query, body, code, count=1, **extra):
    return check(["--stdin", query, "--expect", str(count)], body, code, **extra)


def extract_deb(data):
    assert data.startswith(b"!<arch>\n")
    members = {}
    offset = 8
    while offset < len(data):
        header = data[offset:offset + 60]
        assert header[-2:] == bytes((96, 10))
        size = int(header[48:58])
        offset += 60
        members[header[:16].strip()] = data[offset:offset + size]
        offset += size + size % 2
    assert list(members) == [b"debian-binary", b"control.tar", b"data.tar"]
    assert members[b"debian-binary"] == b"2.0\n"
    with tarfile.open(fileobj=io.BytesIO(members[b"control.tar"])) as control:
        assert b"Version: 1-1\n" in control.extractfile("./control").read()
    return members[b"data.tar"]


def packages(kind, suffix):
    def action(mode, revision, data, code=0):
        check([mode, kind, str(revision), str(root)], data, code, version=revision)

    selected = root / f"foxforge-{suffix}.selected"
    old = root / f"foxforge-evidence-1.{suffix}"
    observation = "demo-private\n"
    action("--stage", 1, "", 64)
    assert not selected.exists()
    action("--stage", 1, observation)
    original = old.read_bytes()
    archive = extract_deb(original) if suffix == "deb" else original
    with tarfile.open(fileobj=io.BytesIO(archive)) as tar:
        doc = "usr/share/doc/foxforge-evidence/observation.txt"
        assert tar.getnames() == ([".PKGINFO", doc] if suffix != "deb" else [doc])
        if suffix != "deb":
            assert b"pkgver = 1-1\n" in tar.extractfile(".PKGINFO").read()
        assert tar.extractfile(doc).read() == observation.encode()
        assert all(item.isfile() and item.mode == 0o644 for item in tar)
    action("--stage", 2, "new\n")
    action("--rollback", 1, "wrong\n", 64)
    old.write_bytes(original[:-1])
    action("--rollback", 1, observation, 64)
    assert selected.read_bytes() == b"foxforge-v1 2"
    old.write_bytes(original)
    action("--rollback", 1, observation)
    assert selected.read_bytes() == b"foxforge-v1 1"
    action("--stage", 2, "replacement\n", 64)
    assert selected.read_bytes() == b"foxforge-v1 1"
    pending = root / f"foxforge-{suffix}.pending"
    pending.write_bytes(b"another writer")
    action("--stage", 3, "newer\n", 64)
    assert pending.read_bytes() == b"another writer"


with tempfile.TemporaryDirectory() as temporary:
    root = Path(temporary).resolve()
    environment = {"PATH": str(root), "HOME": str(root), "FOX_PRIVATE": "demo-private"}
    check(["--live", "win-devices", "--expect", "1"], code=64)
    for query, (argv, body, count) in cases.items():
        extra = ["--snapshot", "5"] if query == "arch-rollback" else []
        client(argv, body)
        cmd = ["--live", query, "--expect", str(count), *extra]
        report = check(cmd, "demo-private", rows=count, incomplete=False)
        if query == "win-services":
            assert report["inactive"] == 1
        if query not in ("mac-signature", "arch-rollback"):
            replay = offline(query, body, 0, count)
            for field in ("rows", "failed", "unknown", "inactive", "version"):
                assert replay[field] == report[field]
            offline(query, body, 2, count + 1, incomplete=True)
        else:
            check(["--live", query, "--expect", "2", *extra], code=2, incomplete=True)
        client(argv, body, "sys.stderr.write('demo-private'); sys.exit(1)")
        check(cmd, code=64)

    offline("win-devices", "Degraded\n", 1, failed=1)
    offline("win-devices", "Unknown\n", 2, unknown=1)
    offline("win-services", "StopPending\n", 2)
    offline("win-build", "1\n2\n", 64)
    offline("mac-keychains", "demo-private\n", 64)
    offline("mac-version", "15.x\n", 64)
    offline("mac-signature", "", 64)
    offline("arch-packages", "demo-private: 7 total files, 1 missing files\n", 1)
    offline("arch-snapshots", "1\n1\n", 64)
    offline("wayland-outputs", display.split("\n", 1)[1], 2)
    offline("debian-packages", "half-installed\n", 1)
    offline("debian-packages", "unpacked\n", 2)
    offline("debian-repos", policy.split("Pinned")[0], 64)
    offline("debian-vms", "1\n1\n", 64)
    offline("rhel-images", image.replace("*", " "), 2)
    offline("rhel-policy", "Permissive\n", 1)
    offline("freebsd-jails", "0\n", 64)
    offline("freebsd-pf", "Status: Disabled\n", 1)
    offline("freebsd-pools", "FAULTED\n", 1, 2, incomplete=True, failed=1)
    offline("nix-store", nix * 2, 64)
    offline("nix-caches", "http://demo-private.example\n", 2)
    offline("nix-eval", "demo-private\n", 64)
    offline("minix-runtime", "MINIX3 runtime=ok pipe=failed\n", 1)
    offline("freebsd-pools", "ONLINE", 64)
    offline("win-services", "Running\n" * 100001, 64)
    offline("win-services", "demo-private\0\n", 64)
    offline("win-services", "", 2)
    check(["--live", "arch-rollback", "--expect", "1", "--snapshot", "5..1"], code=64)
    check(["--live", "nix-eval", "--expect", "1", "--expr", "demo-private"], code=64)
    client(["getenforce"], "Enforcing\n", "sys.stderr.write('demo-private')")
    check(["--live", "rhel-policy", "--expect", "1"], code=64)
    client(["getenforce"], "Enforcing\n", "import time; time.sleep(20)")
    check(["--live", "rhel-policy", "--expect", "1", "--timeout", "1"], code=64)

    # Run the actual POSIX probe, including its request/reply pipes.
    script("uname", '#!/bin/sh\ncase "$1" in -s) echo Minix;; -r) echo 3.3.0;; *) exit 1;; esac\n')
    script("foxforge-minix-probe", Path("adapters/platform/minix-probe.sh").read_text())
    check(["--live", "minix-runtime", "--expect", "1"], version=3)
    script("uname", "#!/bin/sh\necho Other\n")
    check(["--live", "minix-runtime", "--expect", "1"], code=64)
    # Optional compiler coverage uses simulated uname and real disposable child IPC.
    if compiler := shutil.which("cc"):
        stub = root / "synthetic.c"
        stub.write_text("""#include <sys/utsname.h>
#include <string.h>
int synthetic_os(struct utsname *os) {
    strcpy(os->sysname, "Minix");
    strcpy(os->release, "3.3.0");
    return 0;
}
""")
        subprocess.run([compiler, "-std=c99", "-Wall", "-Wextra", "-Werror", "-Duname=synthetic_os",
                        "adapters/platform/minix-probe.c", stub, "-o", root / "foxforge-minix-probe"],
                       check=True, timeout=20)
        check(["--live", "minix-runtime", "--expect", "1"], version=3)
    for query, fmt in (("mac-version", "macos"), ("nix-store", "nix")):
        _, body, _ = cases[query]
        baseline = subprocess.run([core, "inventory", fmt, "--expect", "1"], env=environment,
                                  input=body.encode(), capture_output=True, check=True, timeout=5)
        legacy = json.loads(baseline.stdout)
        replay = offline(query, body, 0)
        assert legacy["rows"] == replay["rows"] and legacy["decision"] == replay["decision"]
    packages("arch-package", "pkg.tar")
    packages("debian-package", "deb")
print("Native platform contracts, MINIX IPC and isolated package rollback passed")
