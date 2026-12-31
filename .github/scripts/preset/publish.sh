#!/usr/bin/env bash
# The one step that writes to main. It runs no code of the repository on the issue: what the checking job made is
# taken only as data. The commit is made first; then everything is asked of GitHub again, and the push follows at once.
#
# IN holds the checked files, BASE is the commit of main they were checked against (checked out here), COMMENT the id
# of the approval comment, FILES the address of the checked files. GITHUB_EVENT_PATH is the event of that comment.
# Output `result`: `published` (with `id` and `sha`), `moved` (main went on: check again) or `none`.
source "$(dirname "$0")/lib.sh"

none() { echo "$1" >&2; output result none; exit 0; }

published() { output result published; output id "$1"; output sha "$2"; }

# A run that died after its push: the bot's commit is there, so this one goes on from that record, whatever the issue
# and the comment say by now. A preset that was removed or changed since is not put back.
git fetch -q origin main
record=$(record_of)
if [[ -n $record ]]; then
  read -r _ path sha <<< "$record"
  as_published "$path" "$sha" || none "the preset of this issue was published and removed or changed since"
  published "$(id_of "$path")" "$sha"
  exit 0
fi

# The files of a job that ran repository code on a stranger's text: these four at most, regular files of a sane size.
file() { test -f "$IN/$1" -a ! -L "$IN/$1" && test "$(stat -c %s "$IN/$1")" -le "$2"; }
names=$(ls -A "$IN")
while IFS= read -r name; do
  case $name in
    report.json | comment.md | preset.json | preview.svg) ;;
    *) echo "unexpected file: $name" >&2; exit 1 ;;
  esac
done <<< "$names"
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
    checked=$(jq -er .body_sha256 "$IN/report.json")
    text=$(body_sha256 "$now")
    [[ $text == "$checked" ]] || none "the issue changed meanwhile: its own check answers"
    unlabel approved
    if [[ $status == refused ]]; then
      unlabel checked
      label needs-fix
    else
      unlabel needs-fix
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

moved() { echo "main moved since the check" >&2; output result moved; exit 0; }
head=$(git rev-parse origin/main)
[[ $head == "$BASE" ]] || moved

# The commit, with the bot's record of it: the issue, the approval, the file and its digest.
head=$(git rev-parse HEAD)
[[ $head == "$BASE" ]]
[[ $ISSUE_ID =~ ^[0-9]+$ && $COMMENT =~ ^[0-9]+$ ]]
path="presets/$kind/$slug.json"
test ! -e "$path" -a ! -L "$path" -a ! -L "presets/$kind"
cp "$IN/preset.json" "$path"
git config user.name "$bot"
git config user.email "41898282+$bot@users.noreply.github.com"
git add -- "$path"
git commit -q -m "feat: the shared preset $slug (#$NUMBER)" -m "Preset-Issue: $ISSUE_ID
Preset-Approval: $COMMENT
Preset-Path: $path
Preset-SHA256: $sha256"

# Everything is asked of GitHub again: the history first (it has many pages), then the comment, the permission and the
# issue, one request each, and the push. What is done after its request comes too late.

# Closed, locked or moved since the approval withdraws it, also when it is open again.
since=$(jq -er .comment.created_at "$GITHUB_EVENT_PATH")
withdrawn=$(gh api --paginate "repos/$GH_REPO/issues/$NUMBER/events" \
  --jq '.[] | select(.event == "closed" or .event == "locked" or .event == "transferred") | .created_at')
for at in $withdrawn; do
  [[ $at < $since ]] || none "the issue was closed, locked or moved after the approval"
done

# The approval still stands: the comment is the one that started this run, by the same person, not edited, names this
# file, and its author may write.
comment="$RUNNER_TEMP/comment.json"
if ! out=$(gh api "repos/$GH_REPO/issues/comments/$COMMENT" 2>&1); then
  case $out in
    *"HTTP 404"* | *"HTTP 410"*) none "the approval was taken back: the comment is gone" ;;
    *) echo "$out" >&2; exit 1 ;;
  esac
fi
printf '%s\n' "$out" > "$comment"
jq -e --slurpfile event "$GITHUB_EVENT_PATH" --argjson id "$COMMENT" --arg url "/repos/$GH_REPO/issues/$NUMBER" \
  '$event[0].comment as $then
    | .id == $id and $then.id == $id and .body == $then.body and .user.id == $then.user.id
    and .user.type == "User" and .performed_via_github_app == null
    and .created_at == .updated_at and (.issue_url | endswith($url))' \
  "$comment" > /dev/null || none "the approval comment was edited, or is not a person's"
[[ $(approval_code "$comment") == "$sha256" ]] || none "the approval comment names another version"
may_write "$(jq -er .user.login "$comment")" || none "the approver may not write"

# The issue last, as it is now; then the push.
issue_open "$now" || none "the issue was withdrawn"
! has_label "$now" published || none "the preset of this issue is published already"
checked=$(jq -er .body_sha256 "$IN/report.json")
text=$(body_sha256 "$now")
[[ $text == "$checked" ]] || none "the text of the issue changed: its own check answers"
# Never rebased: the names, the sameness and the room were checked on BASE. The lease refuses a main that is no longer
# BASE, also one taken back to an older commit.
if ! git push -q --force-with-lease="main:$BASE" origin HEAD:main; then
  git fetch -q origin main
  head=$(git rev-parse origin/main)
  [[ $head != "$BASE" ]] || { echo "the push failed" >&2; exit 1; }
  moved
fi
label approved
published "$kind/$slug" "$sha256"
