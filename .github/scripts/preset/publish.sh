#!/usr/bin/env bash
# The one step that writes to main. It runs no code of the repository on the issue: what the checking job made is
# taken only as data, and everything is asked of GitHub again right before the push.
#
# IN holds the checked files, BASE is the commit of main they were checked against (checked out here), COMMENT the id
# of the approval comment, FILES the address of the checked files. Output `result`: `published` (with `id`), `moved`
# (main went on: check again) or `none`.
source "$(dirname "$0")/lib.sh"

none() { echo "$1" >&2; output result none; exit 0; }

# The files of a job that ran repository code on a stranger's text: these four at most, regular files of a sane size.
file() { test -f "$IN/$1" -a ! -L "$IN/$1" && test "$(stat -c %s "$IN/$1")" -le "$2"; }
while IFS= read -r name; do
  case $name in
    report.json | comment.md | preset.json | preview.svg) ;;
    *) echo "unexpected file: $name" >&2; exit 1 ;;
  esac
done < <(ls -A "$IN")
file report.json 4096
file comment.md 65000
status=$(jq -er .status "$IN/report.json")
now="$RUNNER_TEMP/issue.json"

case $status in
  withdrawn)
    if issue_open "$now"; then unlabel approved; fi
    none "nothing to publish: $(cat "$IN/comment.md")" ;;
  refused | recheck)
    issue_open "$now" || none "not said: the issue takes no replies"
    [[ $(body_sha256 "$now") == "$(jq -er .body_sha256 "$IN/report.json")" ]] ||
      none "the issue changed meanwhile: its own check answers"
    unlabel approved
    if [[ $status == refused ]]; then
      unlabel checked
      label needs-fix
    else
      label checked
    fi
    [[ $FILES =~ ^https://github\.com/[A-Za-z0-9._/-]+$ ]]
    answer="$RUNNER_TEMP/answer.md"
    { cat "$IN/comment.md"; printf '\n[Picture and files of this check](%s)\n' "$FILES"; } > "$answer"
    gh issue comment "$NUMBER" --body-file "$answer"
    none "not published: $status" ;;
  passed) ;;
  *) echo "unknown status" >&2; exit 1 ;;
esac

kind=$(jq -er .kind "$IN/report.json")
slug=$(jq -er .slug "$IN/report.json")
sha256=$(jq -er .sha256 "$IN/report.json")
[[ $kind == profile || $kind == effect ]]
[[ $slug =~ ^[a-z0-9-]{1,48}$ ]]
[[ $sha256 =~ ^[0-9a-f]{64}$ ]]
file preset.json 65536
[[ $(sha256sum < "$IN/preset.json" | cut -d' ' -f1) == "$sha256" ]]
jq -e --arg kind "$kind" '.kind == $kind and (.layers | type == "array")' "$IN/preset.json" > /dev/null

# A run that died after its push: the commit is there, so this one goes on from it, whatever the issue says by now.
git fetch -q origin main
here=$(published_here)
id=$(awk -v code="$sha256" '$1 == code { print $2; exit }' <<< "$here")
if [[ -n $id ]]; then
  output result published
  output id "$id"
  exit 0
fi

# The approval still stands: the comment is there, was not edited, names this file and is of someone who may write.
comment="$RUNNER_TEMP/comment.json"
if ! out=$(gh api "repos/$GH_REPO/issues/comments/$COMMENT" 2>&1); then
  case $out in
    *"HTTP 404"* | *"HTTP 410"*) none "the approval was taken back: the comment is gone" ;;
    *) echo "$out" >&2; exit 1 ;;
  esac
fi
printf '%s\n' "$out" > "$comment"
jq -e --arg url "/repos/$GH_REPO/issues/$NUMBER" '.created_at == .updated_at and (.issue_url | endswith($url))' \
  "$comment" > /dev/null || none "the approval comment was edited"
[[ $(approval_code "$comment") == "$sha256" ]] || none "the approval comment names another version"
may_write "$(jq -er .user.login "$comment")" || none "the approver may not write"

# The issue, as it is now.
issue_open "$now" || none "the issue was withdrawn"
! has_label "$now" published || none "the preset of this issue is published already"
[[ $(body_sha256 "$now") == "$(jq -er .body_sha256 "$IN/report.json")" ]] ||
  none "the text of the issue changed: its own check answers"
# Closed, locked or moved since the approval withdraws it, also when it is open again.
since=$(jq -er .created_at "$comment")
withdrawn=$(gh api --paginate "repos/$GH_REPO/issues/$NUMBER/events" \
  --jq '.[] | select(.event == "closed" or .event == "locked" or .event == "transferred") | .created_at')
for at in $withdrawn; do
  [[ $at < $since ]] || none "the issue was closed, locked or moved after the approval"
done

if [[ -n $here ]]; then
  gh issue comment "$NUMBER" --body "Not published: this issue published a preset already. A new one needs a new issue."
  none "another preset of this issue is on main"
fi
if [[ $(git rev-parse origin/main) != "$BASE" ]]; then
  echo "main moved since the check" >&2
  output result moved
  exit 0
fi

label approved
path="presets/$kind/$slug.json"
test ! -e "$path" -a ! -L "$path" -a ! -L "presets/$kind"
cp "$IN/preset.json" "$path"
git config user.name "$bot"
git config user.email "41898282+$bot@users.noreply.github.com"
git add -- "$path"
git commit -q -m "feat: the shared preset $slug (#$NUMBER)"
# Never rebased: the names, the sameness and the room were checked on BASE.
if ! git push -q origin HEAD:main; then
  git fetch -q origin main
  if [[ $(git rev-parse origin/main) != "$BASE" ]]; then
    output result moved
    exit 0
  fi
  echo "the push failed" >&2
  exit 1
fi
output result published
output id "$kind/$slug"
