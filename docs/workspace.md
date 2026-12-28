# Compare voice quality reports offline

[Save the example page](../examples/review.html) using Download raw file and open it locally. Or generate the same page from the Rust CLI. It includes a script and three fictional reports. You can also [serve a single visit](serve.md) from the command line.

```sh
foxforge workspace > review.local.html
foxforge qos meraki < examples/qos/meraki.json > probe.local.json
```

1. Select **Try examples**. The Cisco call is blocked, the one-way test is incomplete and the Meraki probe needs human review. Choose **Clear session** to leave the demo.
2. Choose **Import JSON or gzip** and open `probe.local.json`. Add reports from one link or endpoint at a time, oldest first. The page also accepts a [single-site journal export](history.md).
3. Select a source and a metric. The chart plots the last 50 matching reports in import order. Each bar represents a maximum within one report. A dash means there is no reading. The evidence log shows the newest imports first. Search for a source, decision, direction result or report number. The counts follow the filters.
4. **Export JSON** and **Export gzip** include all voice reports, including hidden rows. These downloads are unencrypted. Import appends to the session. Clear the session before restoring a complete backup to avoid duplicates.

Summaries use `foxforge.qos.v1`. The limit is 200 reports per session and 128 KiB per file, both before and after decompression. A single invalid entry rejects the file. Verify source, timing, completeness and site identity independently. Summaries omit identifying fields and dates. No result authorizes a rollout.

## Assess raw evidence directly in the browser

The optional build embeds a WebAssembly version of the same Rust parsers. Build on a trusted computer with a compatible Rust toolchain, the `wasm32-unknown-unknown` target, a POSIX shell and Python 3. No additional server, compiler or package installation is needed on the viewing device.

```sh
cargo build --offline --locked --bin foxforge
sh tools/build-browser.sh ./target/debug/foxforge > browser.local.html
```

Open the generated file with JavaScript and WebAssembly enabled. Under **Assess a sanitized export with Rust**, choose the matching format and **Assess file**. Use the [Meraki JSON](../examples/qos/meraki.json), [measurements TSV](../examples/qos/measurements.tsv), [calls TSV](../examples/qos/calls.tsv) or [switch rules JSON](../examples/net/rules.json). Follow the [measurement](qos.md) and [switch](rules.md) redaction requirements. The program starts a fresh module for each selection. It adds only the resulting voice summary to the session. Switch findings appear separately and stay out of backups. For explicit UTC window boundaries use the CLI.

## Local files and browser storage

Use **Link file** where the browser offers it, then **Refresh file** to read additional summaries on demand. A linked JSON or gzip file must start with the existing reports in the same order. A shorter, conflicting or corrupted file leaves the session unchanged. No file writes or background polling occur. Switching sessions ends the link.

Saving explicitly replaces one unencrypted IndexedDB snapshot for the browser origin. Restoring replaces the session. Clearing the session leaves the snapshot intact. Deleting the snapshot leaves the session intact. Use sanitized reports in a trusted browser profile. A browser may deny local storage or discard data. Keep a portable backup.

## Optional encrypted backup

In a supported secure context, expand **Encrypted voice report backup**. Choose a unique backup passphrase of 16–256 characters and confirm it for export. Never reuse an account password. Verify that the file opens in an empty session before discarding your original. There is no password recovery. To import, enter the passphrase once and select **Open encrypted**. A wrong passphrase or damaged file rejects the import. This feature covers the downloaded `.ffq` file only. The open session, browser snapshots, SQLite files, JSON and gzip exports remain outside it.

The FFQ1 format uses [Web Crypto](https://developer.mozilla.org/en-US/docs/Web/API/SubtleCrypto/deriveKey). A 32-byte header contains the four ASCII format bytes, a random 16-byte salt and a fresh 12-byte IV. PBKDF2-HMAC-SHA256 with 600,000 iterations derives an AES-256-GCM key from the UTF-8 passphrase. The header is authenticated as additional data. Ciphertext of the JSON array follows, with a 16-byte tag. The page never saves the passphrase or sends it over the network. Browser memory and password-manager behavior are outside its control.

## Verify the builds

```sh
FOXFORGE_WORKSPACE_HTML=review.local.html node --test tests/workspace.test.cjs
FOXFORGE_BROWSER_HTML=browser.local.html FOXFORGE_CLI=./target/debug/foxforge node --test tests/browser.test.cjs
```

Use Node.js 24 for the tests. Keep LF endings in the embedded JavaScript. After editing it, update the base64 SHA-256 hash in `assets/workspace/review.html` and regenerate the example with `foxforge workspace`. The regular page allows only that inline script. The optional build additionally permits WebAssembly compilation.
