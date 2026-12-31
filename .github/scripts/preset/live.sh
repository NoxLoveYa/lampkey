#!/usr/bin/env bash
# Says what is live, and closes the issue once the app's list has the preset. ID is `<kind>/<slug>`, SHA the digest of
# the published file; SITE is the result of the site's job (`success` when the website shows it). A second run says
# nothing twice. A preset that was removed or changed on main since is not called live.
source "$(dirname "$0")/lib.sh"

[[ $ID =~ ^(profile|effect)/[a-z0-9-]{1,48}$ ]]
[[ $SHA =~ ^[0-9a-f]{64}$ ]]
file="$RUNNER_TEMP/published.json"
if ! gh api -H "Accept: application/vnd.github.raw+json" "repos/$GH_REPO/contents/presets/$ID.json?ref=main" \
  > "$file" 2> "$RUNNER_TEMP/error"; then
  grep -q "HTTP 404" "$RUNNER_TEMP/error" || { cat "$RUNNER_TEMP/error" >&2; exit 1; }
  echo "::notice::presets/$ID.json was removed from main since it was published: not called live"
  exit 0
fi
if [[ $(sha256sum < "$file" | cut -d' ' -f1) != "$SHA" ]]; then
  echo "::notice::presets/$ID.json was changed on main since it was published: not called live"
  exit 0
fi
listed=$(gh api -H "Accept: application/vnd.github.raw+json" "repos/$GH_REPO/contents/presets/index.json?ref=main" |
  jq --arg id "$ID" --arg sha "$SHA" 'any(.presets[]; .id == $id and .sha256 == $sha)')

if [[ $listed != true ]]; then
  echo "presets/$ID.json is on main and not in presets/index.json: run the failed jobs again" >&2
  exit 1
fi
if [[ $SITE == success ]]; then
  state=all
  text="It is live as \`$ID\`: Lampkey shows it under Presets within an hour, and the website shows it too. Thank you for sharing."
else
  state=app
  text="It is in Lampkey's list as \`$ID\`: Lampkey shows it under Presets within an hour. The website does not show it yet; it follows with the next update of the site. Thank you for sharing."
fi

now="$RUNNER_TEMP/issue.json"
marker="<!-- lampkey-preset live $ID $state -->"
if issue_open "$now"; then
  said=$(gh api --paginate "repos/$GH_REPO/issues/$NUMBER/comments" \
    --jq ".[] | select(.user.login == \"$bot\") | .body")
  if ! grep -qF -- "$marker" <<< "$said"; then
    gh issue comment "$NUMBER" --body "$marker
$text"
  fi
  unlabel approved
  unlabel checked
  unlabel needs-fix
  label published
  gh issue close "$NUMBER" --reason completed
elif [[ -s $now ]] && jq -e --arg id "$ISSUE_ID" '(.id | tostring) == $id' "$now" > /dev/null; then
  # Closed or locked by someone: no reply, and the label still shows what happened.
  label published
fi
