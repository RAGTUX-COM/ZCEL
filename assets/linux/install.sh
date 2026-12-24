#!/bin/sh
# Installs zcel from this archive for the current user (or, with --prefix,
# anywhere): the binary, a desktop entry that adds zcel to the application
# menu and to "Open With" for the spreadsheet formats it reads, its icon
# and its AppStream metadata. It does not make zcel the default for any
# format.
#
#   ./install.sh [--prefix <dir>] [--uninstall]
#
# The prefix defaults to ~/.local; use --prefix /usr/local (as root) to
# install for everyone. Make sure <prefix>/bin is on PATH.
set -eu

prefix="${HOME:?}/.local"
uninstall=0
while [ $# -gt 0 ]; do
    case "$1" in
        --prefix) prefix=$2; shift ;;
        --uninstall) uninstall=1 ;;
        -h | --help)
            sed -n '2,11p' "$0" | sed 's/^# \{0,1\}//'
            exit 0
            ;;
        *)
            echo "install.sh: unknown argument: $1" >&2
            exit 2
            ;;
    esac
    shift
done

here=$(cd "$(dirname "$0")" && pwd)
id=org.zcel.zcel
files="bin/zcel share/applications/$id.desktop share/metainfo/$id.metainfo.xml share/licenses/zcel/LICENSE-DICTIONARY"
for size in 16 24 32 48 64 128 256 512; do
    files="$files share/icons/hicolor/${size}x$size/apps/$id.png"
done

if [ "$uninstall" = 1 ]; then
    for f in $files; do
        rm -f "$prefix/$f"
    done
else
    install -Dm755 "$here/zcel" "$prefix/bin/zcel"
    for f in $files; do
        case "$f" in
            bin/*) ;;
            *) install -Dm644 "$here/$f" "$prefix/$f" ;;
        esac
    done
fi

# Refresh the caches desktops read, where the tools exist.
if command -v update-desktop-database > /dev/null; then
    update-desktop-database -q "$prefix/share/applications" || true
fi
if command -v gtk-update-icon-cache > /dev/null && [ -f "$prefix/share/icons/hicolor/index.theme" ]; then
    gtk-update-icon-cache -q -t "$prefix/share/icons/hicolor" || true
fi

if [ "$uninstall" = 1 ]; then
    echo "Removed zcel from $prefix"
else
    echo "Installed zcel in $prefix"
    case ":$PATH:" in
        *":$prefix/bin:"*) ;;
        *) echo "Add $prefix/bin to PATH to run zcel from a terminal." ;;
    esac
fi
