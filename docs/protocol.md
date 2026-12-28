# Optional network, voice and directory checks

The standalone Rust adapter has two uses. Run a closed loopback experiment with fictional routes and calls, or collect a small observation with an existing read-only client. Use the [offline topology and RTCP reader](net.md) for saved evidence and the [cloud adapter](cloud-adapter.md) for paginated Entra counts.

```sh
cargo build --offline --locked --bin foxforge
cargo build --offline --locked --features adapter-protocol --bin foxforge-protocol
probe=./target/debug/foxforge-protocol
python3 -IB tests/protocol-adapter.py "$probe"
```

The POSIX test uses temporary client shims and an isolated Python interpreter. It checks exact invocations, malformed and incomplete results, redaction and the offline CLI's corresponding path and receiver-report decisions. The only test traffic is between sockets created by the test process on IPv4 loopback. No real equipment, accounts or vendor clients are exercised.

## Place an isolated test call

```sh
"$probe" --local sip
"$probe" --simulate sip busy
"$probe" --simulate sip missing-ack
"$probe" --simulate sip one-way
```

The adapter binds two pairs of ephemeral UDP sockets on 127.0.0.1 and connects each pair to itself. It exchanges a [SIP](https://www.rfc-editor.org/rfc/rfc3261.html) INVITE and 200 response with SDP offer and answer, sends ACK, sends five 20 ms [PCMU](https://www.rfc-editor.org/rfc/rfc3551) silence frames in each direction over [RTP](https://www.rfc-editor.org/rfc/rfc3550.html), then exchanges BYE and 200. Each delivery must match the expected wire bytes, including dialog fields, sequence numbers, timestamps and payload. A busy response (486) and one-way media block. A missing ACK holds.

This checks local transport and a fixed dialog. It accepts no dial string, outside peer, microphone, arbitrary audio or registration. It cannot establish carrier reachability, call quality or production readiness. Use [directional test results](qos.md) for a real site.

## Inspect local links or exercise a route

```sh
"$probe" --local network
printf 'prefix\tmetric\tpath\tstate\n10.0.0.0/8\t1\tdirect\tup\n10.0.2.0/24\t9\tvxlan\tup\n' |
  "$probe" --simulate route 10.0.2.5
```

Local discovery uses Linux [iproute2 JSON](https://manpages.debian.org/bookworm/iproute2/ip.8.en.html) link details and IPv4 and IPv6 main tables. It counts interfaces, non-loopback links flagged UP and LOWER_UP, recognized tunnel kinds, routes and usable-looking defaults. No active link or no default produces a hold. A count does not establish end-to-end reachability.

The simulation applies a private IPv4 routing table supplied on stdin. Use the exact TSV header above and 1–512 rows within 64 KiB. Supply an aligned RFC 1918 network, metric from 0 through 65535, path of `direct`, `vxlan` or `deny`, and state of `up`, `down` or `pending`. Longest prefix wins, then lowest metric. Missing, denied or down paths block. Ties and pending paths hold unless a tied path blocks. No fallback bypasses a preferred path.

An up path carries one synthetic IPv4/UDP packet over connected loopback sockets. VXLAN adds a synthetic Ethernet frame and [VXLAN header](https://www.rfc-editor.org/rfc/rfc7348.html) with VNI 7. The selected IP appears only in the inner packet. No system route, interface or production tunnel is created or changed.

## Read one approved target

Set `FOXFORGE_APPROVED_HOST` in the launch environment to the approved lowercase DNS name. Select that exact name again on the command line. This is a scope check. Obtain separate authorization and confirm resolution, trust roots and client configuration first. Use a preauthenticated, least-privilege account. No IP literals, ports, URLs, extra flags, credentials or command strings are accepted.

```sh
"$probe" --local kerberos
"$probe" --live netconf switch.example.invalid
```

Replace the fictional name only in an authorized environment. Use trusted absolute PATH directories and an absolute HOME. The adapter starts clients in HOME with a filtered environment. Review their local settings, trust files, credential helpers and caches. Native clients may contact their authentication infrastructure and maintain local logs. Target names can appear in local process lists. XML, JSON and clock parsing use the embedded Python 3 standard-library decoder in isolated mode.

| Selector | Fixed operation and prerequisites |
| --- | --- |
| `ssh` | [OpenSSH](https://man.openbsd.org/ssh) with public-key authentication as the local user, strict existing host keys, no profile, no forwarding. Reads [IOS show clock](https://www.cisco.com/E-Learning/bulk/public/tac/cim/cib/using_cisco_ios_software/cmdrefs/show_clock.htm). A leading star or dot holds. |
| `netconf` | Same SSH restrictions on port 830. Exchanges [NETCONF 1.0](https://www.rfc-editor.org/rfc/rfc6241.html) hellos, requests only [interface names and operational status](https://www.rfc-editor.org/rfc/rfc8343.html) with a subtree filter and closes the session. Checks both RPC IDs and completion. Unknown, testing or no up interfaces hold. |
| `snmp` | [Net-SNMP snmpget](https://www.net-snmp.org/docs/man/snmpcmd.html) with a trusted local v3 authPriv profile, SHA-256 and AES. Reads only sysUpTime.0 in hundredths of a second. |
| `gnmi` | One bounded [gNMIc Subscribe ONCE](https://gnmic.openconfig.net/cmd/subscribe/) stream on port 57400 for [OpenConfig boot-time](https://www.openconfig.net/projects/models/schemadocs/yangdoc/openconfig-system.html). Requires existing files under HOME/.foxforge named ca.pem, client.pem, client.key and gnmi.json containing only an empty JSON object. The client handles [mutual TLS](https://gnmic.openconfig.net/global_flags/). Accepts one protojson update with uintVal or JSON-IETF data. A sync-only reply holds. |
| `kerberos` | Local [MIT klist -s](https://web.mit.edu/kerberos/krb5-latest/doc/user/user_commands/klist.html) checks the ticket cache. Unavailable or expired credentials hold. |
| `ldap` | [OpenLDAP ldapsearch](https://manpages.debian.org/bookworm/ldap-utils/ldapsearch.1.en.html) uses LDAPS with certificate and SAN checks, SASL GSSAPI and a base-only root DSE query for supportedLDAPVersion. Missing version 3 holds. |
| `smb` | [Samba smbclient](https://www.samba.org/samba/docs/current/man-html/smbclient.1.html) connects to NETLOGON with required Kerberos and SMB3 encryption, then quits without listing or opening files. |
| `winrm` | Windows PowerShell 7 via pwsh runs only [Test-WSMan](https://learn.microsoft.com/en-us/powershell/module/microsoft.wsman.management/test-wsman) identification over HTTPS on port 5986 using Kerberos. |

The system clients use their normal protected credential stores. SSH can use SSH_AUTH_SOCK. MIT Kerberos, LDAP and Samba can use KRB5CCNAME. The adapter rejects a missing client, any diagnostic on stderr, unsupported output, a read above 64 KiB or a client runtime over ten seconds. The local lab has one-second socket timeouts.

A valid report uses `foxforge.protocol.v1` with `authorized: false`. Exit 0 requests review, 1 blocks and 2 holds. Exit 64 indicates invalid input or unavailable evidence and produces no report. Keep vendor diagnostics and raw data private. Independently verify real client versions, authorization, scopes and device compatibility before relying on any observation.
