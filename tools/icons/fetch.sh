#!/usr/bin/env sh
# Fetches Fluent UI System Icons into assets/icons/fluent/, unmodified.
#
#   tools/icons/fetch.sh <commit> <listing> [name...]
#
# <commit> is a commit of github.com/microsoft/fluentui-system-icons;
# <listing> is that commit's file list (`git ls-tree -r --name-only
# <commit> assets` in a clone of it), which says which folder each file
# is in. Each <name> is a file name without `ic_fluent_` and `.svg`
# (`text_bold_16_regular`); with none, every file already in
# assets/icons/fluent/ is fetched again, which is how the set moves to a
# newer commit. Afterwards update `SOURCE` there and run
# `tools/icons/table.sh`.
set -eu
commit=$1
listing=$2
shift 2
cd "$(dirname "$0")/../.."
dir=assets/icons/fluent
mkdir -p "$dir"
if [ $# -eq 0 ]; then
    set -- $(ls "$dir" | sed -n 's/^ic_fluent_\(.*\)\.svg$/\1/p')
fi
for name in "$@"; do
    file="ic_fluent_$name.svg"
    path=$(grep -F "/SVG/$file" "$listing" | head -n 1 | tr -d '\r')
    if [ -z "$path" ]; then
        echo "not in the listing: $file" >&2
        exit 1
    fi
    url="https://raw.githubusercontent.com/microsoft/fluentui-system-icons/$commit/$(printf '%s' "$path" | sed 's/ /%20/g')"
    curl -fsSL --retry 3 -o "$dir/$file" "$url"
done
echo "fetched $# files into $dir"
