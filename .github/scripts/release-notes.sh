#!/usr/bin/env bash
# Writes the notes of a release: every commit since the previous version, by its own message,
# grouped by the kind of change that its conventional-commit prefix names.
#
#   .github/scripts/release-notes.sh v1.2.3 > notes.md
#
# The previous version is the closest tag before the one given. Without one (the first release), the
# whole history is listed. REPOSITORY (owner/name) makes the commits and the comparison links.
set -euo pipefail

tag="${1:?usage: release-notes.sh <tag>}"
repository="${REPOSITORY:-${GITHUB_REPOSITORY:-L-at-nnes/qobuzdlx.web}}"
url="https://github.com/${repository}"

previous="$(git describe --tags --abbrev=0 "${tag}^" 2>/dev/null || true)"
range="${tag}"
[[ -n "${previous}" ]] && range="${previous}..${tag}"

# kind|heading, in the order they are told
sections=(
  "feat|Features"
  "fix|Fixes"
  "perf|Performance"
  "refactor|Refactoring"
  "docs|Documentation"
  "test|Tests"
  "ci|Build and CI"
  "build|Build and CI"
  "chore|Maintenance"
  "add|Additions"
)

declare -A bodies
other=""
total=0
pattern='^([a-z]+)(\(([^)]+)\))?(!)?: (.+)$'

while IFS=$'\t' read -r hash subject; do
  [[ -z "${hash}" ]] && continue
  total=$((total + 1))
  link="([\`${hash}\`](${url}/commit/${hash}))"
  if [[ "${subject}" =~ ${pattern} ]]; then
    kind="${BASH_REMATCH[1]}"
    scope="${BASH_REMATCH[3]}"
    breaking="${BASH_REMATCH[4]}"
    text="${BASH_REMATCH[5]}"
    line="- "
    [[ -n "${breaking}" ]] && line+="**breaking** "
    [[ -n "${scope}" ]] && line+="**${scope}**: "
    line+="${text} ${link}"
    known=0
    for section in "${sections[@]}"; do
      if [[ "${section%%|*}" == "${kind}" ]]; then
        heading="${section#*|}"
        bodies["${heading}"]+="${line}"$'\n'
        known=1
        break
      fi
    done
    if [[ "${known}" == 0 ]]; then
      other+="- ${subject} ${link}"$'\n'
    fi
  else
    other+="- ${subject} ${link}"$'\n'
  fi
done < <(git log --no-merges --pretty=format:'%h%x09%s' "${range}")

echo "## What changed"
echo
if [[ "${total}" == 0 ]]; then
  echo "No change since ${previous:-the start}."
  echo
fi

printed=" "
for section in "${sections[@]}"; do
  heading="${section#*|}"
  [[ "${printed}" == *" ${heading} "* ]] && continue
  printed+="${heading} "
  [[ -z "${bodies[${heading}]:-}" ]] && continue
  echo "### ${heading}"
  echo
  printf '%s\n' "${bodies[${heading}]}"
done
if [[ -n "${other}" ]]; then
  echo "### Other"
  echo
  printf '%s\n' "${other}"
fi

echo "**${total} commits**${previous:+ since ${previous}}."
echo
if [[ -n "${previous}" ]]; then
  echo "Full comparison: ${url}/compare/${previous}...${tag}"
fi
echo
echo "Image: \`ghcr.io/${repository,,}:${tag#v}\`"
