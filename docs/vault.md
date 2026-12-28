# Loopback credential service

Build `cargo build --locked --offline --features adapter-vault --bin foxforge-vault` on Linux. Use an unprivileged account, private storage, a trusted Node.js 24 on PATH and the system OpenSSL executable at `/usr/bin/openssl`. The default CLI's alias checks never start this service or resolve a credential.

## Provision the isolated service

1. In a private working directory, run `foxforge-vault certificate NEW_DIR`. This creates a local P-256 key and seven-day self-signed TLS certificate for localhost and 127.0.0.1. Existing directories are refused. Independently distribute and pin the exact `tls.crt` to the client. Keep `tls.key` private. No trust store is modified.
2. Prepare three independent, uniformly random 32-byte values in an external custodian. Send one UTF-8 JSON object with `master`, `reader` and `writer` as distinct lowercase 64-digit hex strings over a private stdin pipe to `foxforge-vault serve DB NEW_DIR`, followed by EOF. Do not use shell arguments, command history, source files or shared logs. A short example of the transport using temporary data is in the [integration test](../tests/vault.test.cjs).
3. Read the assigned port from the JSON startup line. Use TLS 1.3 at `https://127.0.0.1:PORT` with the pinned certificate. The fixed gateway sends only matching requests to the private Unix socket. The upstream never receives bearer tokens. No target URL can be supplied.
4. Stop with SIGTERM. The server also stops at certificate expiry or after one hour. Restart with the same master and fresh session tokens to revoke previous clients. For certificate renewal use a new directory, verify the new pin independently and switch clients before retiring the old key.

| Request | Access | Result |
| --- | --- | --- |
| GET /certificate | No token | Certificate fingerprint and expiry for comparison |
| GET /v1/ALIAS | Reader | Current value and version, or HTTP 404 |
| PUT /v1/ALIAS | Writer | JSON with `expected` and `value` creates at version 0 or rotates a matching version. Returns the new version. A stale expectation returns 409. |

Start aliases with a lowercase letter, then up to 47 lowercase letters, digits or hyphens. Bearer authorization must use the token for that method. Access is service-wide within each role. Separate databases and processes isolate tenants. Limit the request to 8 KiB and each value to 4,096 UTF-16 code units. Treat every successful GET response as confidential.

## Custody boundary

A private SQLite file stores an AES-256-GCM envelope with a fresh random 96-bit nonce per write and a 128-bit authentication tag. Record names, values and version counters share one encrypted payload of up to 1 MiB. The database structure, size and timestamps remain visible. Access requires the independently supplied master key. Back up the closed file and key separately. Changing or losing that key prevents recovery. A trusted operator must protect the file against deletion and restoration of older versions. Encryption does not prevent rollback or protect a compromised host. Plaintext is present in process memory and during authorized reads. There is no external identity federation or hardware assurance.

Use only disposable lab data until the configuration and host have been reviewed. The tests use fresh keys, exercise actual TLS and Unix proxy traffic, verify method separation, reject stale rotation, restart with the same key and reject tampering.
