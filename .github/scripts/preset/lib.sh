# Shared by the preset bot's steps (docs/PRESETS.md 9). The caller sets GH_TOKEN, GH_REPO, NUMBER and ISSUE_ID.
# Nothing here puts a text of the issue or of a comment into a command: texts are compared and handed over in files.
set -euo pipefail
# A command that fails inside $(...) ends the step too: bash does not carry -e into it by itself, and a failed `gh`
# or `git` would read as an empty answer.
shopt -s inherit_errexit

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
# it and nothing published from it. A failure of the API ends the step. ISSUE_ID is its id or its node id.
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
    '(.repository_url | endswith($repo)) and ([(.id | tostring), .node_id] | index($id) != null)
      and .state == "open" and .locked == false' \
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

# The bot's record of what it published for this issue: `<approval comment> <path> <digest>`, empty when there is none.
# Only a commit counts that stands on the first-parent line of main (origin/main), that the bot wrote and committed (a
# merged branch or a rebased pull request can carry any message), with one of each trailer, and that added that very
# file. An issue publishes one preset: two such commits end the step, as does any error of git.
record_of() {
  local me="$bot <41898282+$bot@users.noreply.github.com>" trailers= name commits commit said added digest found=
  local record="^$ISSUE_ID\|([0-9]+)\|(presets/(profile|effect)/[a-z0-9-]{1,48}\.json)\|([0-9a-f]{64})$"
  for name in Issue Approval Path SHA256; do
    trailers+="${trailers:+|}%(trailers:key=Preset-$name,valueonly,separator=%x2C)"
  done
  commits=$(git log --first-parent --format=%H --grep="^Preset-Issue: $ISSUE_ID\$" origin/main) || exit 1
  for commit in $commits; do
    said=$(git show -s --format='%an <%ae>, %cn <%ce>' "$commit") || exit 1
    [[ $said == "$me, $me" ]] || continue
    said=$(git show -s --format="$trailers" "$commit") || exit 1
    [[ $said =~ $record ]] || continue
    local approval=${BASH_REMATCH[1]} path=${BASH_REMATCH[2]} sha=${BASH_REMATCH[4]}
    added=$(git diff-tree --no-commit-id --name-status --no-renames -r "$commit" -- "$path") || exit 1
    [[ $added == "A"$'\t'"$path" ]] || continue
    digest=$(git cat-file blob "$commit:$path" | sha256sum) || exit 1
    [[ ${digest%% *} == "$sha" ]] || continue
    [[ -z $found ]] || { echo "two commits on main record a preset for this issue" >&2; exit 1; }
    found="$approval $path $sha"
  done
  printf '%s' "$found"
}

# Whether the file of a record is still on main as it was published. An error of git ends the step, also where the
# caller asks in a condition.
as_published() {
  local there digest
  there=$(git ls-tree origin/main -- "$1") || exit 1
  [[ -n $there ]] || return 1
  digest=$(git cat-file blob "origin/main:$1" | sha256sum) || exit 1
  [[ ${digest%% *} == "$2" ]]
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
