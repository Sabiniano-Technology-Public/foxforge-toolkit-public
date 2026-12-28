# Embedded tools and optional adapters

Start with [Meraki uplink history](qos.md), [switch rules](rules.md) or the [browser workspace](workspace.md). The core builds with Rust alone. Optional programs have separate entry points. Building, testing or reviewing a saved observation never needs a live provider session. The existing GitHub live commands still require an authenticated GitHub CLI.

## Select a build

```sh
cargo build --release --offline --locked --no-default-features --bin foxforge
cargo build --release --offline --locked --features adapter-meraki --bin foxforge-meraki
cargo build --release --offline --locked --features adapter-cloud --bin foxforge-cloud
cargo build --release --offline --locked --features adapter-endpoint --bin foxforge-endpoint
cargo build --release --offline --locked --features adapter-ledger --bin foxforge-ledger
cargo build --release --offline --locked --features adapter-witness --bin foxforge-witness
```

Choose just the binaries you need. The [Meraki](meraki-adapter.md) and [cloud](cloud-adapter.md) companions require explicit live mode and a trusted local transport. The [endpoint](endpoint-adapter.md) companion can read fictional stdin or selected local Linux records. The [ledger](ledger-adapter.md) accepts offline movements. The [witness](witness.md) adapter uses a trusted local Node.js 24 executable to verify detached review signatures. No companion runs as a daemon. Every assessment requires human review. A command that emits a file or query result can succeed even if the evidence it contains is blocked.

## Coverage by capability

The numbers identify the original evaluation groups. **Core** is part of the default Rust executable. **Optional** requires an explicit build or a compatible external tool. **Partial** covers the named subset. The last column distinguishes remaining work from shipped behavior. Named third-party engines are alternatives, not implicit dependencies.

| Group | Area | Delivery | Available now | Remaining scope |
| --- | --- | --- | --- | --- |
| 07 | Server and templating | Core | [Single-visit loopback viewer](serve.md), embedded HTML | Persistent application service and template frameworks |
| 08 | Browser and desktop | Optional | [Rust WebAssembly import build](workspace.md) and file-based viewer | Native desktop wrapper |
| 09 | Embedded runtimes | Partial | Browser executes one bundled WASM module with no host imports | General WASI, JS or plugin runtime in the CLI |
| 10 | HTTP and edge | Partial | Local HTTP viewer, optional HTTPS client transport | TLS termination, certificate service, proxy and edge routing |
| 11 | Background work | Partial | Rebuilt [review queue](history.md), coalesced file refresh | Scheduled jobs, durable leases and retries across processes |
| 12 | Application lifecycle | Partial | [Window metrics](history.md), build-time feature switches, versioned schemas | Migrations, runtime controls and verified updates |
| 13 | History | Core | [Native SQLite snapshot writer](sqlite.md), validated file journal | Mutable SQLite database engine |
| 14 | Trend analysis | Optional | [Rust percentiles and DuckDB SQL interchange](history.md) | Bundled DuckDB engine |
| 15 | Text search | Partial | Rust exact filters and substring search, optional SQLite FTS5 index | Tantivy integration and comparative benchmarks |
| 16 | Other stores | Partial | SQLite snapshot and SQL script, IndexedDB browser snapshot | Additional database engines and caches |
| 17 | Analytical tables | Partial | SQL observations, queue and trend views | Arrow, columnar files and lakehouse connectors |
| 18 | Vector and graph | Partial | [Distance search](history.md) and [graph traversal](net.md) | Persistent vector and property graph indexes |
| 19 | Local-first sync | Partial | IndexedDB, append-only file refresh and journal conflict checks | Multi-writer synchronization |
| 20 | Replication and blobs | Partial | Bounded gzip archive and restore | Object storage transfers, remote replication and peer discovery |
| 21 | Secret references | Partial | [Alias and purpose check](policy.md) | Resolving and rotating credentials |
| 22 | Vault and configuration | Partial | [Encrypted browser backups](workspace.md), managed-reference syntax | Encrypted database, vault service and key custody |
| 23 | Authentication and policy | Partial | [Offline role checks](policy.md) on declared requests | Authentication and live identity enforcement |
| 24 | Cryptographic libraries | Partial | Browser Web Crypto for optional backup encryption | Native cryptographic provider and post-quantum profiles |
| 25 | Hardware credentials | Partial | [TPM version inventory](endpoint-adapter.md) and reference syntax | TPM key operations, recovery and attestation |
| 26 | Ledger and wallet | Partial | [Read-only integer balance reconciliation](ledger-adapter.md) | Live ledger clients, wallets and custody |
| 27 | Distributed signing | Partial | [Detached review signature verification](witness.md) | Threshold signatures and multiparty protocols |
| 28 | Cloud evidence | Core | [Redacted EC2 and Azure VM states](inventory.md) | Additional resource families |
| 29 | Microsoft Azure | Optional | [VM state reader](cloud-adapter.md) via Azure CLI | Native SDK, storage, queues and Key Vault |
| 30 | Amazon Web Services | Optional | [EC2 state reader](cloud-adapter.md) via AWS CLI | Native SDK, storage, queues, KMS and functions |
| 31 | Network evidence | Core | [Meraki device windows, organization points](qos.md) and [MS classifiers](rules.md) | Additional telemetry families |
| 32 | Meraki Dashboard | Optional | [Read-only uplink history and switch rules](meraki-adapter.md) | Webhooks, action batches and configuration changes |
| 33 | Cisco infrastructure | Partial | Saved switch rules and call tests | NETCONF, SNMP, SSH and streaming clients |
| 34 | Topology and transport | Partial | [Graphviz map and shortest confirmed path](net.md) | Discovery, routing control and network tunnels |
| 35 | Voice evidence | Core | [Cisco and Teams test calls](qos.md) linked to [site outcomes](../tracks/infra.md) | Automatic vendor record normalization |
| 36 | SIP and media | Partial | [Offline RTCP receiver reports](net.md) | SIP signaling, media transport and live placement |
| 37 | Directory evidence | Core | [AD and Entra enabled-state projections](inventory.md) | Additional identity attributes |
| 38 | Directory clients | Partial | [Explicit Entra account status read via Graph](cloud-adapter.md) | Multi-page queries, LDAP, Kerberos, SMB and WinRM clients |
| 39 | Desktop inventory | Core | [Windows and macOS versions and software records](inventory.md) | Direct platform collection |
| 40 | Windows | Partial | OS, build, architecture and hotfix projections | Native Windows service, device and platform APIs |
| 41 | macOS | Partial | Product version and receipt comparison | Keychain, signing and native platform APIs |
| 42 | Linux inventory | Core | [Release, memory and package evidence](inventory.md) | Wider distribution support |
| 43 | Linux services | Optional | [Local Linux memory and release reads](endpoint-adapter.md) | Service, firewall, container and hypervisor controls |
| 44 | Arch and Wayland | Partial | Arch release and pacman snapshots | Package operations, Wayland and rollback control |
| 45 | Debian and Ubuntu | Partial | dpkg comparison and optional local status parsing | Packaging, repository and virtualization management |
| 46 | RHEL and Fedora | Partial | RPM comparisons and release files | Image management and system policy |
| 47 | BSD and NixOS | Core | [Saved release, package and store evidence](inventory.md) | Native collection on each platform |
| 48 | FreeBSD | Partial | Release and package projections | Jail, PF and storage controls |
| 49 | NixOS | Partial | Store path comparison and release evidence | Evaluation, store operations and cache services |
| 50 | MINIX | Partial | Saved release line only | Native target, IPC and runtime support |

## Reproduce optional checks

Run from a trusted checkout on Linux, using an empty target directory, Rust 1.85.1 with Clippy, Node.js 24 and Python 3. The provider tests substitute local fixtures. They do not require API credentials. See [browser checks](workspace.md) and [SQL checks](history.md) for the other optional builds.

```sh
work=$(mktemp -d)
CARGO_TARGET_DIR="$work/build" sh tests/adapters.sh
```
