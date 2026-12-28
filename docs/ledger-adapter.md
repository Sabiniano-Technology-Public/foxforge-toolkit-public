# Reconcile a saved wallet balance

Use this optional Rust adapter to compare two balance snapshots against a saved sequence of credits, debits and fees. It supports one nonnegative balance, one asset and one base unit per file. It has no network, wallet, signing or transaction interface.

```sh
cargo build --offline --locked --features adapter-ledger --bin foxforge-ledger
printf 'foxledger-v1\t100\t118\t3\n1\tcredit\t30\n2\tdebit\t10\n3\tfee\t2\n' | ./target/debug/foxforge-ledger
```

The fictional balance starts at 100 units, receives 30, spends 10 and pays 2 in fees. The computed 118 matches the closing snapshot. The summary reports `"closing_difference":"0"` and requests review.

## Prepare a sanitized TSV

Use literal tabs in UTF-8 with LF or CRLF line endings. Keep names, addresses, account references, transaction hashes and credentials out of the file. Store scope and asset information separately. Use an independent statement for the expected count and retain the original sequence positions when removing identifiers.

| Line | Fields in order |
| --- | --- |
| First | `foxledger-v1`, opening balance, closing balance, expected movement count from 0 to 4096 |
| Each subsequent line | Sequence number starting at 1, `credit`, `debit` or `fee`, positive amount |

All numbers are unsigned base-10 integers with no extra leading zeros. Amounts and balances use checked 128-bit arithmetic. Count fees separately once. If the export already includes a fee in a debit, separate it before adding a fee row. File and line limits are 64 KiB and 128 bytes.

## Read the summary

- **0 review_required** means all expected positions arrived in order and the closing balance reconciles. An explicit count of zero permits an unchanged balance.
- **1 blocked** identifies an overdraft in the complete prefix or a mismatch in a complete statement. Inspect the first `overdraft_at` position or compare `closing_difference`, the supplied closing balance minus the computed balance. A negative value means the snapshot is lower.
- **2 hold** reports missing movement evidence. Recover the original export starting at `first_missing`. After the first gap the adapter stops inferring balances. A known earlier overdraft still blocks review.
- **64 invalid input** rejects duplicate, descending or out-of-range positions, malformed rows and arithmetic overflow. No report is issued.

Totals describe observed rows, even for incomplete exports. Amounts are decimal strings to preserve precision and the closing difference is null if reconciliation is impossible. Treat summaries as sensitive. The adapter cannot detect a renumbered omission, verify ownership, establish settlement or authorize a transfer.
