# Verify independent review signatures

`foxforge-witness` checks Ed25519 votes on the digest of a review artifact. It reads no private keys, signs nothing and grants no authority. Use [the unsigned policy checker](policy.md) for fictional vote counts alone.

```sh
cargo build --offline --locked --features adapter-witness --bin foxforge-witness
./target/debug/foxforge-witness "$REVIEW_SHA256" trusted-roster.tsv < signed-votes.tsv
```

Run with a trusted Node.js 24 installation in an absolute PATH directory. The Rust adapter validates the records and invokes [Node Web Crypto](https://nodejs.org/api/webcrypto.html) for detached signature verification. The key roster and digest must come from independent trusted sources. Verify the digest of the exact artifact separately. Include the scope, roster, policy and validity period in that artifact to distinguish reviews. The adapter does not establish key ownership, expiration, revocation or replay protection.

The roster starts with `foxwitness-v1`, a tab and the minimum number of approvals. Follow it with one row for each member in consecutive order from `reviewer-001` through at most `reviewer-032`. Each member row contains the alias, a tab and a distinct 32-byte raw Ed25519 public key as lowercase hex. The threshold must be between one and the roster size.

Each input line contains the reviewer alias, `approve`, `reject` or `abstain`, and a 64-byte detached signature as lowercase hex, separated by tabs. The message covered by each signature is the following ASCII text with literal tab separators and a final LF. Replace the capitalized fields. DIGEST is the expected 64-character lowercase SHA-256 hex string.

```text
foxforge-review-v1<TAB>DIGEST<TAB>ALIAS<TAB>VOTE<LF>
```

Each input is limited to 8 KiB. Invalid data, duplicate members, unknown voters or a failed signature reject the entire assessment with exit 64. A verified rejection blocks it with exit 1. Every member must respond, even if the threshold is met. A missing ballot or too few approvals holds it with exit 2. Otherwise exit 0 calls for human review. The output omits the keys, signatures and identities. This verifies separate signatures and does not implement threshold key generation or multiparty signing.
