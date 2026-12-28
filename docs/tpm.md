# Local TPM sealing and verification

`foxforge-tpm` is an optional Linux companion. Build it with `cargo build --offline --locked --features adapter-tpm --bin foxforge-tpm`. The default CLI and endpoint inventory perform no TPM key operations.

Use a trusted installation of [tpm2-tools](https://tpm2-tools.readthedocs.io/) with the Linux resource manager at `/dev/tpmrm0`. Set `FOXFORGE_TPM_TOOLS` to the absolute directory of its executables. The adapter clears the tool environment, selects the device explicitly and never provisions, evicts or clears persistent objects. Device access requires a dedicated, authorized host. Use private directories and trusted paths throughout.

Set `FOXFORGE_TPM_POLICY` to an independent protected directory with the following operator-approved pins. The tool and policy directories and pins must be protected against group and public writes.

| Pin | Purpose |
| --- | --- |
| `parent.name` | Binary SHA-256 Name of the enrolled persistent storage parent at `0x81000001`, two algorithm bytes and 32 digest bytes |
| `pcr.bin` | Approved boot profile, exactly 96 raw bytes from the SHA-256 bank for PCRs 0, 2 and 7 in that order |
| `ak.pem` | Verifier's trusted public attestation key for the enrolled device, independently bound to its identity |

The profile assumes existing parent and attestation handles usable without password prompts. Establish and protect that enrollment separately. Do not copy trust pins from a submitted quote. Pin changes need separate review after firmware or boot configuration changes.

## Key recovery

- `foxforge-tpm seal NEW_DIRECTORY` reads exactly 32 binary bytes on a pipe. Supply a random application key from a secure producer. The adapter checks the resident parent Name and current PCR values, creates a PCR authorization policy and asks the TPM to create a sealed object. It checks the public template for a fixed parent and TPM, the expected policy and absence of password authorization. Retain the resulting `pub` and `priv` files together.
- `foxforge-tpm recover DIRECTORY NEW_FILE` repeats the parent and PCR checks, loads the object and requests unsealing through a PCR session. The plaintext destination is created exclusively with mode 0600. Choose a private, protected temporary filesystem, use the key immediately and follow the site's destruction procedure. The program never prints the key. A failed filesystem operation can leave partial files. Discard failed outputs.

Keep a separately protected recovery method. This procedure needs the original TPM, parent and approved boot state. Clearing the TPM or losing those prerequisites can make the blob unrecoverable. The profile alone does not authenticate the local caller. Limit device and blob access and authenticate any recovery archive independently. Process memory, the host and the physical TPM bus remain inside the trust boundary.

## Quote round trip

1. On the verifier run `foxforge-tpm challenge NEW_REQUEST`. Retain the original directory privately. Send only a copy of its random 32-byte `nonce` file to the enrolled device.
2. On the device run `foxforge-tpm quote REQUEST_COPY NEW_EVIDENCE`. This requests a SHA-256 quote for PCRs 0, 2 and 7 from the existing restricted attestation key at `0x81010002`. Send the `quote` and `sig` files back.
3. On the verifier run `foxforge-tpm verify ORIGINAL_REQUEST EVIDENCE` within five minutes. Rust checks the challenge, quote structure, SHA-256 qualified signer format, exact PCR selection and signature profile. The offline `tpm2_checkquote` checks the signature and PCR digest against the pinned key and values. Success creates an exclusive `used` marker in the original request. Keep the verifier's clock and request files protected. Never reuse or recreate a consumed challenge.

The supported quote format uses a three-byte selection bitmap and TSS signatures with SHA-256 and RSASSA, RSAPSS or ECDSA. A valid quote covers the selected PCRs only. Enrollment, event log validation and rollout approval are separate responsibilities.

Success exits 0 with an operation summary and `authorized=false`. Failures exit 64 without tool output. `python3 -IB tests/tpm-adapter.py ./target/debug/foxforge-tpm` uses disposable tool doubles and synthetic blobs. It tests the command contract and rejection paths. No hardware, real attestation certificate chain or hardware recovery has been validated.
