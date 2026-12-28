"""Private lab lifecycle. Native clients receive only fixed arguments and temporary paths."""
import hashlib
import io
import json
from pathlib import Path
import subprocess
import sys
import tarfile
import tempfile

binary = Path(sys.argv[1]).resolve()
sample = b"FoxForge disposable observation\n"
providers = {
    "sign": ["codesign"],
    "vm": ["virsh"],
    "repo": ["dpkg-deb", "sha256sum"],
    "image": ["tar", "sha256sum"],
    "policy": ["checkmodule"],
    "freebsd": ["jail", "pfctl", "zpool"],
    "cache": ["nix"],
}
client = r'''
import hashlib
import json
import os
from pathlib import Path
import sys
import tarfile
import xml.etree.ElementTree as ET

cmd = Path(sys.argv[0]).name
args = sys.argv[1:]
root = Path.cwd()
assert root.name == "foxforge-lab" and Path(os.environ["HOME"]) == root
assert os.environ["TMPDIR"] == str(root)
assert "FOX_PRIVATE" not in os.environ and not sys.stdin.read()
sample = Path("sample.txt")
with open("trace", "a") as out:
    print(cmd, file=out)
if cmd == "codesign":
    assert sample.read_bytes() == b"FoxForge disposable observation\n"
    if args[0] == "--sign":
        assert args == ["--sign", "-", "--identifier", "org.example.foxforge.lab",
                        "--timestamp=none", "sample.txt"]
        Path("signed").touch()
    else:
        assert args == ["--verify", "--strict", "sample.txt"] and Path("signed").is_file()
elif cmd == "virsh":
    assert args == ["--connect", "test:///default",
                    "define domain.xml; domstate foxforge-lab; undefine foxforge-lab"]
    domain = ET.parse("domain.xml").getroot()
    assert domain.attrib == {"type": "test"} and domain.findtext("name") == "foxforge-lab"
    assert domain.find("devices") is None
    print("Domain 'foxforge-lab' defined from domain.xml")
    print("shut off")
    print("Domain 'foxforge-lab' has been undefined")
elif cmd == "dpkg-deb":
    archive = Path("foxforge-lab_1_all.deb")
    if args[0] == "--build":
        assert args == ["--build", "--root-owner-group", "root", archive.name]
        assert [p.name for p in Path("root/DEBIAN").iterdir()] == ["control"]
        assert Path("root/usr/share/doc/foxforge-lab/sample.txt").read_bytes()
        archive.write_bytes(b"!<arch>\nsynthetic payload\n")
    else:
        assert args == ["--field", archive.name, "Package"] and archive.is_file()
        print("foxforge-lab")
elif cmd == "sha256sum":
    assert len(args) == 1 and not Path(args[0]).is_absolute() and ".." not in args[0]
    print(hashlib.sha256(Path(args[0]).read_bytes()).hexdigest() + "  " + args[0])
elif cmd == "tar":
    if "--create" in args:
        assert args == ["--format=ustar", "--create", "--file=layer.tar", "--owner=65534",
                        "--group=65534", "--numeric-owner", "--mtime=@1", "sample.txt"]
        with tarfile.open("layer.tar", "w", format=tarfile.USTAR_FORMAT) as tar:
            item = tar.gettarinfo("sample.txt")
            item.uid = item.gid = 65534
            item.mtime = 1
            with sample.open("rb") as contents:
                tar.addfile(item, contents)
    else:
        assert args == ["--list", "--file=layer.tar"]
        with tarfile.open("layer.tar") as tar:
            print(*tar.getnames())
elif cmd == "checkmodule":
    assert args == ["-M", "-m", "-o", "foxforge_lab.mod", "foxforge_lab.te"]
    assert "type foxforge_lab_t;" in Path("foxforge_lab.te").read_text()
    Path("foxforge_lab.mod").write_bytes(b"fixture module")
elif cmd == "jail":
    assert args == ["-f", "jail.conf", "-e", "|"]
    cfg = Path("jail.conf").read_text()
    assert "ip4 = disable" in cfg and "ip6 = disable" in cfg
    print(cfg)
elif cmd == "pfctl":
    assert args == ["-n", "-f", "pf.conf"] and Path("pf.conf").read_text() == "block all\n"
elif cmd == "zpool":
    vdev = root / "vdev"
    assert args == ["create", "-n", "-m", "none", "foxforge-lab", str(vdev)]
    assert vdev.stat().st_size == 128 * 1024 * 1024
    print("would create 'foxforge-lab' with", vdev)
elif cmd == "nix":
    store = root / "store"
    cache = root / "cache"
    assert args[:5] == ["--offline", "--extra-experimental-features", "nix-command",
                        "--store", str(store)]
    assert os.environ["NIX_CONF_DIR"] == str(root)
    identifier = "1" * 32
    path = "/nix/store/" + identifier + "-sample.txt"
    data = store / path.lstrip("/")
    if args[5] == "store":
        assert args[5:] == ["store", "add", "sample.txt"]
        data.parent.mkdir(parents=True)
        data.write_bytes(sample.read_bytes())
        print(path)
    else:
        assert args[5:] == ["copy", "--to", "file://" + str(cache), path]
        (cache / "nar").mkdir()
        (cache / "nix-cache-info").write_text("StoreDir: /nix/store\n")
        (cache / (identifier + ".narinfo")).write_text("StorePath: " + path + "\nURL: nar/fixture.nar\n")
        (cache / "nar/fixture.nar").write_bytes(data.read_bytes())
else:
    raise AssertionError()
'''


def install(tool, source):
    path = clients / tool
    path.write_text(f"#!{sys.executable} -I\n" + source)
    path.chmod(0o700)


def lab(action, parent, expected=0):
    result = subprocess.run([binary, action, parent], input=b"demo-private", capture_output=True,
                            env={"PATH": str(clients), "FOX_PRIVATE": "demo-private"}, timeout=10)
    assert result.returncode == expected, (action, parent.name, result.returncode, result.stdout)
    assert b"demo-private" not in result.stdout + result.stderr
    if expected == 64:
        assert not result.stdout and result.stderr
        return
    assert not result.stderr
    assert json.loads(result.stdout) == {
        "schema": "foxforge.lab.v1", "action": action, "authorized": False,
        "decision": {0: "review_required", 1: "blocked", 2: "hold"}[expected]
    }
    return parent / "foxforge-lab"


def verify_image(path):
    def blob(descriptor):
        algo, digest = descriptor["digest"].split(":")
        data = (path / "blobs" / algo / digest).read_bytes()
        assert algo == "sha256" and len(data) == descriptor["size"]
        assert hashlib.sha256(data).hexdigest() == digest
        return data
    assert json.loads((path / "oci-layout").read_text()) == {"imageLayoutVersion": "1.0.0"}
    index = json.loads((path / "index.json").read_text())
    manifest = json.loads(blob(index["manifests"][0]))
    config = json.loads(blob(manifest["config"]))
    layer = manifest["layers"][0]
    assert config["config"]["User"] == "65534:65534"
    assert config["rootfs"]["diff_ids"] == [layer["digest"]]
    with tarfile.open(fileobj=io.BytesIO(blob(layer))) as archive:
        assert archive.getnames() == ["sample.txt"]
        assert archive.getmember("sample.txt").uid == 65534
        assert archive.extractfile("sample.txt").read() == sample


with tempfile.TemporaryDirectory() as temp:
    root = Path(temp).resolve()
    clients = root / "bin"
    clients.mkdir()
    for action, tools in providers.items():
        parent = root / action
        parent.mkdir()
        for tool in tools:
            install(tool, client)
        path = lab(action, parent)
        assert path.stat().st_mode & 0o077 == 0
        trace = (path / "trace").read_text().splitlines()
        assert set(trace) == set(tools)
        if action == "sign":
            assert trace == ["codesign", "codesign"]
        elif action == "image":
            verify_image(path)
        elif action == "repo":
            package = (path / "foxforge-lab_1_all.deb").read_bytes()
            index = (path / "Packages").read_bytes()
            assert hashlib.sha256(package).hexdigest().encode() in index
            assert hashlib.sha256(index).hexdigest() in (path / "Release").read_text()
        elif action == "cache":
            assert (path / "cache/nar/fixture.nar").read_bytes() == sample
        elif action == "freebsd":
            assert trace == ["jail", "pfctl", "zpool"]
        lab(action, parent, 64)
        install(tools[0], "import sys; print('demo-private'); sys.exit(1)")
        failed = root / (action + "-failure")
        failed.mkdir()
        lab(action, failed, 1)
        (clients / tools[0]).unlink()
        missing = root / (action + "-missing")
        missing.mkdir()
        lab(action, missing, 2)
    incomplete = root / "incomplete"
    incomplete.mkdir()
    install("virsh", "print('shut off')")
    lab("vm", incomplete, 2)
    link = root / "link"
    link.symlink_to(incomplete)
    lab("vm", link, 64)
    lab("install", root, 64)
    lab("vm", Path("relative"), 64)
print("Isolated lab lifecycles, OCI descriptors, package indexes and failure paths passed")

# Exercise actual local Linux artifact builders. Never install, import, run or publish.
with tempfile.TemporaryDirectory() as temp:
    root = Path(temp).resolve()
    for action in ("repo","image"):
        dest = root/action
        dest.mkdir()
        subprocess.run([binary, action, dest], check=True, capture_output=True,
                       timeout=45, env={"PATH":"/usr/bin:/bin"})
        path = dest/"foxforge-lab"
        if action == "image":
            verify_image(path)
        else:
            package = path/"foxforge-lab_1_all.deb"
            payload = subprocess.check_output(["/usr/bin/dpkg-deb","--fsys-tarfile",package],
                                              timeout=10, env={"PATH":"/usr/bin:/bin"})
            with tarfile.open(fileobj=io.BytesIO(payload)) as archive:
                regular = [item for item in archive if item.isfile()]
                assert len(regular) == 1 and regular[0].name.endswith("/foxforge-lab/sample.txt")
                assert archive.extractfile(regular[0]).read() == sample
            assert hashlib.sha256(package.read_bytes()).hexdigest() in (path/"Packages").read_text()
print("Real local Debian package and OCI archive contents verified")
