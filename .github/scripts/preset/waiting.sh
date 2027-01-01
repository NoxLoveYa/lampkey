#!/usr/bin/env bash
# Which presets a run checks (docs/PRESETS.md 9.2). ASKED, by hand: the number of one issue, checked whatever it is.
# Output `issues`: at most 3 as `[{"number":3,"id":"I_…"}]`; `more`: `true` when others wait too, and the workflow then
# asks for another run. It reads no text of an issue.
#
# Waiting: open, labelled `preset`, not `published` or locked, and never answered by the bot or its text edited since
# the bot's last answer (for a labelled one with no answer among its last 100 comments: since the oldest of those).
# The one waiting longest goes first, one an author: one account cannot hold up everyone.
source "$(dirname "$0")/lib.sh"

more=false
if [[ -n ${ASKED:-} ]]; then
  [[ $ASKED =~ ^[0-9]+$ ]]
  found=$(gh api "repos/$GH_REPO/issues/$ASKED")
  picked=$(jq -c '[{number, id: .node_id}]' <<< "$found")
else
  # Two lists in one request. `old`: the oldest that no answer has labelled, so each is reached in the end however many
  # are open. It is a search, whose index may be behind. `new`: the last touched, from the repository's own issues, so
  # that one shared or edited a moment ago is there.
  fields='nodes { ... on Issue { number id author { login } createdAt lastEditedAt locked
    labels(first: 20) { nodes { name } } comments(last: 100) { nodes { createdAt author { __typename login } } } } }'
  old="repo:$GH_REPO is:issue is:open label:preset -label:published -label:checked -label:needs-fix sort:created-asc"
  found=$(gh api graphql -f old="$old" -f owner="${GH_REPO%/*}" -f name="${GH_REPO#*/}" \
    -f query="query(\$old: String!, \$owner: String!, \$name: String!) {
      old: search(type: ISSUE, query: \$old, first: 100) { $fields }
      new: repository(owner: \$owner, name: \$name) {
        issues(first: 100, states: OPEN, labels: [\"preset\"], orderBy: {field: UPDATED_AT, direction: DESC}) { $fields }
      } }")
  result=$(jq -c '
    [.data.old.nodes[], .data.new.issues.nodes[]] | unique_by(.number)
    | map(select((.locked | not) and all(.labels.nodes[]; .name != "published"))
        | ([.comments.nodes[] | select(.author.__typename == "Bot" and .author.login == "github-actions")
            | .createdAt] | max) as $answered
        # Labelled, so answered once: an answer that is not among these comments is older than all of them.
        | (if $answered == null and any(.labels.nodes[]; .name == "checked" or .name == "needs-fix")
           then ([.comments.nodes[].createdAt] | min) // .createdAt else $answered end) as $known
        | select($known == null or (.lastEditedAt // "") > $known)
        | {number, id, by: .author.login, since: (if $known == null then .createdAt else .lastEditedAt end)})
    | length as $waiting
    | sort_by(.since, .number)
    | reduce .[] as $issue ([]; if any(.[]; .by == $issue.by) then . else . + [$issue] end)
    | .[:3] | {issues: map({number, id}), more: ($waiting > length)}' <<< "$found")
  picked=$(jq -c .issues <<< "$result")
  more=$(jq -r .more <<< "$result")
fi
echo "to check: $picked, more waiting: $more"
output issues "$picked"
output more "$more"
