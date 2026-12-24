#!/bin/sh
# Packs a release build of zcel for Linux or Windows into an archive with
# the readme, changelog and licences:
#
#   tools/release/archive.sh [--target <triple>] [--no-build]
#
# Writes <target-dir>/dist/zcel-<version>-<os>-<arch>.tar.gz on Linux and
# .zip on Windows (Git Bash, using 7-Zip or PowerShell), and prints its
# path last. The Linux archive also holds install.sh and the desktop entry,
# icons and AppStream metadata it installs. macOS releases use
# tools/bundle/macos.sh instead, which wraps the binary in zcel.app.
set -eu

triple=""
build=1
while [ $# -gt 0 ]; do
    case "$1" in
        --target) triple=$2; shift ;;
        --no-build) build=0 ;;
        -h | --help)
            sed -n '2,11p' "$0" | sed 's/^# \{0,1\}//'
            exit 0
            ;;
        *)
            echo "archive.sh: unknown argument: $1" >&2
            exit 2
            ;;
    esac
    shift
done

root=$(cd "$(dirname "$0")/../.." && pwd)
cd "$root"

if [ "$build" = 1 ]; then
    if [ -n "$triple" ]; then
        cargo build --release --locked -p zcel --target "$triple"
    else
        cargo build --release --locked -p zcel
    fi
fi

target=$(tools/release/target_dir.sh)
if [ -n "$triple" ]; then
    release="$target/$triple/release"
else
    release="$target/release"
fi

case "$(uname -s)" in
    Linux) os=linux exe="" ;;
    MINGW* | MSYS* | CYGWIN*) os=windows exe=.exe ;;
    *)
        echo "archive.sh: $(uname -s) is not Linux or Windows; use tools/bundle/macos.sh" >&2
        exit 1
        ;;
esac
if [ -n "$triple" ]; then
    arch=${triple%%-*}
else
    arch=$(uname -m)
fi
case "$arch" in
    amd64) arch=x86_64 ;;
    arm64) arch=aarch64 ;;
esac

binary="$release/zcel$exe"
[ -f "$binary" ] || { echo "archive.sh: no release binary at $binary" >&2; exit 1; }

pkgid=$(cargo pkgid -p zcel)
version=${pkgid##*#}
version=${version##*@}

name="zcel-$version-$os-$arch"
dist="$target/dist"
stage="$dist/$name"
rm -rf "$stage"
mkdir -p "$stage"
cp "$binary" "$stage/"
cp README.md CHANGELOG.md LICENSE-APACHE LICENSE-MIT "$stage/"
cp assets/dictionaries/en_US/LICENSE "$stage/LICENSE-DICTIONARY"
cp assets/unicode/LICENSE "$stage/LICENSE-UNICODE"
if [ "$os" = linux ]; then
    cp assets/linux/install.sh "$stage/"
    tools/bundle/linux_share.sh "$stage"
fi

cd "$dist"
if [ "$os" = linux ]; then
    archive="$name.tar.gz"
    rm -f "$archive"
    tar -czf "$archive" "$name"
else
    archive="$name.zip"
    rm -f "$archive"
    if command -v 7z > /dev/null; then
        7z a -tzip -bso0 "$archive" "$name"
    else
        powershell -NoProfile -Command "Compress-Archive -Path '$name' -DestinationPath '$archive'"
    fi
fi
rm -rf "$stage"
echo "$dist/$archive"
