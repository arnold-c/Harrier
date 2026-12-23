#!/usr/bin/env bash
# Release notes for a tag: the titles of the revisions since the tag
# before it, grouped by their `scope:` and sorted by scope, with a link
# comparing the two tags. Release bumps and Dependabot's dependency
# bumps are left out. The release workflow writes the GitHub release's
# notes with it; `just changelog` previews them.
#
#   scripts/changelog.sh [tag]   (default HEAD: what is not released yet)
#
# A final release's notes run from the last final release, so they
# cover its prereleases too. Plain bash 3 and POSIX awk, as on macOS.
set -euo pipefail

tag="${1:-HEAD}"
# The last tag before `tag` that is not a prerelease, or for a
# prerelease, of any kind; none before the first release.
previous="$(
  case "$tag" in
    *-*) git describe --tags --abbrev=0 --match 'v*' "${tag}^" ;;
    *) git describe --tags --abbrev=0 --match 'v*' --exclude '*-*' "${tag}^" ;;
  esac 2>/dev/null || true
)"
range="${previous:+${previous}..}${tag}"

git log --reverse --no-merges --format='%s' "$range" |
  awk '
    /^release:/ || /^build\(deps\)/ || /^[[:space:]]*$/ { next }
    {
      if (match($0, /^[^:]+: /)) {
        scope = substr($0, 1, RLENGTH - 2)
        text = substr($0, RLENGTH + 1)
      } else {
        scope = "other"
        text = $0
      }
      if (!(scope in items)) scopes[++n] = scope
      items[scope] = items[scope] "- " text "\n"
    }
    END {
      if (n == 0) { print "No changes."; exit }
      # Insertion sort: POSIX awk has no asort.
      for (i = 2; i <= n; i++) {
        s = scopes[i]
        for (j = i - 1; j >= 1 && scopes[j] > s; j--) scopes[j + 1] = scopes[j]
        scopes[j + 1] = s
      }
      for (i = 1; i <= n; i++) printf "### %s\n\n%s\n", scopes[i], items[scopes[i]]
    }
  '

if [ -n "$previous" ]; then
  repo="${GITHUB_SERVER_URL:-https://github.com}/${GITHUB_REPOSITORY:-arnold-c/Harrier}"
  echo "**Full changelog**: ${repo}/compare/${previous}...${tag}"
fi
