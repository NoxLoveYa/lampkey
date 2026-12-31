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

# The bot's record of what it published for this issue, from the commit on main (origin/main): `<approval comment>
# <path> <digest>`, empty when there is none. An issue publishes one preset, so there is one at most.
record_of() {
  local line
  line=$(git log -n 1 --author='github-actions\[bot\]' --grep="^Preset-Issue: $ISSUE_ID\$" \
    --format='%(trailers:key=Preset-Approval,valueonly,separator=%x20) %(trailers:key=Preset-Path,valueonly,separator=%x20) %(trailers:key=Preset-SHA256,valueonly,separator=%x20)' \
    origin/main)
  [[ -z $line ]] || [[ $line =~ ^[0-9]+\ presets/(profile|effect)/[a-z0-9-]{1,48}\.json\ [0-9a-f]{64}$ ]] ||
    { echo "the record of this issue on main cannot be read" >&2; exit 1; }
  printf '%s' "$line"
}

# Whether the file of a record is still on main as it was published.
as_published() {
  git cat-file -e "origin/main:$1" 2> /dev/null &&
    [[ $(git cat-file blob "origin/main:$1" | sha256sum | cut -d' ' -f1) == "$2" ]]
}

# `<kind>/<slug>` of the path of a record.
id_of() { local id=${1#presets/}; echo "${id%.json}"; }

# The code of an approval comment: the comment is the one line `/approve <64 hex digits>`. Empty otherwise.
approval_code() {
  local body
  body=$(jq -j '.body' "$1" | tr -d '\r')
  body=${body#"${body%%[![:space:]]*}"}
  body=${body%"${body##*[![:space:]]}"}
  if [[ $body =~ ^/approve\ ([0-9a-f]{64})$ ]]; then echo "${BASH_REMATCH[1]}"; fi
}

output() { echo "$1=$2" >> "$GITHUB_OUTPUT"; }
