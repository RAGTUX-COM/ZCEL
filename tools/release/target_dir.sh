#!/bin/sh
# Prints cargo's target directory as a POSIX path. It follows
# CARGO_TARGET_DIR and any `build.target-dir` in a .cargo/config.toml,
# which a fixed "target" would miss.
set -eu
dir=$(cargo metadata --no-deps --format-version 1 |
    sed -n 's/.*"target_directory":"\([^"]*\)".*/\1/p' |
    sed 's/\\/\//g')
[ -n "$dir" ] || { echo "target_dir.sh: cargo metadata gave no target directory" >&2; exit 1; }
if command -v cygpath > /dev/null; then
    dir=$(cygpath -u "$dir")
fi
echo "$dir"
