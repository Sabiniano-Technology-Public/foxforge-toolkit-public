# Assess a wave of remote-work changes

Start with a rollout roster and a separate test log. Reconcile who is in scope before counting completed setups. Use aliases for sites and waves. Keep customer records, names, addresses, secrets and call data out of the file.

```sh
foxforge infra demo > demo.local.html
foxforge infra assess < fixtures/infra-pilot.tsv
foxforge infra assess --format html < fixtures/infra-block.tsv > failed.local.html
```

The last command returns 1 **and writes the report**. Save each report locally. Inspect the exit code before forwarding or using output. If an invocation fails with 64, discard its output. The HTML is a standalone document with inline CSS, no scripts, remote assets or server. The demo command returns 0 when generation succeeds. Its tabs show independent fictional scenarios.

## Evidence format

Use UTF-8 tab-separated text, one header and one line per distinct site. Files may use LF or CRLF. Limit input to 64 KiB and 256 sites. See [an example](../fixtures/infra-hold.tsv).

- Header fields in order are `foxinfra-v1`, wave ID, expected sites, expected people.
- Each site row has the site ID, planned people, verified people and six results in this exact order.
- Each result must be `pass`, `pending` or `fail`. Use pending for an unknown result.
- IDs start with a lowercase ASCII letter and contain at most 32 lowercase ASCII letters, digits or hyphens in total. Counts are canonical unsigned decimal 32-bit integers. Only verified counts may be zero.

| Check | What to confirm |
| --- | --- |
| Network | A user device reaches its required service over the approved connection |
| Sign-in | The user can authenticate and open the application |
| Inbound | An incoming test call reaches the correct desk |
| Outbound | An outgoing call has two-way audio |
| Rollback | A named owner has tested the recovery path |
| Support | The team has the handoff and escalation plan |

A failed check blocks (1), even with a full headcount. Pending checks, missing sites or people hold (2). Complete evidence requests human review (0). Unknown fields, duplicate sites, impossible totals and malformed input are errors (64). A missing field is malformed, whereas a missing row leaves the wave on hold. JSON includes both scope totals and site results. All assessments set `authorized` to false.

This tool checks the supplied counts and outcomes. It cannot verify identities, unique employees across sites, freshness or authenticity. Match the wave ID and site list against the approved plan. In the [FOX Framework](https://github.com/Sabiniano-Technology-Public/FOX-Framework-Public), attach the report to a review task and record the decision, reviewer and recovery owner separately.

## Include saved link and call observations

Use the [QoS guide](../docs/qos.md) to prepare a sanitized Meraki device history and test calls. Supply the intended UTC window and map each file to a site in the roster. Check these associations independently. FoxForge cannot recover identities from a redacted file.

```sh
foxforge infra assess --format html \
  --meraki north 2026-01-01T00:00:00Z 2026-01-01T00:02:00Z examples/qos/meraki.json \
  --calls south examples/qos/calls.tsv < fixtures/infra-pilot.tsv > review.local.html
```

The example exits 1 because the outbound test at south failed. You can repeat the two options for up to 32 local files. Meraki device intervals constrain Network. Call tests constrain Inbound and Outbound separately. Missing coverage or a missing call direction changes a pass to pending. Any observed failure takes precedence. Successful readings never clear pending or failed roster results. The same rules apply to HTML and JSON. An unknown site, unreadable file or malformed input rejects the whole report.
