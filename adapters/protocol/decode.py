"""Bounded vendor formats only. The Rust caller validates cardinality and owns reports."""
import base64
from datetime import datetime
import json
import re
import sys
from xml.etree import ElementTree as ET


def require(test):
    if not test:
        raise ValueError


def unique(pairs):
    obj = dict(pairs)
    require(len(obj) == len(pairs))
    return obj


def invalid(_):
    raise ValueError


decoder = json.JSONDecoder(object_pairs_hook=unique, parse_constant=invalid)


def links(raw):
    devices = decoder.decode(raw)
    require(type(devices) is list and devices)
    seen = set()
    tunnels = up = 0
    for item in devices:
        index = item["ifindex"]
        require(type(index) is int and index > 0 and index not in seen)
        seen.add(index)
        flags = item["flags"]
        require(type(flags) is list and all(isinstance(flag, str) for flag in flags))
        if "LOOPBACK" not in flags and "UP" in flags and "LOWER_UP" in flags:
            up += 1
        kind = item.get("linkinfo", {}).get("info_kind")
        if kind in {"wireguard", "tun", "gre", "gretap", "ipip", "ip6tnl", "sit",
                    "ip6gre", "ip6gretap", "vxlan", "geneve", "vti", "vti6"}:
            tunnels += 1
    return len(devices), up, tunnels


def routes(raw):
    entries = decoder.decode(raw)
    require(type(entries) is list)
    defaults = 0
    for route in entries:
        require(isinstance(route["dst"], str) and route["dst"])
        if (route["dst"] == "default" and route.get("type", "unicast") == "unicast"
                and "linkdown" not in route.get("flags", [])
                and (route.get("dev") or route.get("nexthops"))):
            defaults += 1
    return len(entries), defaults


def clock(raw):
    # IOS "show clock" with English weekday/month and optional validity marker.
    stamp = re.fullmatch(
        r"([*.]?)([0-9]{1,2}:[0-9]{2}:[0-9]{2})(?:\.[0-9]{1,6})? "
        r"[A-Za-z0-9+:-]{1,16} ([A-Z][a-z]{2}) ([A-Z][a-z]{2} +[0-9]{1,2} [0-9]{4})",
        raw.strip())
    require(stamp)
    parsed = datetime.strptime(stamp[2] + " " + stamp[4], "%H:%M:%S %b %d %Y")
    require(parsed.strftime("%a") == stamp[3])
    return [int(bool(stamp[1]))]


nc = "{urn:ietf:params:xml:ns:netconf:base:1.0}"


def welcome(raw):
    require("<!" not in raw)
    text, tail = raw.split("]]>]]>")
    require(not tail.strip())
    hello = ET.fromstring(text.strip())
    require(hello.tag == nc + "hello")
    require(any(cap.text == "urn:ietf:params:netconf:base:1.0"
                for cap in hello.findall(nc + "capabilities/" + nc + "capability")))
    require(re.fullmatch("[1-9][0-9]*", hello.findtext(nc + "session-id", "")))
    return [1]


def netconf(raw):
    # Only NETCONF 1.0 with end-of-message delimiters. Parse Unicode rather
    # than allowing an encoding declaration to reinterpret the byte stream.
    require("<!" not in raw)
    hello, reply, close, tail = raw.split("]]>]]>")
    require(not tail.strip())
    welcome(hello + "]]>]]>")
    reply, close = (ET.fromstring(text.strip()) for text in (reply, close))
    iface = "{urn:ietf:params:xml:ns:yang:ietf-interfaces}"
    for node, number, tag in [(reply, "1", "data"), (close, "2", "ok")]:
        require(node.tag == nc + "rpc-reply" and node.get("message-id") == number)
        require(len(node) == 1 and node[0].tag == nc + tag)
        require(node.find(".//" + nc + "rpc-error") is None)
    data = reply[0]
    require(len(data) == 1 and data[0].tag == iface + "interfaces" and len(data[0]) > 0)
    names = set()
    up = unknown = 0
    for entry in data[0]:
        require(entry.tag == iface + "interface" and len(entry) == 2)
        name = entry.findtext(iface + "name")
        require(name and name not in names)
        names.add(name)
        state = entry.findtext(iface + "oper-status")
        require(state in {"up", "down", "testing", "unknown", "dormant",
                          "not-present", "lower-layer-down"})
        up += state == "up"
        unknown += state in {"testing", "unknown"}
    return len(names), up, unknown


def gnmi(raw):
    # One bounded gNMI Subscribe(ONCE) stream in gNMIc protojson format.
    samples = 0
    synced = False
    remaining = raw.strip()
    while remaining:
        require(not synced)
        message, end = decoder.raw_decode(remaining)
        remaining = remaining[end:].lstrip()
        if set(message) == {"syncResponse"} and message["syncResponse"] is True:
            synced = True
            continue
        require(set(message) == {"update"})
        event = message["update"]
        require(not event.get("delete") and len(event["update"]) == 1)
        received = event["timestamp"]
        require(isinstance(received, str) and re.fullmatch("[1-9][0-9]{0,18}", received))
        update = event["update"][0]
        path = event.get("prefix", {}).get("elem", []) + update.get("path", {}).get("elem", [])
        require(path == [{"name": s} for s in ("system", "state", "boot-time")])
        val = update["val"]
        if set(val) == {"uintVal"}:
            boot = val["uintVal"]
        else:
            require(set(val) == {"jsonIetfVal"})
            boot = decoder.decode(base64.b64decode(val["jsonIetfVal"], validate=True).decode())
        require(isinstance(boot, str) and re.fullmatch("[1-9][0-9]{0,18}", boot))
        require(int(boot) <= int(received) < 2**63)
        samples += 1
        require(samples == 1)
    require(samples or synced)
    return [samples]


try:
    parse = {"links": links, "routes": routes, "clock": clock,
             "netconf": netconf, "hello": welcome, "gnmi": gnmi}[sys.argv[1]]
    print(*parse(sys.stdin.buffer.read().decode("utf-8")))
except Exception:
    sys.exit(64)
