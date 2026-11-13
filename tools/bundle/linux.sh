#!/bin/sh
# Builds zcel's Linux AppImage: a release build of zcel with its desktop
# entry, icons and AppStream metadata, packed into one file that runs on
# most distributions without installing.
#
#   tools/bundle/linux.sh [--no-build]
#
# Writes <target-dir>/dist/zcel-<version>-linux-<arch>.AppImage and prints
# its path last. Needs appimagetool on PATH or named by ZCEL_APPIMAGETOOL
# (https://github.com/AppImage/appimagetool/releases). The AppImage leaves
# the graphics and font libraries to the system, as the tarball does (see
# the README for the packages), and glibc must be at least as new as the
# build machine's.
set -eu

build=1
for arg in "$@"; do
    case "$arg" in
        --no-build) build=0 ;;
        -h | --help)
            sed -n '2,13p' "$0" | sed 's/^# \{0,1\}//'
            exit 0
            ;;
        *)
            echo "linux.sh: unknown argument: $arg" >&2
            exit 2
            ;;
    esac
done

[ "$(uname -s)" = Linux ] || { echo "linux.sh: run this on Linux" >&2; exit 1; }

root=$(cd "$(dirname "$0")/../.." && pwd)
cd "$root"

tool=${ZCEL_APPIMAGETOOL:-$(command -v appimagetool || true)}
[ -n "$tool" ] || { echo "linux.sh: appimagetool not found; install it or set ZCEL_APPIMAGETOOL" >&2; exit 1; }

if [ "$build" = 1 ]; then
    cargo build --release --locked -p zcel
fi

target=$(tools/release/target_dir.sh)
binary="$target/release/zcel"
[ -f "$binary" ] || { echo "linux.sh: no release binary at $binary" >&2; exit 1; }

pkgid=$(cargo pkgid -p zcel)
version=${pkgid##*#}
version=${version##*@}
arch=$(uname -m)
id=org.zcel.zcel

dist="$target/dist"
appdir="$dist/zcel.AppDir"
rm -rf "$appdir"
mkdir -p "$appdir/usr/bin"
cp "$binary" "$appdir/usr/bin/zcel"
tools/bundle/linux_share.sh "$appdir/usr"
# appimagetool wants the desktop entry and icon at the top as well.
cp "$appdir/usr/share/applications/$id.desktop" "$appdir/"
cp "$appdir/usr/share/icons/hicolor/256x256/apps/$id.png" "$appdir/"
ln -s "$id.png" "$appdir/.DirIcon"
ln -s usr/bin/zcel "$appdir/AppRun"

# Check the metadata where the validators are installed (desktop-file-utils
# and appstream); appimagetool's own AppStream check is skipped for this.
if command -v desktop-file-validate > /dev/null; then
    desktop-file-validate "$appdir/$id.desktop"
fi
if command -v appstreamcli > /dev/null; then
    appstreamcli validate --no-net --explain "$appdir/usr/share/metainfo/$id.metainfo.xml"
fi

out="$dist/zcel-$version-linux-$arch.AppImage"
rm -f "$out"
ARCH=$arch "$tool" --no-appstream "$appdir" "$out"
rm -rf "$appdir"
echo "$out"
