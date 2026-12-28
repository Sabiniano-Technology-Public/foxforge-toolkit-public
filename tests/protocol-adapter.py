"""POSIX contract. No provider credentials, device, external call or route changes."""
import json
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory

binary = Path(sys.argv[1]).resolve(strict=True)
core = binary.with_name("foxforge")
host = "private-marker.example.invalid"
ssh = ["ssh", "-F", "none", "-T", "-oBatchMode=yes", "-oStrictHostKeyChecking=yes",
       "-oUpdateHostKeys=no", "-oPreferredAuthentications=publickey",
       "-oClearAllForwardings=yes", "-oConnectTimeout=5"]
wsman = ("$ErrorActionPreference='Stop'; "
         "$r=Test-WSMan -ComputerName $env:FOXFORGE_APPROVED_HOST "
         "-Port 5986 -UseSSL -Authentication Kerberos; "
         "if (!$r.ProtocolVersion) { exit 1 }; 'identified'")
nc = "urn:ietf:params:xml:ns:netconf:base:1.0"
iface = "urn:ietf:params:xml:ns:yang:ietf-interfaces"
hello = (f'<hello xmlns="{nc}"><capabilities>'
         '<capability>urn:ietf:params:netconf:base:1.0</capability>'
         '</capabilities>')
request = (hello + '</hello>]]>]]>'
           f'<rpc xmlns="{nc}" message-id="1"><get><filter type="subtree">'
           f'<interfaces xmlns="{iface}"><interface><name/><oper-status/>'
           '</interface></interfaces></filter></get></rpc>]]>]]>'
           f'<rpc xmlns="{nc}" message-id="2"><close-session/></rpc>]]>]]>')
reply = (hello + '<session-id>91</session-id></hello>]]>]]>'
         f'<rpc-reply xmlns="{nc}" message-id="1"><data>'
         f'<interfaces xmlns="{iface}"><interface><name>private-marker</name>'
         '<oper-status>up</oper-status></interface></interfaces></data></rpc-reply>]]>]]>'
         f'<rpc-reply xmlns="{nc}" message-id="2"><ok/></rpc-reply>]]>]]>')
event = json.dumps({"update": {
    "timestamp": "1600000000000000000",
    "prefix": {"target": host, "elem": [{"name": "system"}, {"name": "state"}]},
    "update": [{"path": {"elem": [{"name": "boot-time"}]}, "val": {"uintVal": "1234"}}],
}})
sync = '{"syncResponse":true}\n'
links = json.dumps([
    {"ifindex": 1, "flags": ["LOOPBACK", "UP", "LOWER_UP"]},
    {"ifindex": 2, "ifname": "private-marker", "flags": ["UP", "LOWER_UP"],
     "linkinfo": {"info_kind": "wireguard"}},
])
routes = '[{"dst":"default","dev":"private-marker"},{"dst":"10.0.0.0/8"}]'
ip_reads = [["ip", "-j", "-d", "link", "show"],
            ["ip", "-j", "-4", "route", "show", "table", "main"],
            ["ip", "-j", "-6", "route", "show", "table", "main"]]
clients = {
    "ssh": ssh + [host, "show clock"],
    "netconf": ssh + ["-p", "830", "-s", host, "netconf"],
    "gnmi": ["gnmic", "--config", ".foxforge/gnmi.json", "--address", host + ":57400",
             "--tls-ca", ".foxforge/ca.pem", "--tls-cert", ".foxforge/client.pem",
             "--tls-key", ".foxforge/client.key", "--format", "protojson",
             "--encoding", "json_ietf", "subscribe", "--mode", "once", "--path",
             "/system/state/boot-time"],
    "snmp": ["snmpget", "-v3", "-l", "authPriv", "-a", "SHA-256", "-x", "AES", "-Oqvt",
             "-r", "0", "-t", "5", host, ".1.3.6.1.2.1.1.3.0"],
    "ldap": ["ldapsearch", "-LLL", "-Q", "-Y", "GSSAPI", "-N", "-o", "tls_reqcert=demand",
             "-o", "tls_reqsan=demand", "-H", "ldaps://" + host, "-s", "base", "-b", "",
             "(objectClass=*)", "supportedLDAPVersion"],
    "smb": ["smbclient", f"//{host}/NETLOGON", "--use-kerberos=required",
            "--client-protection=encrypt", "--option=client min protocol=SMB3", "-N", "-c", "quit"],
    "winrm": ["pwsh", "-NoLogo", "-NoProfile", "-NonInteractive", "-Command", wsman],
    "kerberos": ["klist", "-s"],
}
shim = r"""
import json, os, sys
from pathlib import Path
home = Path(os.environ["HOME"])
assert home == Path.cwd()
assert not {"FAKE_SECRET", "GNMIC_SKIP_VERIFY", "PYTHONPATH", "LDAPTLS_REQCERT"} & os.environ.keys()
tool = Path(sys.argv[0]).name
assert ("KRB5CCNAME" in os.environ) == (tool in {"ldapsearch", "smbclient", "klist"})
assert ("SSH_AUTH_SOCK" in os.environ) == (tool == "ssh")
assert ("FOXFORGE_APPROVED_HOST" in os.environ) == (tool == "pwsh")
called = home / "called"
index = len(called.read_text().splitlines()) if called.exists() else 0
response, status, warning = json.loads((home / "outputs").read_text())[index]
if tool == "ssh" and sys.argv[-1] == "netconf":
    greeting, delimiter, response = response.partition("]]>]]>")
    sys.stdout.write(greeting + delimiter)
    sys.stdout.flush()
with called.open("a") as f:
    print(json.dumps([[tool, *sys.argv[1:]], sys.stdin.read()]), file=f)
sys.stdout.write(response)
if warning:
    print("private-marker", file=sys.stderr)
sys.exit(status)
"""


def check(args, status=64, steps=(), payload="private-marker"):
    called = home / "called"
    called.unlink(missing_ok=True)
    (home / "outputs").write_text(json.dumps([step[1:] for step in steps]))
    proc = subprocess.run([binary, *args.split()], cwd=home, env=env, timeout=15,
                          text=True, input=payload, capture_output=True)
    observed = [json.loads(line) for line in called.read_text().splitlines()] if called.exists() else []
    expected = []
    for cmd, response, _, _ in steps:
        sent = ""
        if cmd == clients["netconf"]:
            agreed = response.partition("]]>]]>")[0] == reply.partition("]]>]]>")[0]
            sent = request if agreed else hello + "</hello>]]>]]>"
        expected.append([cmd, sent])
    assert observed == expected, (args, len(observed), len(expected))
    assert proc.returncode == status, (args, proc.returncode, status)
    assert "private-marker" not in proc.stdout + proc.stderr
    if status == 64:
        assert not proc.stdout and proc.stderr
        return
    assert not proc.stderr
    body = json.loads(proc.stdout)
    assert body["schema"] == "foxforge.protocol.v1" and body["authorized"] is False
    assert body["decision"] == ["review_required", "blocked", "hold"][status]
    assert body["source"] == args.split()[1] and body["live"] == args.startswith("--live")
    return body["metrics"]


def client(name, data="", status=64, code=0, warning=False):
    args = "--local kerberos" if name == "kerberos" else f"--live {name} {host}"
    return check(args, status, [(clients[name], data, code, warning)])


def baseline(args, evidence, status):
    p = subprocess.run([core, "net", *args.split()], input=evidence, capture_output=True,
                       text=True, timeout=5)
    assert p.returncode == status and json.loads(p.stdout)["authorized"] is False


with TemporaryDirectory() as tmp:
    home = Path(tmp).resolve()
    env = {"PATH": str(home), "HOME": str(home), "FOXFORGE_APPROVED_HOST": host,
           "KRB5CCNAME": "fictional", "SSH_AUTH_SOCK": "fictional",
           "FAKE_SECRET": "private-marker", "GNMIC_SKIP_VERIFY": "true",
           "PYTHONPATH": "private-marker", "LDAPTLS_REQCERT": "never"}
    (home / "python3").symlink_to(sys.executable)
    check("--live ssh " + host)
    for name in {cmd[0] for cmd in clients.values()} | {"ip"}:
        exe = home / name
        exe.write_text(f"#!{sys.executable} -I\n" + shim)
        exe.chmod(0o700)
    for args in ("", "--live ssh", "--live snmp other.example.invalid",
                 "--live ssh " + host + " command", "--local smb", "--local sip 123",
                 "--live sip " + host, "--simulate sip unknown", "--simulate route 8.8.8.8"):
        check(args)
    for bad in ("-bad.invalid", "x..invalid", "x.invalid:22", "127.0.0.1", "x*y.invalid",
                "x.local.", "user@host.invalid", "a" * 64 + ".invalid", "host", "x;id.invalid"):
        env["FOXFORGE_APPROVED_HOST"] = bad
        check("--live ssh " + bad)
    del env["FOXFORGE_APPROVED_HOST"]
    check("--live ssh " + host)
    env["FOXFORGE_APPROVED_HOST"] = host
    assert client("kerberos", status=0)["cache_valid"]
    assert not client("kerberos", code=1, status=2)["cache_valid"]
    client("kerberos", code=2)
    assert client("snmp", "12345\n", 0)["uptime_ticks"] == 12345
    for bad in ("", "1 2", "4294967296", "private-marker", "0" * 65537):
        client("snmp", bad)
    client("snmp", "23\n", warning=True)
    client("snmp", "23\n", code=1)
    stamp = "14:10:03.000 UTC Mon Dec 28 2026\r\n"
    assert not client("ssh", stamp, 0)["clock_marked"]
    assert client("ssh", "*" + stamp, 2)["clock_marked"]
    client("ssh", "invalid\n" + stamp)
    assert client("netconf", reply, 0)["up"] == 1
    client("netconf", reply.replace(">up<", ">unknown<"), 2)
    for bad in (reply[:-1], reply.replace('id="1"', 'id="2"'), reply.replace("<ok/>", "<rpc-error/>"),
                "<!DOCTYPE x>" + reply, reply.replace("oper-status", "admin-status"),
                reply.replace("netconf:base:1.0</capability>", "netconf:base:1.1</capability>")):
        client("netconf", bad)
    profile = home / ".foxforge/gnmi.json"
    profile.parent.mkdir()
    profile.write_text('{"skip-verify":true}')
    check("--live gnmi " + host)
    profile.write_text("{}\n")
    assert client("gnmi", event + "\n" + sync, 0)["boot_samples"] == 1
    client("gnmi", event.replace('"uintVal": "1234"', '"jsonIetfVal":"IjEyMzQi"'), 0)
    client("gnmi", sync, 2)
    for bad in (event + event, event[:-1], sync + event, event.replace("boot-time", "other"),
                event + '{"error":{}}', event.replace('"1234"', '"-1"')):
        client("gnmi", bad)
    assert client("ldap", "dn:\nsupportedLDAPVersion: 3\n\n", 0)["ldap_v3"]
    client("ldap", "dn:\nsupportedLDAPVersion: 2\n\n", 2)
    client("ldap", "dn: private-marker\nsupportedLDAPVersion: 3\n")
    assert client("smb", status=0)["share_connected"]
    client("smb", code=1)
    client("smb", "warning\n")
    assert client("winrm", "identified\r\n", 0)["identified"]
    client("winrm", "private-marker\n")
    client("winrm", "identified\n", code=1)
    network = [(cmd, data, 0, False) for cmd, data in zip(ip_reads, [links, routes, "[]"])]
    assert check("--local network", 0, network) == {
        "interfaces": 2, "up": 1, "tunnels": 1, "ipv4_routes": 2, "ipv6_routes": 0,
        "default_v4": 1, "default_v6": 0}
    network[1] = (ip_reads[1], "[]", 0, False)
    check("--local network", 2, network)
    check("--local network", steps=[(ip_reads[0], "[]", 0, False)])

    route = "--simulate route 10.0.2.5"
    header = "prefix\tmetric\tpath\tstate\n"
    direct = "10.0.0.0/8\t1\tdirect\tup\n"
    specific = "10.0.2.0/24\t9\tvxlan\t"
    for state, code in (("up", 0), ("pending", 2), ("down", 1)):
        metrics = check(route, code, payload=header + direct + specific + state + "\n")
        assert metrics["prefix_bits"] == 24 and metrics["vxlan"] == (code == 0)
        baseline("path desk-1 vpn-1", "from\tto\tstate\ndesk-1\tvpn-1\t" + state + "\n", code)
    assert check(route, 0, payload=header + direct)["delivered"]
    check(route, 2, payload=header + direct + direct.replace("direct", "vxlan"))
    check(route, 1, payload=header + direct.replace("direct", "deny"))
    check(route, 1, payload=header + direct.replace("10.0.0.0/8", "192.168.0.0/16"))
    for bad in ("", direct.replace("/8", "/7"), direct.replace("0/8", "1/8"),
                direct.replace("direct", "private-marker"), direct * 513):
        check(route, payload=header + bad)
    details = check("--local sip", 0)
    assert details["established"] and details["terminated"]
    assert details["outbound_rtp"] == details["inbound_rtp"] == 5
    assert check("--simulate sip busy", 1)["response"] == 486
    assert not check("--simulate sip missing-ack", 2)["established"]
    assert check("--simulate sip one-way", 1)["inbound_rtp"] == 0
    baseline("rtcp 8000", "81c90007 00000000 00000001 " + "00000000 " * 5, 0)
    baseline("rtcp 8000", "80c90001 00000000", 2)
    baseline("rtcp 8000", "81c90007 00000000 00000001 ff000005 " + "00000000 " * 4, 1)

print("Protocol adapter passed isolated clients, loopback SIP/RTP, route and VXLAN checks")
