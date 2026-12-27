#!/bin/sh
# Print the `gh release create` flags that say whether a tag becomes "latest".
#
#   gh release list --exclude-drafts --exclude-pre-releases \
#     --json tagName --jq '.[].tagName' | scripts/release-flags.sh v0.3.0
#
# install.sh downloads from releases/latest, and GitHub makes every new
# release latest unless told otherwise, so a release candidate or a fix on an
# older line would otherwise be handed to everyone who installs.
#
# Only a plain vMAJOR.MINOR.PATCH tag is stable; anything else (v0.3.0-rc.1,
# v0.3.0rc1, v1) is a prerelease. A stable tag is latest unless a higher stable
# *published release* exists — compared against releases, not git tags, so a
# tag whose release never shipped cannot hold every later one back.
#
#   … | scripts/release-flags.sh --highest
#
# prints the highest stable tag in the list instead (nothing if there is none),
# for re-pointing "latest" after two releases were published at once.
set -eu
tag=$1
stable='^v[0-9][0-9]*\.[0-9][0-9]*\.[0-9][0-9]*$'
highest() { grep "$stable" | sed 's/^v//' | sort -t. -k1,1n -k2,2n -k3,3n | tail -1; }
if [ "$tag" = --highest ]; then
  h=$({ cat; echo; } | highest)
  [ -z "$h" ] || echo "v$h"
  exit 0
fi
if ! printf '%s\n' "$tag" | grep -q "$stable"; then
  echo "--prerelease --latest=false"
  exit 0
fi
newest=$({ cat; printf '\n%s\n' "$tag"; } | highest)
if [ "v$newest" = "$tag" ]; then echo "--latest"; else echo "--latest=false"; fi
