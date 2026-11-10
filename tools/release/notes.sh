#!/bin/sh
# Prints one version's section of CHANGELOG.md, without its heading, for
# the release notes; fails when the changelog has no such section.
#
#   tools/release/notes.sh 0.2.0      (or Unreleased)
set -eu

[ $# = 1 ] || { echo "usage: notes.sh <version>" >&2; exit 2; }
version=${1#v}
changelog="$(cd "$(dirname "$0")/../.." && pwd)/CHANGELOG.md"

# A section runs from "## [<version>]" to the next "## " heading or the
# link references at the end.
notes=$(awk -v v="$version" '
    index($0, "## [" v "]") == 1 { on = 1; next }
    on && (/^## / || /^\[[^]]*\]: /) { exit }
    on { print }
' "$changelog" | sed -e '/./,$!d')

[ -n "$notes" ] || { echo "notes.sh: CHANGELOG.md has no section for $version" >&2; exit 1; }
printf '%s\n' "$notes"
