#!/usr/bin/env bash
# Whether the comment that started a run approves anything: output `ok`. SENDER wrote it, COMMENT is its id. A
# stranger's comment is passed over in silence.
source "$(dirname "$0")/lib.sh"

if ! may_write "$SENDER"; then
  echo "$SENDER may not approve" >&2
  exit 0
fi
comment="$RUNNER_TEMP/comment.json"
gh api "repos/$GH_REPO/issues/comments/$COMMENT" > "$comment"
if [[ -z $(approval_code "$comment") ]]; then
  gh issue comment "$NUMBER" --body "To publish a preset, post the line from its latest check alone, as a new comment: \`/approve\` and the 64 characters after it."
  exit 0
fi
output ok true
