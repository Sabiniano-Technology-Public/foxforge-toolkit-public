# Run a signed local WebAssembly review

Build with `cargo build --locked --offline --features adapter-runtime --bin foxforge-runtime`. The Rust companion uses a trusted Node.js 24 executable from an absolute PATH directory for WebAssembly, SQLite and the native crypto provider. The default CLI, saved history queue and browser imports are unchanged.

Use your own private directory. The database holds the publisher key, previous plugin versions, input values, leases and outputs in cleartext. Give only its owner access. Only load plugins you reviewed from a publisher you trust. A signature proves origin against the pinned key. It cannot establish that code is safe.

## Initialize and update

`init DB PUBLIC_DER` creates a private database pinned to an Ed25519 SubjectPublicKeyInfo DER file. Repeating init checks the pin and transactionally migrates schema 1 to 2. Preserve an offline copy before migration. A mismatched key or newer schema fails. The companion never accepts a publisher private key.

Supply a binary WebAssembly module up to 64 KiB with zero host imports. Export `evaluate(i32) -> i32`. Initialization and a probe at zero must finish within 1.5 seconds and return a signed 32-bit integer. Use an OS sandbox and resource limits for sensitive deployments. The worker deadline does not cap all native or WebAssembly allocations.

Have the publisher sign the exact concatenation of UTF-8 `foxforge-plugin-v1\n`, the canonical positive decimal version followed by LF, and the unmodified WASM bytes. Supply the detached 64-byte signature. Install rejects downgrades, replays, failed probes and invalid signatures. Every evaluation rechecks the stored signature. The update changes the active plugin only.

```sh
umask 077
runtime=./target/debug/foxforge-runtime
"$runtime" init jobs.local.db publisher.der
"$runtime" install jobs.local.db 1 reviewed.wasm reviewed.sig
"$runtime" eval jobs.local.db 42
"$runtime" schedule jobs.local.db demo-1 "$(date +%s)" 42
"$runtime" tick jobs.local.db
"$runtime" status jobs.local.db
```

## Schedule work

Schedule one integer per unique alphanumeric or hyphenated ID of up to 48 characters. Supply whole Unix seconds before 2100. Scheduling captures the current plugin version. Invoke `tick DB` periodically with a trusted local scheduler. Each process takes at most one due job. An immediate transaction commits a 15-second lease before execution. Another worker may recover an expired lease. Completion requires the original unexpired random token. Failures retry after one and two seconds and stop after three attempts. Plugins have no host imports and must tolerate repeat execution.

`pause DB` prevents new evaluations, scheduling and leases. Already leased work may finish. `resume DB` reopens intake. `status DB` lists up to 100 jobs by ID. Exit 2 means paused, uninitialized plugin or no due work. Exit 1 means invalid input, provider failure or a failed attempt. [Regression tests](../tests/runtime.test.cjs) generate an ephemeral publisher, compete for a lease, recover an interrupted worker and verify a failed update preserves the old plugin.
