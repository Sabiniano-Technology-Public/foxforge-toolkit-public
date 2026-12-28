# Check a topology and a saved RTCP receiver report

These commands review fictional or redacted evidence offline. They do not discover devices, capture traffic, place calls, alter links or authorize changes.

```sh
foxforge net map < examples/net/topology.tsv > network.dot
foxforge net path desk-1 voice-1 < examples/net/topology.tsv
foxforge net rtcp 8000 < examples/net/receiver.hex
```

## Link map and path

The [topology](../examples/net/topology.tsv) is UTF-8 TSV with exactly three columns, `from`, `to` and `state`. Use one row per undirected link. A link is `up`, `down` or `pending`. Each endpoint is a role followed by a hyphen and a number from 1 to 9999 without leading zeros. Use roles `desk`, `pc`, `poe`, `meraki`, `vpn`, `voice`, `app`, `router`, `switch`, `ap`, `gateway` or `wan`. Keep addresses and customer hostnames out of the file. The limits are 256 nodes, 1,024 edges and 64 KiB. Self-links, duplicate pairs and unexpected fields are errors.

**Map** generates a Graphviz DOT document with a labeled line per link. A solid line means up, dashed means down and dotted means pending. Exit 0 means the document was generated. Rendering it in Graphviz is optional.

**Path** reports a minimum-hop path using only confirmed up links. It searches in breadth-first order and uses lexical order to resolve ties. The example returns `desk-1 → poe-1 → meraki-1 → vpn-1 → voice-1`. If only a possible route through pending links exists, the report holds. With no possible route it blocks. Either case returns an empty path. Both requested endpoints must exist and be distinct. Check the actual routing policy, direction, firewall rules and endpoint reachability separately. The graph models supplied links only.

## Isolated RTCP report

The [hex example](../examples/net/receiver.hex) represents a single sanitized RTCP v2 receiver report as defined by [RFC 3550 sections 6.4.1 and 6.4.2](https://www.rfc-editor.org/rfc/rfc3550#section-6.4.2). Supply the actual RTP timestamp clock in Hz for the reported media. The supported range is 1,000 to 384,000. Use only reports where every block shares that clock. An incorrect clock changes jitter calculations.

- Submit one unpadded packet of type 201, with no extensions, in network byte order. Use one eight-digit hex word per 32 bits, separated by ASCII whitespace. The length and count must match exactly. Do not submit packet captures, compound packets or media data.
- Before import, zero the reporter SSRC, replace source SSRCs with sequential aliases beginning at 1 and zero every extended sequence number, LSR and DLSR. Retain only the header and the loss and jitter fields. The parser enforces those redactions.
- Each block reports `loss_floor_percent` from the eight-bit loss fraction, signed 24-bit `cumulative_lost` and `jitter_ms` from timestamp ticks. The example has a loss floor of 0.390625%, cumulative loss of 3 and 80 ticks at 8,000 Hz, or 10 ms. Cumulative counts can be negative after duplicates.
- An empty report holds. A loss byte of 2 holds because truncation places the true interval across the 1% target. At 3 or higher, or at 30 ms jitter or higher, the review blocks. A receiver can miss a source entirely during a total outage. Confirm source coverage independently.

Path and receiver reports return JSON. Exit 0 requests human review, 1 blocks, 2 holds and 64 signals invalid input. No result proves one-way delay or two-way audio. Pair these observations with [QoS and call evidence](qos.md).
