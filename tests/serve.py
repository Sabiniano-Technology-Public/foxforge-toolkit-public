"""Exercise the actual single-use viewer through its loopback socket."""
from contextlib import contextmanager
import re
import socket
import subprocess
import sys


cli = sys.argv[1]
bad = subprocess.run([cli, "serve", "extra"], capture_output=True, timeout=5)
assert bad.returncode == 64 and not bad.stdout
page = subprocess.check_output([cli, "workspace"], timeout=5).removesuffix(b"\n")


@contextmanager
def viewer():
    proc = subprocess.Popen([cli, "serve"], stdin=subprocess.DEVNULL,
                            stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    try:
        address = proc.stdout.readline()
        match = re.fullmatch(rb"http://127\.0\.0\.1:([0-9]+)/\n", address)
        assert match
        yield proc, ("127.0.0.1", int(match[1]))
    finally:
        if proc.poll() is None:
            proc.kill()
        proc.wait(timeout=5)


def request(addr, data):
    reply = bytearray()
    with socket.create_connection(addr, timeout=5) as stream:
        stream.sendall(data)
        while chunk := stream.recv(8192):
            reply.extend(chunk)
    return bytes(reply)


with viewer() as (proc, addr):
    host = f"hOsT: 127.0.0.1:{addr[1]}\r\n".encode()
    get = b"GET / HTTP/1.1\r\n"
    for malformed in (
        get, get + b"Host: external.invalid\r\n", get + host + host,
        get + host + b"Sec-Fetch-Site: cross-site\r\n",
        get + host + b"Sec-Fetch-Dest: iframe\r\n",
        get + host + b"Content-Length: 4\r\n",
        get + host + b"Transfer-Encoding: chunked\r\n",
        get + host + b"X: one\r\n two\r\n",
        b"POST / HTTP/1.1\r\n" + host,
        b"GET /?private-value HTTP/1.1\r\n" + host,
        b"GET /evidence.tsv HTTP/1.1\r\n" + host,
    ):
        bad = request(addr, malformed + b"\r\n")
        assert bad.startswith(b"HTTP/1.1 400 ") and bad.endswith(b"\r\n\r\n")
    assert request(addr, b"x" * 8192).startswith(b"HTTP/1.1 400 ")
    data = get + host + b"Sec-Fetch-Site: none\r\nSec-Fetch-Dest: document\r\n\r\n"
    headers, body = request(addr, data).split(b"\r\n\r\n", 1)
    assert headers.startswith(b"HTTP/1.1 200 ") and body == page
    assert f"Content-Length: {len(body)}".encode() in headers
    assert b"X-Frame-Options: DENY" in headers and b"frame-ancestors 'none'" in headers
    assert b"Cache-Control: no-store" in headers and b"Set-Cookie" not in headers
    out, err = proc.communicate(timeout=5)
    assert proc.returncode == 0 and not err and out == b"Workspace served. Listener closed.\n"

with viewer() as (proc, addr):
    for _ in range(16):
        assert request(addr, b"GET / HTTP/1.1\r\n\r\n").startswith(b"HTTP/1.1 400 ")
    out, err = proc.communicate(timeout=5)
    assert proc.returncode == 64 and not out and b"expired" in err

print("Single-use viewer, HTTP limits and shutdown passed")
