# Optional AWS and Azure VM counts and Entra account counts

Use the [offline inventory reader](inventory.md) for saved exports. To collect a new count with an existing provider session, build this separate Rust executable. The default build omits it.

```sh
cargo build --offline --locked --features adapter-cloud --bin foxforge-cloud
```

## Before a live read

Confirm the intended account, scope and expected VM or user count against an independent inventory. Use a trusted computer, trusted absolute PATH directories and a preauthenticated, read-only CLI profile. Review local profile settings, credential helpers and extensions before using them. The provider CLI handles authentication and may access full resource details, refresh tokens and maintain its own cache or logs. The adapter receives only the selected state column and, for Entra, pagination metadata on a normal read. It never prints provider diagnostics.

- **AWS** uses the active AWS CLI v2 profile and region. Limit access to [ec2:DescribeInstances](https://docs.aws.amazon.com/service-authorization/latest/reference/list_ec2.html) in the intended scope. The fixed [EC2 query](https://docs.aws.amazon.com/cli/latest/reference/ec2/describe-instances.html) keeps automatic pagination enabled. Include every returned instance state in the expected total, including stopped and recently terminated instances.
- **Azure** uses the active Azure CLI subscription and configured default resource group, if set. Without a group the query can cover the subscription. Use only read permissions in the intended scope. [VM listing with details](https://learn.microsoft.com/en-us/cli/azure/vm#az-vm-list) may need [VM and instance view reads](https://learn.microsoft.com/en-us/azure/role-based-access-control/permissions/compute) and reads of linked network resources. Stop if the available scope is unclear.
- **Entra** reads the active Azure CLI tenant through a fixed [Microsoft Graph v1.0 users query](https://learn.microsoft.com/en-us/graph/api/user-list?view=graph-rest-1.0) using [az rest](https://learn.microsoft.com/en-us/cli/azure/reference-index#az-rest). Use an existing authorized session with read access to [accountEnabled](https://learn.microsoft.com/en-us/graph/api/resources/user?view=graph-rest-1.0). The scope is the tenant's users, regardless of Azure resource group. The public Graph endpoint receives a GET with only `$select=accountEnabled` and `$top=999`. No names or account identifiers are requested.

## Run one explicit read

Each command contacts one provider. Replace the fictional expected counts with the approved inventory. Use the executable for your target if you build with a target triple.

```sh
./target/debug/foxforge-cloud --live aws --expect 3 --expect-active 2
./target/debug/foxforge-cloud --live azure --expect 8 --timeout 45
./target/debug/foxforge-cloud --live entra --expect 12 --expect-active 10
```

The order is fixed. Supply a positive total with `--expect` (up to 13,104 for Entra or 65,536 for VMs). Optionally specify `--expect-active` for a count of running VMs or enabled accounts, then `--timeout` for a 1–60 second deadline. The default is 30 seconds. No extra provider arguments, file paths, account names or secrets are accepted on the command line.

A valid observation produces the aggregate `foxforge.inventory.v1` JSON used by the offline reader. Exit 0 requests review. Exit 2 holds a count mismatch or unknown state. Both reports set `authorized` to false. Active and total counts cannot establish device identity or complete permissions. A restricted view can coincidentally match expectations. Check the account and scope separately. The adapter supplies no capture timestamp, so freshness is unchecked.

For Entra, the CLI [projection](https://jmespath.org/specification.html#map) preserves every Boolean and null status. A null counts as unknown. The adapter follows [Graph paging links](https://learn.microsoft.com/en-us/graph/paging) unchanged only for the same HTTPS host and v1.0 users path, projection, page size and a single bounded skip token. The adapter never prints links. The local Azure CLI process arguments can contain the continuation URL, so use an isolated account and protect process listings and logs.

All pages share one deadline. A Graph error, malformed continuation, repeated link, more than 16 pages or more than 65,536 bytes of combined CSV fails the whole read with exit 64. The byte cap can be reached before the maximum row count because false values use an extra byte. Empty intermediate pages are allowed. Empty directories are unsupported. For larger directories, use sanitized offline batches and reconcile totals independently. Changes between Graph pages can still produce an inconsistent view.

Exit 64 indicates invalid arguments or unavailable evidence. The adapter rejects empty, truncated (missing final newline), malformed or oversized output above 65,536 bytes. It also rejects nonzero provider status, any diagnostic output on stderr and timeouts, even if some rows look valid. Investigate using the provider CLI in a private terminal. Keep any diagnostic data out of bug reports.

## Isolation and tests

The adapter starts only `aws` or `az` with fixed arguments, closed stdin and a filtered environment. It searches absolute PATH entries only. Windows needs native .exe launchers. The tests use POSIX shims. Home and system paths are available alongside provider-specific profile, region and configuration selectors. AWS environment credentials, role overrides and AWS_DEFAULT_PROFILE stop the AWS read to avoid unintentional account fallback. Use AWS_PROFILE instead. The child disables EC2 metadata and ignores custom AWS service endpoint settings. Azure automatic extension installation and upgrades are disabled for the child. Sites requiring proxy overrides or custom endpoints should use saved projections.

Run this contract test with a local build. It replaces PATH and HOME with a temporary directory, checks all three simulated command lines and exercises failure handling without live calls.

```sh
python3 -IB tests/cloud-adapter.py ./target/debug/foxforge-cloud
```
