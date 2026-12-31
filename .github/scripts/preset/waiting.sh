#!/usr/bin/env bash
# Which presets a run checks (docs/PRESETS.md 9.2). ASKED, by hand: the number of one issue, checked whatever it is.
# Output `issues`: at most 3 as `[{"number":3,"id":"I_…"}]`. It reads no text of an issue.
#
# Waiting: open, labelled `preset`, not `published` or locked, and never answered by the bot or its text edited since
# the bot's last answer. The one waiting longest goes first, one an author: one account cannot hold up everyone.
source "$(dirname "$0")/lib.sh"

if [[ -n ${ASKED:-} ]]; then
  [[ $ASKED =~ ^[0-9]+$ ]]
  found=$(gh api "repos/$GH_REPO/issues/$ASKED")
  picked=$(jq -c '[{number, id: .node_id}]' <<< "$found")
else
  # Two lists in one request. `old`: the oldest that no answer has labelled, so each is reached in the end however many
  # are open. `new`: the last touched, so that what is new or edited is seen at once.
  fields='nodes { ... on Issue { number id author { login } createdAt lastEditedAt locked
    labels(first: 20) { nodes { name } } comments(last: 100) { nodes { createdAt author { __typename login } } } } }'
  open="repo:$GH_REPO is:issue is:open label:preset -label:published"
  found=$(gh api graphql -f old="$open -label:checked -label:needs-fix sort:created-asc" -f new="$open sort:updated-desc" \
    -f query="query(\$old: String!, \$new: String!) {
      old: search(type: ISSUE, query: \$old, first: 100) { $fields }
      new: search(type: ISSUE, query: \$new, first: 100) { $fields } }")
  picked=$(jq -c '
    [.data.old.nodes[], .data.new.nodes[]] | unique_by(.number)
    | map(select((.locked | not) and all(.labels.nodes[]; .name != "published"))
        | ([.comments.nodes[] | select(.author.__typename == "Bot" and .author.login == "github-actions")
            | .createdAt] | max) as $answered
        | select($answered == null or (.lastEditedAt // "") > $answered)
        | {number, id, by: .author.login, since: (if $answered == null then .createdAt else .lastEditedAt end)})
    | sort_by(.since, .number)
    | reduce .[] as $issue ([]; if any(.[]; .by == $issue.by) then . else . + [$issue] end)
    | .[:3] | map({number, id})' <<< "$found")
fi
echo "to check: $picked"
output issues "$picked"
