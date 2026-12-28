# FoxForge Toolkit

[Built with FOX Framework](https://github.com/Sabiniano-Technology-Public/FOX-Framework-Public) · [Sabiniano Technology](https://sabiniano.tech/) · [Connect with Shiy](https://links.sabiniano.tech/)

Check a remote-work rollout or a pull request before the handoff. FoxForge is a small Rust CLI with a built-in, offline HTML report. No external Rust dependencies, database, web server or account are needed for saved evidence.

**[Download the interactive demo](https://raw.githubusercontent.com/Sabiniano-Technology-Public/foxforge-toolkit-public/main/examples/rollout.html)** and open the saved HTML in a browser. If GitHub displays source, use Download raw file on [the example](examples/rollout.html). All data is fictional.

## Meraki QoS and offline evidence

Import measured uplink windows separately from switch traffic rules. Check loss, jitter and probe delay, find overlapping DSCP actions, and compare inbound and outbound calls before a handoff. The examples contain fictional evidence.

```sh
cargo build --offline --locked --release --bin foxforge
cli=./target/release/foxforge
"$cli" qos meraki < examples/qos/meraki.json
"$cli" qos rules < examples/net/rules.json
"$cli" workspace > review.local.html
```

The sample probe peaks at **45.6 ms** of delay, **8 ms** of jitter and **0.5%** loss. A successful screen still requires human review. A probe cannot establish one-way audio delay. The [rollout guide](tracks/infra.md#include-saved-link-and-call-observations) shows how incomplete coverage and failed calls change the report for a particular site.

| Task | Start here |
| --- | --- |
| Review a saved uplink, measurement or call test | [Input formats, thresholds and limits](docs/qos.md) |
| Audit Meraki switch classifiers | [VLANs, port ranges and DSCP](docs/rules.md) |
| Open the offline workspace | [Example HTML](examples/review.html) · [Raw imports with Rust WebAssembly](docs/workspace.md) · [Single local visit](docs/serve.md) |
| Compare past results | [Journal, queue, metrics and trends](docs/history.md) · [SQLite snapshots](docs/sqlite.md) |
| Review cloud, directory or device exports | [Inventory checks and software comparisons](docs/inventory.md) |
| Check a path, RTCP report or review policy | [Network evidence](docs/net.md) · [Policy evidence](docs/policy.md) |
| Add a separate reader | [Meraki](docs/meraki-adapter.md) · [AWS, Azure and Entra](docs/cloud-adapter.md) · [Linux](docs/endpoint-adapter.md) |
| Check saved financial or review records | [Ledger reconciliation](docs/ledger-adapter.md) · [Detached review signatures](docs/witness.md) |
| Run optional jobs or storage | [Signed plugins and workers](docs/runtime.md) · [Search, lake exports and synchronization](docs/storage.md) |
| Exercise local security workflows | [TLS vault](docs/vault.md) · [TPM](docs/tpm.md) · [Threshold signing and development wallets](docs/signing.md) · [Devnet balances](docs/balance.md) |
| Check network or endpoint behavior | [Protocol lab](docs/protocol.md) · [Native clients](docs/platform.md) · [Disposable platform controls](docs/lab.md) |

See the [complete capability matrix](docs/coverage.md) for optional builds and open work. Keep real exports, journals and credentials out of source control. Use the CLI in a private directory.

## What would you do next?

| Scenario | Observation | Result |
| --- | --- | --- |
| Two-site pilot | All 100 users verified, six tests per site passed | Ask for human review |
| Larger wave | 430 of 450 verified, support handoff pending | Hold and verify the remaining 20 |
| Call routing | All 450 verified, inbound test failed at one site | Block and check the destination |

The [rollout guide](tracks/infra.md) explains how to use a local snapshot. The rollout command reads saved evidence only. No command performs a cutover.

## Try it from source

Build once with Rust 1.85 or newer. These examples use a POSIX shell. After building, the native executable alone can produce the demo and assess saved files on a compatible machine.

```sh
cargo test --offline --locked
cargo build --release --offline --locked
cli=./target/release/foxforge
"$cli" infra demo > demo.local.html
"$cli" infra assess < fixtures/infra-pilot.tsv
"$cli" github assess --format markdown < fixtures/ready.tsv
```

### Rehearse a hold

```sh
"$cli" github assess --hold staging-review < fixtures/ready.tsv
"$cli" infra assess --format html < fixtures/infra-hold.tsv > wave.local.html
```

Both commands intentionally exit 2. A green test suite cannot clear a separate hold. For assessments, 0 requests human review, 1 means blocked, 2 means hold and 64 indicates invalid arguments, evidence or collection errors. Reports grant no authority.

### Inspect a GitHub change

Only live GitHub commands need a separately installed, authenticated GitHub CLI with read access. Treat snapshots and output as private. Use a trusted executable and a private working directory.

```sh
umask 077
"$cli" github repo OWNER/REPO
"$cli" github pr OWNER/REPO 42
"$cli" github snapshot OWNER/REPO 42 > review.local.tsv &&
  "$cli" github assess --require tests < review.local.tsv
```

### Guard

Run `sh tests/push-hook.sh "$PWD/target/release/foxforge"` for a disposable local demonstration. [The optional hook](hooks/pre-push) checks pushes to main in configured clones only. Building the project installs nothing. [Factory scenarios](fixtures/guard-v1.tsv) exercise offline decision logic in the CLI tests.

The live Guard adapters model a specific private two-job workflow, including a placeholder runner called `foxforge-example-runner`. They are reference code for private deployments. They do not protect this repository or replace GitHub branch rules. This source distribution ships without Actions workflows. Never route untrusted fork code to a trusted runner.

## How this fits with FOX

[FOX Framework](https://github.com/Sabiniano-Technology-Public/FOX-Framework-Public) records the owner, scope, decision and follow-up. FoxForge can supply an evidence report for that decision or work on its own.

[MIT license](LICENSE) · [Provenance](NOTICE.md)
