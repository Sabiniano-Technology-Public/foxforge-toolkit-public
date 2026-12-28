"""Fictional stdin only. Never inspect the machine running these tests."""
import json
import subprocess
import sys

endpoint, core = sys.argv[1:]
marker = b"private-identifier"


def run(args, data, code=0):
    result = subprocess.run([endpoint, *args], input=data, capture_output=True, timeout=10)
    assert result.returncode == code, (args, result.returncode)
    assert marker not in result.stdout + result.stderr
    if code == 64:
        assert result.stderr and not result.stdout
    else:
        assert not result.stderr
    return result.stdout


def check(kind, data, expected, code=0):
    args = ["--stdin", kind]
    report = json.loads(run(args, data, code))
    assert report == dict(schema="foxforge.endpoint.v1", source=kind, authorized=False,
                          metrics=expected, decision="hold" if code == 2 else "review_required")
    if kind in ("meminfo", "linux"):
        fields = run(args + ["--projection"], data)
        result = subprocess.run([core, "inventory", kind], input=fields, capture_output=True,
                                timeout=10, check=True)
        assert json.loads(result.stdout)["metrics"] == expected


memory = b"MemTotal:  1024 kB\nMemFree: 19 kB\nMemAvailable: 255 kB\nPrivate: " + marker
check("meminfo", memory, dict(available_percent=24))
check("meminfo", memory.replace(b"255", b"0"), dict(available_percent=0))
check("meminfo", b"MemTotal: 18446744073709551615 kB\nMemAvailable: 18446744073709551615 kB",
      dict(available_percent=100))
release = b"# fictional\r\nNAME=" + marker + b"\r\nID='debian'\r\nVERSION_ID=\"13.0\"\r\n"
check("linux", release, dict(family="debian", major=13))
check("linux", b"ID=arch\nBUILD_ID=rolling", dict(family="arch", major=None))
check("linux", b"ID=nixos\nVERSION_ID=26.05\n", dict(family="nixos", major=26))
check("tpm", b"1", dict(major=1))
check("tpm", b"2\n", dict(major=2))
check("tpm", b"2\r\n", dict(major=2))
run(["--stdin", "tpm", "--projection"], b"2\n", 64)

package = (b"Package: " + marker + b"\nArchitecture: amd64\nStatus: install ok installed\n"
           b"Description: example\n Status: unused description continuation\n\n")
other = package.replace(b"amd64", b"arm64").replace(b"install ok installed", b"hold ok installed")
counts = dict(rows=2, installed=2, partial=0, reinstall_required=0, selection_held=1)
check("dpkg", package + other, counts)
for state in (b"unpacked", b"half-installed", b"half-configured", b"triggers-awaited", b"triggers-pending"):
    check("dpkg", package + other.replace(b"installed", state),
          dict(counts, installed=1, partial=1), 2)
check("dpkg", package.replace(b" ok ", b" reinstreq ") + other,
      dict(counts, reinstall_required=1), 2)
check("dpkg", package.replace(b"install ok installed", b"deinstall ok config-files") + other,
      dict(counts, installed=1))

for kind, bad_inputs in {
    "tpm": [b"0", b"3", b"02", b"2.0", b" 1", b"2\n\n", b"2\n1", marker, b"2\0"],
    "linux": [b"ID=bad", b"ID=debian", release + b"ID=arch", release.replace(b"13.0", b"$(x)"),
              b"ID=arch\n" + b"#" * 65536, b"ID=arch\x00", b"ID=arch\xff"],
    "meminfo": [memory + b"\nMemTotal: 1 kB", memory.replace(b"255", b"1025"),
                memory.replace(b"kB", b"MB"), b"MemTotal: 10 kB", b"MemTotal: 0 kB\nMemAvailable: 0 kB"],
    "dpkg": [package + package, package.replace(b" ok ", b" unknown "),
             package.replace(b"Architecture:", b"system:"), package.replace(b"installed", b"bad"),
             package.replace(b"Description:", b"status:"), package + b"Package: incomplete",
             package.replace(b"Description:", b" invalid continuation"), b"a" * 65537],
}.items():
    for raw in bad_inputs + [b""]:
        run(["--stdin", kind], raw, 64)
for args in ([], ["linux"], ["--stdin"], ["--stdin", "dpkg", "--projection"],
             ["--stdin", "linux", "--extra"], ["--stdin", "/tmp/private-identifier"]):
    run(args, release, 64)
print("Endpoint fixture projections, core parity, dpkg states, TPM versions and privacy checks passed")
