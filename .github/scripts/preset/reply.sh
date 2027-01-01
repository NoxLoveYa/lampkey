#!/usr/bin/env bash
# Answers a check on the issue. IN holds what the checking job made of this issue, FILES is the address of its files.
source "$(dirname "$0")/lib.sh"

[[ -f $IN/report.json ]] || { echo "not checked this time: the next run does"; exit 0; }
# The files come from a job that ran repository code on the issue's text: regular files of a sane size only.
file() { test -f "$IN/$1" -a ! -L "$IN/$1" && test "$(stat -c %s "$IN/$1")" -le "$2"; }
file report.json 4096
file comment.md 65000
case $(jq -er .status "$IN/report.json") in
  passed) name=checked other=needs-fix ;;
  refused) name=needs-fix other=checked ;;
  *) echo "unknown status" >&2; exit 1 ;;
esac

now="$RUNNER_TEMP/issue.json"
issue_open "$now" || exit 0
checked=$(jq -er .body_sha256 "$IN/report.json")
text=$(body_sha256 "$now")
if [[ $text != "$checked" ]]; then
  echo "the issue changed meanwhile: the next run answers" >&2
  exit 0
fi
[[ $FILES =~ ^https://github\.com/[A-Za-z0-9._/-]+$ ]]
answer="$RUNNER_TEMP/answer.md"
{ cat "$IN/comment.md"; printf '\n[Picture and files of this check](%s)\n' "$FILES"; } > "$answer"
# A run again after one that died before the labels: an answer that links these files is there, and not said twice.
# Only the last two pages are read: a thread is as long as a stranger likes, and every page is a request.
last=$(jq -r '[((.comments // 0) + 99) / 100 | floor, 1] | max' "$now")
said=
for ((page = last > 1 ? last - 1 : 1; page <= last; page++)); do
  said+=$(gh api "repos/$GH_REPO/issues/$NUMBER/comments?per_page=100&page=$page" \
    --jq ".[] | select(.user.login == \"$bot\") | .body")
done
if [[ $said != *"($FILES)"* ]]; then
  posted=$(gh api "repos/$GH_REPO/issues/$NUMBER/comments" -F body=@"$answer" --jq .id)
  # An edit made since the text was read is older than this answer, and no run would check it: the answer goes again,
  # also when the text cannot be read.
  if ! gh api "repos/$GH_REPO/issues/$NUMBER" > "$now" || ! text=$(body_sha256 "$now") || [[ $text != "$checked" ]]; then
    gh api -X DELETE "repos/$GH_REPO/issues/comments/$posted"
    echo "the issue changed or could not be read: the next run answers" >&2
    exit 0
  fi
fi
label "preset,$name"
unlabel "$other"
