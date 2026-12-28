"""Check reconciliation and failure precedence with fictional ledgers."""
import json
import subprocess
import sys


def check(data, code, **expected):
    raw = data.encode() if isinstance(data, str) else data
    r = subprocess.run([sys.argv[1]], input=raw, capture_output=True, timeout=5)
    assert r.returncode == code, (code, r.returncode)
    assert b"private" not in r.stdout + r.stderr
    if code == 64:
        assert r.stderr and not r.stdout
        return
    assert not r.stderr
    report = json.loads(r.stdout)
    assert report["schema"] == "foxforge.ledger.v1"
    assert report["authorized"] is False
    assert report["decision"] == {0: "review_required", 1: "blocked", 2: "hold"}[code]
    assert expected.items() <= report.items()


head = "foxledger-v1\t100\t118\t3\n"
rows = "1\tcredit\t30\n2\tdebit\t10\n3\tfee\t2\n"
check((head+rows).replace("\n", "\r\n"), 0, rows=3, credits="30", debits="10",
      fees="2", missing=0, first_missing=None, overdraft_at=None, closing_difference="0")
check(head.replace("118", "117")+rows, 1, closing_difference="-1")
check(head.replace("118", "120")+rows, 1, closing_difference="2")
check(head, 2, missing=3, first_missing=1, closing_difference=None)
check(head+"1\tcredit\t18", 2, first_missing=2, missing=2)
check(head+"1\tcredit\t1\n3\tdebit\t500", 2, first_missing=2, overdraft_at=None)
check(head+"1\tdebit\t101\n3\tcredit\t119", 1, first_missing=2,
      overdraft_at=1, closing_difference=None)
check(head+"1\tdebit\t100\n2\tfee\t1\n3\tcredit\t119", 1, overdraft_at=2)
check("foxledger-v1\t0\t0\t0", 0, rows=0)
big = 2**128-1
check(f"foxledger-v1\t0\t{big}\t1\n1\tcredit\t{big}", 0, credits=str(big))
check(f"foxledger-v1\t{big}\t0\t1\n1\tcredit\t1", 64)
check(f"foxledger-v1\t0\t0\t2\n1\tcredit\t{big}\n2\tdebit\t{big}", 0)
check(f"foxledger-v1\t0\t0\t3\n1\tcredit\t{big}\n2\tdebit\t1\n3\tcredit\t1", 64)
for bad in ("1\tcredit\t1\n1\tcredit\t1", "2\tdebit\t2\n1\tfee\t2", "0\tfee\t1",
            "4\tcredit\t10", "1\tprivate\t2", "1\tcredit\t1\tprivate", "1\tdebit\t-1",
            "1\tfee\t1.0", "1\tfee\t+1", "1\tfee\t0", "1\tcredit\t01", "1\tfee\t1e2",
            f"1\tfee\t{big+1}"):
    check(head+bad, 64)
for bad in ("", "foxledger-v1\t0\t0\t4097", head+"\n", head.replace("v1", "v2"),
            b"\xff", head.ljust(65537)):
    check(bad, 64)
print("Ledger reconciliation passed")
