#!/bin/sh
# Builds zcel's Windows installer: a release build of zcel.exe (with its
# icon and version information, from crates/zcel/build.rs) packed by Inno
# Setup into a per-user setup program that adds zcel to Start, and to
# Explorer's "Open with" for the formats it reads.
#
#   tools/bundle/windows.sh [--target <triple>] [--no-build]
#
# Writes <target-dir>/dist/zcel-<version>-windows-<arch>-setup.exe and
# prints its path last; <arch> is x86_64, or aarch64 with --target
# aarch64-pc-windows-msvc. Runs in Git Bash and needs Inno Setup 6: ISCC on
# PATH, in its default install directories, or named by ZCEL_ISCC
# (`winget install JRSoftware.InnoSetup` or `choco install innosetup`).
# The installer is unsigned until a code signing certificate exists.
set -eu

triple=""
build=1
while [ $# -gt 0 ]; do
    case "$1" in
        --target) triple=$2; shift ;;
        --no-build) build=0 ;;
        -h | --help)
            sed -n '2,14p' "$0" | sed 's/^# \{0,1\}//'
            exit 0
            ;;
        *)
            echo "windows.sh: unknown argument: $1" >&2
            exit 2
            ;;
    esac
    shift
done
case "$triple" in
    "" | x86_64-pc-windows-msvc) arch=x86_64 ;;
    aarch64-pc-windows-msvc) arch=aarch64 ;;
    *)
        echo "windows.sh: no installer for target $triple" >&2
        exit 2
        ;;
esac

case "$(uname -s)" in
    MINGW* | MSYS* | CYGWIN*) ;;
    *)
        echo "windows.sh: run this on Windows, in Git Bash" >&2
        exit 1
        ;;
esac

root=$(cd "$(dirname "$0")/../.." && pwd)
cd "$root"

iscc=${ZCEL_ISCC:-}
if [ -z "$iscc" ]; then
    for candidate in \
        "$(command -v iscc || true)" \
        "${ProgramFiles:-C:/Program Files} (x86)/Inno Setup 6/ISCC.exe" \
        "${ProgramFiles:-C:/Program Files}/Inno Setup 6/ISCC.exe" \
        "${LOCALAPPDATA:-}/Programs/Inno Setup 6/ISCC.exe"; do
        if [ -n "$candidate" ] && [ -f "$candidate" ]; then
            iscc=$candidate
            break
        fi
    done
fi
[ -n "$iscc" ] || { echo "windows.sh: Inno Setup's ISCC not found; install Inno Setup 6 or set ZCEL_ISCC" >&2; exit 1; }

if [ "$build" = 1 ]; then
    cargo build --release --locked -p zcel ${triple:+--target "$triple"}
fi

target=$(tools/release/target_dir.sh)
release="$target/${triple:+$triple/}release"
[ -f "$release/zcel.exe" ] || { echo "windows.sh: no release binary at $release/zcel.exe" >&2; exit 1; }

pkgid=$(cargo pkgid -p zcel)
version=${pkgid##*#}
version=${version##*@}

dist="$target/dist"
mkdir -p "$dist"
# Git Bash would rewrite arguments that look like paths; pass Windows
# paths and keep it out of the way.
MSYS2_ARG_CONV_EXCL='*' "$iscc" -Q \
    "-DAppVersion=$version" \
    "-DSourceDir=$(cygpath -w "$release")" \
    "-DOutputDir=$(cygpath -w "$dist")" \
    "-DArch=$arch" \
    "$(cygpath -w "$root/tools/bundle/zcel.iss")"
echo "$dist/zcel-$version-windows-$arch-setup.exe"
