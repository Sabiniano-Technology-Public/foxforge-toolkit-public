# Review Meraki MS switch QoS rules

Use this check to find duplicate selectors and rules that could assign different DSCP actions to the same packet. For measured latency, loss and jitter, use [uplink history](qos.md).

```sh
foxforge qos rules < examples/net/rules.json
```

The [fictional export](../examples/net/rules.json) contains two UDP rules with disjoint destination ranges and a TCP rule. One marks DSCP 46, one sets DSCP 0 and one trusts the arriving tag. Change `20000-21000` to `19000-21000` to see a hold. The first two rules can both match UDP destination port 19000 on VLAN 100 with source port 5000. The report identifies that pair as `[1,2]`.

## Prepare the input

Use one saved array from Cisco's [Get Network Switch QoS Rules](https://developer.cisco.com/meraki/api-v1/get-network-switch-qos-rules/). Remove IDs or replace each with a unique fictional decimal string. Redact sensitive selectors consistently, preserving equality and ranges for comparisons. Check that all rows describe one network before importing. Never commit real exports.

| Field | Accepted value in the offline importer |
| --- | --- |
| `vlan` | Required. Integer 1–4094, or `null` for all VLANs. |
| `protocol` | Required. `"ANY"`, `"TCP"` or `"UDP"`. |
| `dscp` | Required. Integer 0–63 to set the tag, or `-1` to trust the incoming value. |
| `srcPort`, `dstPort` | Optional TCP or UDP port, integer 1–65535. |
| `srcPortRange`, `dstPortRange` | Optional inclusive decimal range string such as `"70-80"`. Both bounds must be valid ports in ascending or equal order. |
| `id` | Optional unique string of 1–32 decimal digits. Discarded after duplicate validation. |

Missing and null port fields mean unrestricted unless a corresponding selector is present. For `ANY`, omit all port fields or use nulls. The importer rejects unknown fields, duplicate keys, nested values, escapes, leading zeros on numbers or range bounds, non-integers and inputs over 64 KiB or 512 rules. These are FoxForge limits. All input and output stay local.

## Interpret the report

The `foxforge.meraki-rules.v1` summary contains counts and the first relevant pair of **one-based input positions**. It omits rule identifiers, VLAN numbers and port values. `distinct_vlans` counts explicit VLANs. `source_limited` and `destination_limited` count unambiguous rules that restrict the corresponding port. `trust`, `mark_zero` and `mark_46` count selected actions. Other DSCP values remain valid.

- **0 review_required** means the nonempty array passed these checks. Verify DSCP-to-CoS mappings, rule order and site policy separately.
- **2 hold** means the list is empty or there is an issue to inspect. `ambiguous` counts rules specifying both a port and range on the same side. FoxForge validates both but skips these rules during pair comparison. `duplicate_pairs` counts equivalent selectors with identical actions. `action_overlaps` counts intersecting selectors with differing actions. Overlap may be intentional.
- **64 invalid input** means the export or invocation was rejected. No summary was produced.

Cisco describes [how switches process these rules](https://documentation.meraki.com/Switching/MS_-_Switches/Operate_and_Maintain/How-Tos/MS_Switch_Quality_of_Service_Defined). Processing order is a [separate API resource](https://developer.cisco.com/meraki/api-v1/api-index/). Input positions cannot establish priority. This check reads no live settings, predicts no queue assignment and grants no change authorization.
