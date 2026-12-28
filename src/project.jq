def flag: if type == "boolean" then . else error("missing flag") end;
def label_text:
  if type != "string" or length == 0 or test("[[:cntrl:]\\\\]")
  then error("unsupported context name") else . end;

if (.errors | length) > 0 then error("partial response") else .data.repository end
| . as $repo
| .pullRequest as $pr
| $pr.commits.nodes[0].commit as $commit
| (if $commit.statusCheckRollup == null then
     {totalCount: 0, pageInfo: {hasNextPage: false}, nodes: []}
   else $commit.statusCheckRollup.contexts end) as $checks
| if $commit.oid == null or ($checks.nodes | type) != "array"
  then error("missing evidence") else . end
| (["foxforge-v1", $repo.nameWithOwner, $pr.number, $pr.headRefOid, $pr.state,
    ($pr.isDraft | flag), $pr.mergeable, $pr.mergeStateStatus,
    ($pr.reviewDecision // "NONE"), $commit.oid, $checks.totalCount,
    ($checks.pageInfo.hasNextPage | flag)],
   ($checks.nodes[] |
    if .__typename == "CheckRun" then
      ["check", (.name | label_text),
       (if .status == "COMPLETED" then (.conclusion // "PENDING") else "PENDING" end),
       (.isRequired | flag)]
    elif .__typename == "StatusContext" then
      ["status", (.context | label_text), .state, (.isRequired | flag)]
    else error("unknown context") end))
| @tsv
