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

Choose just the binaries you need. The [Meraki](meraki-adapter.md) and [cloud](cloud-adapter.md) companions require explicit live mode and a trusted local transport. The [endpoint](endpoint-adapter.md) companion can read fictional stdin or selected local Linux records. The [ledger](ledger-adapter.md) accepts offline movements. The [witness](witness.md) adapter uses a trusted local Node.js 24 executable to verify detached review signatures. Only the vault opens a persistent service, explicitly on loopback. Every assessment requires human review. A command that emits a file or query result can succeed even if the evidence it contains is blocked.

For another companion, use its name for both the Cargo feature suffix and the binary suffix. For example, build the isolated storage tools with `cargo build --offline --locked --features adapter-storage --bin foxforge-storage`.

| Guide | Optional binary suffixes |
| --- | --- |
| [Signed plugins and job scheduling](runtime.md) | runtime |
| [QoS history, analytics and replicas](storage.md) | storage |
| [TLS, identity and credential rotation](vault.md) | vault |
| [Hardware policy and attestation](tpm.md) | tpm |
| [Review signatures and encrypted test keys](signing.md), [public address query](balance.md) | wallet, threshold, balance |
| [Network clients, SIP and routing lab](protocol.md) | protocol |
| [Native checks](platform.md) and [disposable controls](lab.md) | platform, lab |

## Coverage by capability

The numbers identify the original evaluation groups. **Core** is part of the default Rust executable. **Optional** requires an explicit build or a compatible external tool. The 44 rows include nine core and 35 optional workflows. The last column gives limits and remaining validation. Each entry describes one supported workflow. Candidate libraries are alternatives. A fixture pass does not establish compatibility with a live provider or operating system.

| Group | Area | Delivery | Available now | Limits and follow-up |
| --- | --- | --- | --- | --- |
| 07 | Server and templating | Core | [Single-visit loopback viewer](serve.md), embedded HTML | Persistent application service and template frameworks |
| 08 | Browser and desktop | Optional | [Rust WebAssembly import build](workspace.md) and file-based viewer | Native desktop wrapper |
| 09 | Embedded runtimes | Optional | [Runtime](runtime.md) · Signed WebAssembly plugins with an integer ABI, import rejection and worker deadline | Reviewed import-free modules only |
| 10 | HTTP and edge | Optional | [Vault](vault.md) · Local certificate issuance, TLS 1.3 termination, method routing and Unix socket proxy | Loopback and manually pinned certificates |
| 11 | Background work | Optional | [Runtime](runtime.md) · SQLite scheduling, exclusive worker leases, expiry recovery and three bounded attempts | External scheduler invokes tick |
| 12 | Application lifecycle | Optional | [Runtime](runtime.md) · Transactional schema migration, pause and resume, signed monotonic plugin upgrades | Plugin updates only |
| 13 | History | Core | [Native SQLite snapshot writer](sqlite.md), validated file journal | Mutable SQLite database engine |
| 14 | Trend analysis | Optional | [Rust percentiles and DuckDB SQL interchange](history.md) | Bundled DuckDB engine |
| 15 | Text search | Optional | [Storage](storage.md) · Tantivy, FTS5 and exact-match comparison with median timing and result parity | Local in-memory benchmark |
| 16 | Other stores | Optional | [Storage](storage.md) · SQLite transactions, a DuckDB reader database and a bounded query cache | Optional installed engines |
| 17 | Analytical tables | Optional | [Storage](storage.md) · Arrow IPC, Parquet and an initial Delta transaction log | New snapshots only, external reader validation pending |
| 18 | Vector and graph | Optional | [Storage](storage.md) · Persistent R*Tree search and ordered site graph with edge properties | Three numeric dimensions and journal edges |
| 19 | Local-first sync | Optional | [Storage](storage.md) · Atomic concurrent merges, idempotent replay and conflict rejection | Operator resolves conflicting observations |
| 20 | Replication and blobs | Optional | [Storage](storage.md) · Immutable local or S3 snapshots, peer discovery and digest-checked pull | Dedicated prefix, trusted peers and independently checked digest |
| 21 | Secret references | Optional | [Vault](vault.md) · Credential reads and version-checked rotation | Private lab aliases and explicit reader or writer access |
| 22 | Vault and configuration | Optional | [Vault](vault.md) · Encrypted SQLite payload, external master-key custody and local service | Owner-managed keys, backups and rollback protection |
| 23 | Authentication and policy | Optional | [Vault](vault.md) · Authenticated live routes with distinct read and write identities | Session-scoped service roles |
| 24 | Cryptographic libraries | Optional | [Signing](signing.md) · Node native Ed25519 and ML-DSA-65 key generation, proofs and verification | Review messages only |
| 25 | Hardware credentials | Optional | [Tpm](tpm.md) · PCR-bound seal and recovery, pinned attestation and one-use challenges | Requires enrolled TPM 2.0 and trusted policy |
| 26 | Ledger and wallet | Optional | [Signing](signing.md) · Encrypted development wallet and [watch-only devnet balances](balance.md) | No transfers or production custody |
| 27 | Distributed signing | Optional | [Signing](signing.md) · Two independent FROST signers, aggregation and Ed25519 verification | Trusted dealer, externally authenticated participants |
| 28 | Cloud evidence | Core | [Redacted EC2 and Azure VM states](inventory.md) | Additional resource families |
| 29 | Microsoft Azure | Optional | [VM state reader](cloud-adapter.md) via Azure CLI | Native SDK, storage, queues and Key Vault |
| 30 | Amazon Web Services | Optional | [EC2 state reader](cloud-adapter.md) via AWS CLI | Native SDK, storage, queues, KMS and functions |
| 31 | Network evidence | Core | [Meraki device windows, organization points](qos.md) and [MS classifiers](rules.md) | Additional telemetry families |
| 32 | Meraki Dashboard | Optional | [Read-only uplink history and switch rules](meraki-adapter.md) | Webhooks, action batches and configuration changes |
| 33 | Cisco infrastructure | Optional | [Protocol](protocol.md) · NETCONF, SNMPv3, SSH and single-subscription gNMI reads | One explicitly approved target |
| 34 | Topology and transport | Optional | [Protocol](protocol.md) · Local discovery, route selection and VXLAN loopback packet transport | No host routing changes |
| 35 | Voice evidence | Core | [Cisco and Teams test calls](qos.md) linked to [site outcomes](../tracks/infra.md) | Automatic vendor record normalization |
| 36 | SIP and media | Optional | [Protocol](protocol.md) · Loopback SIP dialog, bidirectional RTP and failure cases | Fixed local call only |
| 37 | Directory evidence | Core | [AD and Entra enabled-state projections](inventory.md) | Additional identity attributes |
| 38 | Directory clients | Optional | [Protocol](protocol.md) · [Bounded Entra pagination](cloud-adapter.md), LDAP, Kerberos, SMB and WinRM checks | Existing client sessions and explicit scopes |
| 39 | Desktop inventory | Core | [Windows and macOS versions and software records](inventory.md) | Direct platform collection |
| 40 | Windows | Optional | [Platform](platform.md) · Windows service, device and CIM build queries | Read-only PowerShell clients |
| 41 | macOS | Optional | [Platform](platform.md) · Keychain search list, native version, codesign checks and [ad-hoc lab signing](lab.md) | No access to keychain contents |
| 42 | Linux inventory | Core | [Release, memory and package evidence](inventory.md) | Wider distribution support |
| 43 | Linux services | Optional | [Local Linux memory and release reads](endpoint-adapter.md) | Service, firewall, container and hypervisor controls |
| 44 | Arch and Wayland | Optional | [Platform](platform.md) · Arch package checks, Wayland outputs, snapshot comparison, local package staging and rollback | Rollback of staged selection only |
| 45 | Debian and Ubuntu | Optional | [Lab](lab.md) · Debian package and repository creation, [APT and VM inventory](platform.md) and libvirt lifecycle | Local artifacts and test driver only |
| 46 | RHEL and Fedora | Optional | [Lab](lab.md) · OCI layout creation, SELinux module compilation and [platform checks](platform.md) | No image execution or policy activation |
| 47 | BSD and NixOS | Core | [Saved release, package and store evidence](inventory.md) | Native collection on each platform |
| 48 | FreeBSD | Optional | [Lab](lab.md) · Jail configuration expansion, PF syntax and ZFS pool planning with [native inventory](platform.md) | Dry runs only |
| 49 | NixOS | Optional | [Lab](lab.md) · [Nix evaluation and closure checks](platform.md), isolated store and file cache export | Local cache only |
| 50 | MINIX | Optional | [Platform](platform.md) · MINIX 3 target helper, process identity, pipe IPC and runtime status | Native target validation pending |

## Reproduce optional checks

Use a trusted Linux x86-64 glibc checkout as an unprivileged user with Rust 1.85.1, Clippy, CPython 3.13 with SQLite, Node.js 24 with ML-DSA-65, OpenSSL, GNU tar, dpkg-deb, sha256sum, curl and a trusted DuckDB 2.0.1 CLI. The test environment uses temporary files, generated keys, local sockets, synthetic protocol clients and disposable package artifacts. No provider credentials are required.

[Engine preparation](../tests/stage-engines.py) downloads and checks two wheels and two JavaScript packages in a fresh directory. Review the pins and prepare the optional engines on a connected machine. The core can build independently without these downloads. Set and export FOXFORGE_DUCKDB to the absolute path of your trusted CLI. Use a fresh private temporary directory with a simple path.

```sh
set -eu
umask 077
work=$(mktemp -d)
RUNNER_TEMP="$work" GITHUB_ENV="$work/engines" python3 -IB tests/stage-engines.py
while IFS= read -r entry; do export "$entry"; done < "$work/engines"
CARGO_TARGET_DIR="$work/build" sh tests/adapters.sh
```

The staging script checks SHA-256 for Tantivy 0.27.0 (MIT) and PyArrow 27.0.0 (Apache-2.0), and SHA-512 for @noble/curves 2.5.2 and @noble/hashes 2.5.1 (MIT). The tools are extracted locally without installation hooks. Their code is absent from the distribution. External system clients have separate license and deployment requirements. Use a trusted local user and PATH. See [browser checks](workspace.md) and [SQL checks](history.md) for the other optional builds.
