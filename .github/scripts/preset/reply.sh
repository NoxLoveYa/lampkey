#!/usr/bin/env bash
# Answers a check on the issue. IN holds what the checking job made, FILES is the address of those files.
source "$(dirname "$0")/lib.sh"

# The files come from a job that ran repository code on the issue's text: regular files of a sane size only.
file() { test -f "$IN/$1" -a ! -L "$IN/$1" && test "$(stat -c %s "$IN/$1")" -le "$2"; }
file report.json 4096
file comment.md 65000
case $(jq -er .status "$IN/report.json") in
  passed) name=checked ;;
  refused) name=needs-fix ;;
  *) echo "unknown status" >&2; exit 1 ;;
esac

now="$RUNNER_TEMP/issue.json"
issue_open "$now" || exit 0
if [[ $(body_sha256 "$now") != "$(jq -er .body_sha256 "$IN/report.json")" ]]; then
  echo "the issue changed meanwhile: its own run answers" >&2
  exit 0
fi
[[ $FILES =~ ^https://github\.com/[A-Za-z0-9._/-]+$ ]]
answer="$RUNNER_TEMP/answer.md"
{ cat "$IN/comment.md"; printf '\n[Picture and files of this check](%s)\n' "$FILES"; } > "$answer"
gh issue comment "$NUMBER" --body-file "$answer"
label preset
label "$name"
