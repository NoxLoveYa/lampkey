#!/usr/bin/env bash
# Before anything is built for an approval: did a run for it die after its commit? Then this one goes on from the
# commit (outputs `id`) and does not check the preset against itself. COMMENT is the id of the approval comment;
# the working tree is main with its history.
source "$(dirname "$0")/lib.sh"

comment="$RUNNER_TEMP/comment.json"
gh api "repos/$GH_REPO/issues/comments/$COMMENT" > "$comment"
code=$(approval_code "$comment")
[[ -n $code ]] || { echo "the comment is not an approval line"; exit 0; }
id=$(published_here | awk -v code="$code" '$1 == code { print $2; exit }')
if [[ -n $id ]]; then
  echo "published already as $id"
  output id "$id"
fi
