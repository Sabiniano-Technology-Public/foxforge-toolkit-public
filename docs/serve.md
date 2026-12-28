# Open the workspace once on this computer

Run `foxforge serve` in a terminal. Copy the full printed address into a browser on the same machine within 60 seconds. The port changes between runs. Once the browser receives the [workspace](workspace.md), the listener closes. You can continue working in that tab. Start the command again for another visit.

The page contains the same three fictional examples as `foxforge workspace`. Use **Import JSON or gzip** to inspect sanitized summaries from the [QoS commands](qos.md). Import and export happen inside the browser. The server has no upload API, evidence store or file routes. It never logs requests.

**Use file export for recovery.** Browser snapshots depend on the [origin](https://developer.mozilla.org/en-US/docs/Web/Security/Defenses/Same-origin_policy), which includes the port. A later run may be unable to restore a snapshot, and another local application could reuse the port. Avoid saving snapshots in this mode. Close the tab when done. For repeat visits, save a standalone page with `foxforge workspace > review.local.html`.

## Limits

- Plain HTTP on `127.0.0.1` only, using an OS-assigned port. No TLS or authentication. A local process can consume the visit. Keep the address local and avoid forwarding the port.
- Only `GET / HTTP/1.1` with one exact host and port can receive the page. Query strings, request bodies, framed requests identified by browser headers and cross-site fetches are rejected. Browser response headers deny framing and request no caching.
- Request headers including the request line must fit in 8,192 bytes. Each connection has a two-second read deadline and a two-second write timeout. The listener accepts up to 16 connections during its 60-second window. A successful write exits 0. Failure to open the listener, invalid command arguments or expiry without a successful visit exits 64.
