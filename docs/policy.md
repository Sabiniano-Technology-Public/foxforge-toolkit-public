# Check a handoff policy offline

Check whether a handoff names the expected secret references, stays within the team's review roles and records enough distinct votes. FoxForge reads one TSV from standard input. It reports counts without echoing aliases, identities, requests or change IDs.

```sh
cargo build --offline --locked
cli=./target/debug/foxforge
"$cli" policy refs   < examples/policy/refs.tsv
"$cli" policy access < examples/policy/access.tsv
"$cli" policy quorum < examples/policy/quorum.tsv
```

Use tabs between fields and one line per record, with LF or CRLF endings. The file limit is 64 KiB and the line limit is 256 bytes. Counts use decimal integers from 1 through 256 without leading zeros, except where noted. Labels start with a lowercase ASCII letter, use only lowercase letters, digits and internal hyphens, and contain at most 24 characters.

## Managed references

The first line contains `foxrefs-v1` and the expected number of references (1–5). Each subsequent line contains a unique purpose and unique handle. Use `network-read`, `directory-read`, `cloud-read`, `archive-read` or `audit-read`.

| Handle shape | Example |
| --- | --- |
| OS keyring | `keyring://workstation/monitor` |
| OpenBao | `openbao://lab/monitor#read` |
| KMS | `kms://sandbox/alias/archive` |
| AWS or Azure secret manager | `awssecrets://lab/audit` or `azurekv://lab/audit` |
| Hardware profile | `tpm://device/audit` |

These are FoxForge aliases. Each variable segment must be a label. The parser checks structure and duplicate use only. It cannot tell whether a value disguised as a label is sensitive. Supply fictional or sanitized aliases only. Never supply a secret, account name, access token, key or recovery share. No handle is resolved. Check existence, permissions and rotation separately with the owner.

## Access requests

The first line contains `foxaccess-v1` and the number of requests. Each following line contains role, action and resource as three labels. The offline example policy accepts exactly these combinations for review.

| Role | Action | Resource |
| --- | --- | --- |
| analyst | read | summary |
| reviewer | read | summary or evidence |
| reviewer | export | summary |
| auditor | read | audit |

Any other well-formed combination blocks the report. Duplicate requests are invalid. The role is a claim in the input. FoxForge cannot authenticate the requester or grant access.

## Public review votes

The first line contains `foxquorum-v1`, a change alias, member count, approval threshold and expected vote count. Both the threshold and expected votes must fit the roster. Zero expected votes is permitted and leaves the decision on hold.

1. List the complete roster first, one `member` and reviewer alias per row.
2. For each ballot, provide `vote`, the same change alias, the reviewer alias and one of `approve`, `reject` or `abstain`. Use each voter at most once.
3. Use `change-001` through `change-999` and `reviewer-001` through `reviewer-999`. Assign distinct aliases at the source. A rejection blocks the report even after the approval threshold is reached.

The fictional example has three members, two expected votes and two approvals. A reviewer must independently verify the roster, threshold, revision and votes against the trusted system of record. This is a count of declared votes. It performs no signature verification, key management or signing.

## Read the outcome

Exit 0 requests human review. Exit 1 blocks a denied request or rejected vote. Exit 2 holds missing rows or insufficient approvals. Exit 64 rejects invalid input, including extra rows, nonmembers, duplicate votes and change mismatches. Every report sets `authorized` to false. Keep real inputs and reports outside Git.
