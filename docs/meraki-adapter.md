# Optional Meraki read adapter

Use the default FoxForge CLI for [saved uplink history](qos.md) and [MS switch rules](rules.md). Build this separate Rust utility when an operator needs a single read from an authorized Meraki network. Enabling the feature leaves the main executable’s commands unchanged.

```sh
cargo build --offline --locked --features adapter-meraki --bin foxforge-meraki
adapter=./target/debug/foxforge-meraki
"$adapter" rules < examples/net/rules.json
"$adapter" history 2026-01-01T00:00:00Z 2026-01-01T00:02:00Z < examples/qos/meraki.json
```

These examples stay offline and use fictional data. The adapter uses the same Rust parsers, response schemas and decision codes as the core. Exit 0 requires human review, 1 flags a known failure, 2 holds for review, and 64 rejects the input or transport. No result authorizes a change.

## Explicit live reads

Only use the following forms for environments where direct access to the global Cisco API is authorized. The commands expect a trusted secret broker to feed standard input through a pipe. The following lines describe the arguments and omit the broker invocation.

```text
foxforge-meraki --live rules NETWORK_ID
foxforge-meraki --live history SERIAL UPLINK IPV4 START END
```

- **Rules** reads one network’s [MS switch QoS rules](https://developer.cisco.com/meraki/api-v1/get-network-switch-qos-rules/). Supply an `L_` or `N_` network ID followed by 1–20 decimal digits. The switch policy response limit is 64 KiB and 512 rules.
- **History** reads [device loss and latency history](https://developer.cisco.com/meraki/api-v1/get-device-loss-and-latency-history/). Use a serial beginning with Q in three groups of four uppercase letters or digits, separated by hyphens. Choose `wan1`, `wan2`, `wan3`, `wan4` or `cellular`. Supply the IPv4 address of an existing monitoring destination. This queries saved observations only.
- Use UTC whole minutes in the form `2026-01-01T00:00:00Z`. Live windows must span 1–1,440 minutes. The adapter requests 60-second resolution, caps history at 1 MiB and checks the supplied boundaries, internal gaps and expected sample count. A response with the wrong number of samples cannot return 0. The adapter cannot verify how Cisco collected the samples or detect every form of omitted data.

## Credentials and transport

Use a dedicated, least-privilege, read-only identity. [Cisco API keys](https://developer.cisco.com/meraki/api-v1/authorization/) inherit the owner’s access. Have the broker write only one 40-character hexadecimal API key, optionally followed by LF or CRLF, then close the pipe. Interactive input is rejected. Never put the key in arguments, environment variables, shell history, logs or example files. The program cannot authenticate the source of its standard input. Network scope arguments and the request URL can appear in local process listings. Use a private host and disable shell tracing.

Live mode requires a trusted, updated Unix `/usr/bin/curl` with HTTPS and the system certificate trust store. The child runs with an empty environment and receives the bearer header by pipe. The adapter disables curl configuration files, proxies and redirects. It makes one GET to `https://api.meraki.com/api/v1` with a 5-second connection timeout and 30-second total timeout. It rejects transport errors, non-200 responses, invalid JSON projections, oversized headers, unexpected content types and pagination indicators such as Link or Content-Range. A regional host, redirect, mandatory proxy, API rate limit or OAuth-only environment requires an authorized alternative collection process and a saved export.

The adapter prints only aggregate JSON on successful parsing. It never saves raw responses or logs curl diagnostics. The key and response are present in process memory during the read. No protected memory, credential rotation, host hardening or guaranteed erasure is provided.

## Verify without credentials

Run `sh tests/adapters.sh` from a clean checkout with a fresh Cargo target directory on the trusted self-hosted Linux runner. The production adapter reads saved fixtures. A second build using `--cfg fake_curl` accepts only a synthetic value and launches a local test double. The test checks the exact URL, request arguments, header pipe and child environment, then exercises malformed, incomplete, redirected and oversized responses. It makes no service calls. Never distribute the test binary.
