#!/bin/sh
# Installs zcel's desktop integration under <prefix>/share: the desktop
# entry, the AppStream metadata, the hicolor icons and the licence of the
# spelling dictionary. Shared by the Linux
# tarball (tools/release/archive.sh), the AppImage (tools/bundle/linux.sh)
# and the Nix package (nix/package.nix), so they lay files out the same.
#
#   tools/bundle/linux_share.sh <prefix>
set -eu

[ $# -eq 1 ] || { echo "usage: linux_share.sh <prefix>" >&2; exit 2; }
prefix=$1
root=$(cd "$(dirname "$0")/../.." && pwd)
id=org.zcel.zcel

install -Dm644 "$root/assets/linux/$id.desktop" "$prefix/share/applications/$id.desktop"
install -Dm644 "$root/assets/linux/$id.metainfo.xml" "$prefix/share/metainfo/$id.metainfo.xml"
install -Dm644 "$root/assets/dictionaries/en_US/LICENSE" "$prefix/share/licenses/zcel/LICENSE-DICTIONARY"
install -Dm644 "$root/assets/unicode/LICENSE" "$prefix/share/licenses/zcel/LICENSE-UNICODE"
for icon in "$root"/assets/icon/hicolor/*.png; do
    size=$(basename "$icon" .png)
    install -Dm644 "$icon" "$prefix/share/icons/hicolor/${size}x$size/apps/$id.png"
done
