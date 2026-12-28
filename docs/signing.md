# Development keys and threshold reviews

These are separately built lab tools. Use a private local directory and disposable keys. Keep all materials out of source control. Do not fund a test wallet or use production keys. The Rust entry points load trusted Node.js 24 from an absolute PATH directory and clear the child environment. Native keys and shares use distinct [encrypted storage domains](vault.md). A lost master prevents access. The process handling a key sees plaintext. There is no hardware isolation.

## Development wallet

Build `cargo build --offline --locked --features adapter-wallet --bin foxforge-wallet`. Each command takes a JSON object on a private stdin pipe with one `master` value of 32 random bytes in lowercase hex. End the input with EOF. Use a separate external custodian for this key.

- `create DB` generates Ed25519 and ML-DSA-65 keys through Node's [native provider](https://nodejs.org/docs/latest-v24.x/api/crypto.html). It refuses to replace existing keys. A provider without ML-DSA support fails.
- `address DB` returns the same public Ed25519 address in Base58. Only this public field belongs in the separate [devnet balance reader](balance.md). Ed25519 keys are network independent. The devnet label describes intended usage.
- `prove DB PROFILE SHA256` accepts `ed25519` or `ml-dsa-65` and a 64-character lowercase hex digest. It signs the UTF-8 string `foxforge-wallet-review-v1\nPROFILE\nSHA256\n`. The output includes a Base64 SPKI DER public key and signature. Compare the key against an independently enrolled pin before relying on it. There is no transaction construction or broadcast operation.

[Native tests](../tests/wallet.test.cjs) check key persistence, reject bad custody inputs, verify both profiles and reject modified messages.

## Two-of-three FROST review

Build `cargo build --offline --locked --features adapter-threshold --bin foxforge-threshold`. Point `FOXFORGE_NOBLE_DIR` to an absolute, trusted node_modules directory with [@noble/curves 2.5.2](https://github.com/paulmillr/noble-curves/tree/2.5.2) and @noble/hashes 2.5.1. The provider performs Ed25519 [FROST](https://www.rfc-editor.org/rfc/rfc9591.html) operations. The independent [witness checks](witness.md) still verify ordinary detached approvals.

1. A trusted dealer runs `deal NEW_DIR` with one JSON object on stdin containing `masters`, an array of three distinct independent 32-byte lowercase hex keys. Keep the dealer offline. Securely separate seat1.db, seat2.db and seat3.db and their respective keys. Independently authenticate and pin group.json and its group public key. The dealer has access to all shares during setup.
2. Select a pair in seat order, `12`, `13` or `23`. Agree on a fresh review digest that binds the purpose, session, roster and exact artifact. Use the same lowercase hex digest for both signers. Each holder runs `sign SHARE_DB PAIR SHA256` in a separate process. Send a single JSON line with its own `master` via private stdin. Read its public first-round commitment.
3. Exchange the two commitments over an independently authenticated channel. Each process receives exactly the other participant's commitment as its next JSON line, then EOF. Each emits one signature share and exits. A round times out after 30 seconds. Abort on any inconsistency. Always restart both processes with a fresh session after interruption.
4. Send `aggregate GROUP_JSON PAIR SHA256` one JSON object with `round1` and `round2` arrays, each in seat order, followed by EOF. The combiner verifies the signature under the pinned group. Verify the returned hex signature independently over UTF-8 `foxforge-review-v1\nSHA256\n` with that same group public key.

The [executable example](../tests/threshold.test.cjs) runs two separate participants with synthetic inputs and verifies the result with Node's independent Ed25519 implementation. Missing shares, wrong keys, excluded seats, duplicate participants and changed digests fail. The lab assumes trusted distribution and authenticated channels. It supplies no distributed key generation, transport, identity verification, transaction authorization or production key-management service.
