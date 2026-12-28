# FoxForge Toolkit

[Built with FOX Framework](https://github.com/Sabiniano-Technology-Public/FOX-Framework-Public) · [Sabiniano Technology](https://sabiniano.tech/) · [Connect with Shiy](https://links.sabiniano.tech/)

Check a remote-work rollout or a pull request before the handoff. FoxForge is a small Rust CLI with a built-in, offline HTML report. No external Rust dependencies, database, web server or account are needed for saved evidence.

**[Download the interactive demo](https://raw.githubusercontent.com/Sabiniano-Technology-Public/foxforge-toolkit-public/main/examples/rollout.html)** and open the saved HTML in a browser. If GitHub displays source, use Download raw file on [the example](examples/rollout.html). All data is fictional.

## What would you do next?

| Scenario | Observation | Result |
| --- | --- | --- |
| Two-site pilot | All 100 users verified, six tests per site passed | Ask for human review |
| Larger wave | 430 of 450 verified, support handoff pending | Hold and verify the remaining 20 |
| Call routing | All 450 verified, inbound test failed at one site | Block and check the destination |

The [rollout guide](tracks/infra.md) explains how to use a local snapshot. FoxForge reads evidence. It never connects to a device or performs a cutover.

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
