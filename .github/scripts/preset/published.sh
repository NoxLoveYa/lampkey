#!/usr/bin/env bash
# Before anything is built for an approval: did a run for this issue publish already? The bot's commit on main says
# so, also when the comment is gone or the issue closed. Then this run goes on from that record (outputs `id` and `sha`)
# and does not check the preset against itself. A preset that was removed or changed since is neither put back nor
# called live (output `gone`). The working tree is main with its history.
source "$(dirname "$0")/lib.sh"

record=$(record_of)
[[ -n $record ]] || exit 0
read -r _ path sha <<< "$record"
if as_published "$path" "$sha"; then
  echo "published already as $(id_of "$path")"
  output id "$(id_of "$path")"
  output sha "$sha"
else
  echo "::notice::the preset of this issue was published and removed or changed since: nothing is done"
  output gone true
fi
