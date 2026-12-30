# Shared by the preset bot's steps (docs/PRESETS.md 9). The caller sets GH_TOKEN, GH_REPO, NUMBER and ISSUE_ID.
# Nothing here puts a text of the issue or of a comment into a command: texts are compared and handed over in files.
set -euo pipefail

bot='github-actions[bot]'

# Takes a label off. "Not on the issue" and "the issue is gone" are fine; any other failure of the API is not.
unlabel() {
  local out
  if ! out=$(gh api -X DELETE "repos/$GH_REPO/issues/$NUMBER/labels/$1" 2>&1); then
    case $out in
      *"HTTP 404"* | *"HTTP 410"*) ;;
      *) echo "$out" >&2; return 1 ;;
    esac
  fi
}

label() { gh issue edit "$NUMBER" --add-label "$1"; }

# The issue as it is now, into the file $1. False when it is gone, moved, closed or locked: then nothing is said on
# it and nothing published from it. A failure of the API ends the step.
issue_open() {
  local out
  if ! out=$(gh api "repos/$GH_REPO/issues/$NUMBER" 2>&1); then
    case $out in
      *"HTTP 404"* | *"HTTP 410"*) echo "the issue is gone" >&2; return 1 ;;
      *) echo "$out" >&2; exit 1 ;;
    esac
  fi
  printf '%s\n' "$out" > "$1"
  jq -e --arg repo "/repos/$GH_REPO" --arg id "$ISSUE_ID" \
    '(.repository_url | endswith($repo)) and (.id | tostring) == $id and .state == "open" and .locked == false' \
    "$1" > /dev/null || { echo "the issue is closed, locked or moved" >&2; return 1; }
}

body_sha256() { jq -j '.body // ""' "$1" | sha256sum | cut -d' ' -f1; }

has_label() { jq -e --arg name "$2" 'any(.labels[]; .name == $name)' "$1" > /dev/null; }

# Whether an account may approve: write access or more. $1 is a login.
may_write() {
  local permission
  # A failure of the API is no answer: the step ends, also where the caller asks in a condition.
  permission=$(gh api "repos/$GH_REPO/collaborators/$1/permission" --jq .permission) || exit 1
  [[ $permission == admin || $permission == write ]]
}

# What main (origin/main) holds that the bot committed for this issue: one `<digest> <kind>/<slug>` line for each
# preset file that is still there.
published_here() {
  local commit path
  for commit in $(git log --format=%H --author='github-actions\[bot\]' --extended-regexp \
    --grep="^feat: the shared preset [a-z0-9-]+ \(#$NUMBER\)$" origin/main); do
    for path in $(git diff-tree --no-commit-id --name-only -r --diff-filter=A "$commit" -- presets); do
      if git cat-file -e "origin/main:$path" 2> /dev/null; then
        printf '%s %s\n' "$(git cat-file blob "origin/main:$path" | sha256sum | cut -d' ' -f1)" \
          "$(sed -E 's#^presets/(.*)\.json$#\1#' <<< "$path")"
      fi
    done
  done
}

# The code of an approval comment: the comment is the one line `/approve <64 hex digits>`. Empty otherwise.
approval_code() {
  local body
  body=$(jq -j '.body' "$1" | tr -d '\r')
  body=${body#"${body%%[![:space:]]*}"}
  body=${body%"${body##*[![:space:]]}"}
  if [[ $body =~ ^/approve\ ([0-9a-f]{64})$ ]]; then echo "${BASH_REMATCH[1]}"; fi
}

output() { echo "$1=$2" >> "$GITHUB_OUTPUT"; }
