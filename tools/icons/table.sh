#!/usr/bin/env sh
# Rewrites the table of embedded files in crates/zcel/src/icons.rs from
# what is in assets/icons/: one line per SVG file, sorted by path as
# bytes, which the lookup's binary search relies on. Run it after adding
# or removing an icon (`just icons`).
set -eu
cd "$(dirname "$0")/../.."
src=crates/zcel/src/icons.rs
{
    sed -n '1,/^    \/\/ table: begin/p' "$src"
    (cd assets && find icons -name '*.svg') | LC_ALL=C sort | while read -r path; do
        printf '    (\n        "%s",\n        include_bytes!("../../../assets/%s"),\n    ),\n' "$path" "$path"
    done
    sed -n '/^    \/\/ table: end/,$p' "$src"
} > "$src.new"
mv "$src.new" "$src"
# rustfmt wraps the long lines, and the format check would otherwise fail.
rustfmt --edition 2024 "$src"
