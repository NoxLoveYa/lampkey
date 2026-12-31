#!/usr/bin/env bash
# The checks of a run, one after another, in the job that runs repository code on strangers' texts. ISSUES is the list
# of waiting.sh; OUT gets a folder for each number, for the job that answers. xtask is built already.
source "$(dirname "$0")/lib.sh"

numbers=$(jq -r '.[].number' <<< "$ISSUES")
for number in $numbers; do
  # GitHub not answering says nothing of the preset: the next run has it.
  gh api "repos/$GH_REPO/issues/$number" > "$RUNNER_TEMP/issue-$number.json" || {
    echo "::warning::issue $number could not be read: the next run has it"
    rm "$RUNNER_TEMP/issue-$number.json"
  }
done
# Repository code reads a stranger's text from here on: without the token.
unset GH_TOKEN

for number in $numbers; do
  event="$RUNNER_TEMP/issue-$number.json"
  [[ -f $event ]] || continue
  out="$OUT/$number"
  if ! timeout -k 10 360 cargo run --locked -p xtask -- share check --event "$event" --out "$out"; then
    echo "::warning::the check of issue $number failed"
    # An answer all the same, so that it counts as answered: a preset that keeps failing holds no place for ever.
    rm -rf "$out"
    mkdir -p "$out"
    sha=$(body_sha256 "$event")
    jq -n --arg sha "$sha" '{status: "refused", body_sha256: $sha}' > "$out/report.json"
    echo "The preset could not be checked: the check itself failed. Edit the text of the issue to have it tried again." \
      > "$out/comment.md"
  fi
done
