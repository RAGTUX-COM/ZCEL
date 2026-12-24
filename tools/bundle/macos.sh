#!/bin/sh
# Builds zcel.app: a release build of the zcel binary, wrapped in a macOS
# application bundle with its Info.plist (document types, so Finder offers
# zcel under "Open With") and icon, then signed.
#
#   tools/bundle/macos.sh [--zip] [--dmg] [--universal] [--no-build]
#
# The bundle lands in <target>/release/bundle/zcel.app; --zip and --dmg
# also pack it next to the bundle as zcel-<version>-macos-<arch>.zip/.dmg.
# --universal builds for both Apple silicon and Intel (both rustup
# targets must be installed) and joins them with lipo; <arch> is then
# "universal".
# Uses only stock macOS tools (sips, iconutil, plutil, codesign, ditto,
# hdiutil).
#
# Signing: ZCEL_CODESIGN_IDENTITY names the identity to sign with; it
# defaults to "-", an ad-hoc signature, which runs on this Mac but not
# past Gatekeeper on another. A real "Developer ID Application: ..."
# identity also turns on the hardened runtime and a secure timestamp, as
# notarisation needs (notarytool submission is not done here yet).
# ZCEL_CODESIGN=0 skips signing altogether.
set -eu

zip=0
dmg=0
build=1
universal=0
for arg in "$@"; do
    case "$arg" in
        --zip) zip=1 ;;
        --dmg) dmg=1 ;;
        --universal) universal=1 ;;
        --no-build) build=0 ;;
        -h | --help)
            sed -n '2,21p' "$0" | sed 's/^# \{0,1\}//'
            exit 0
            ;;
        *)
            echo "macos.sh: unknown argument: $arg" >&2
            exit 2
            ;;
    esac
done

root=$(cd "$(dirname "$0")/../.." && pwd)
cd "$root"

target=$(cargo metadata --no-deps --format-version 1 | plutil -extract target_directory raw -o - -)
arch=$(uname -m)
if [ "$universal" = 1 ]; then
    triples="aarch64-apple-darwin x86_64-apple-darwin"
    if [ "$build" = 1 ]; then
        for triple in $triples; do
            cargo build --release --locked -p zcel --target "$triple"
        done
    fi
    slices=""
    for triple in $triples; do
        slice="$target/$triple/release/zcel"
        [ -x "$slice" ] || { echo "macos.sh: no release binary at $slice" >&2; exit 1; }
        slices="$slices $slice"
    done
    mkdir -p "$target/release"
    binary="$target/release/zcel-universal"
    # shellcheck disable=SC2086 # the slice paths are split on purpose
    lipo -create -output "$binary" $slices
    arch=universal
else
    if [ "$build" = 1 ]; then
        cargo build --release --locked -p zcel
    fi
    binary="$target/release/zcel"
    [ -x "$binary" ] || { echo "macos.sh: no release binary at $binary" >&2; exit 1; }
fi

# The package id ends in "#<version>" (or "#zcel@<version>").
pkgid=$(cargo pkgid -p zcel)
version=${pkgid##*#}
version=${version##*@}
# The oldest macOS the binary was linked for, as the loader will check it.
min_os=$(vtool -show-build "$binary" 2>/dev/null | awk '/minos/ { print $2; exit }')
min_os=${min_os:-11.0}

out="$target/release/bundle"
app="$out/zcel.app"
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$binary" "$app/Contents/MacOS/zcel"
cp "$root/assets/dictionaries/en_US/LICENSE" "$app/Contents/Resources/LICENSE-DICTIONARY"
cp "$root/assets/unicode/LICENSE" "$app/Contents/Resources/LICENSE-UNICODE"

# The icon: every size iconutil wants, scaled from the 1024px source.
iconset="$out/zcel.iconset"
rm -rf "$iconset"
mkdir -p "$iconset"
source_icon="$root/assets/icon/zcel-1024.png"
for size in 16 32 128 256 512; do
    double=$((size * 2))
    sips -z "$size" "$size" "$source_icon" --out "$iconset/icon_${size}x${size}.png" > /dev/null
    sips -z "$double" "$double" "$source_icon" --out "$iconset/icon_${size}x${size}@2x.png" > /dev/null
done
iconutil -c icns "$iconset" -o "$app/Contents/Resources/zcel.icns"
rm -rf "$iconset"

# Declares a document type: name, role, then its content types.
# Rank Alternate: zcel is offered under "Open With" but never takes a
# type over from the app that owns it (Excel, Numbers).
doc_type() {
    name=$1
    role=$2
    shift 2
    printf '\t\t<dict>\n'
    printf '\t\t\t<key>CFBundleTypeName</key>\n\t\t\t<string>%s</string>\n' "$name"
    printf '\t\t\t<key>CFBundleTypeRole</key>\n\t\t\t<string>%s</string>\n' "$role"
    printf '\t\t\t<key>LSHandlerRank</key>\n\t\t\t<string>Alternate</string>\n'
    printf '\t\t\t<key>LSItemContentTypes</key>\n\t\t\t<array>\n'
    for uti in "$@"; do
        printf '\t\t\t\t<string>%s</string>\n' "$uti"
    done
    printf '\t\t\t</array>\n\t\t</dict>\n'
}

# Declares a type zcel uses but does not own, for Macs without an app
# that declares it: identifier, description, extension, then mime type.
imported_type() {
    printf '\t\t<dict>\n'
    printf '\t\t\t<key>UTTypeIdentifier</key>\n\t\t\t<string>%s</string>\n' "$1"
    printf '\t\t\t<key>UTTypeDescription</key>\n\t\t\t<string>%s</string>\n' "$2"
    printf '\t\t\t<key>UTTypeConformsTo</key>\n\t\t\t<array>\n'
    printf '\t\t\t\t<string>public.data</string>\n\t\t\t\t<string>public.spreadsheet</string>\n'
    printf '\t\t\t</array>\n'
    printf '\t\t\t<key>UTTypeTagSpecification</key>\n\t\t\t<dict>\n'
    printf '\t\t\t\t<key>public.filename-extension</key>\n\t\t\t\t<array>\n'
    printf '\t\t\t\t\t<string>%s</string>\n' "$3"
    printf '\t\t\t\t</array>\n'
    printf '\t\t\t\t<key>public.mime-type</key>\n\t\t\t\t<string>%s</string>\n' "$4"
    printf '\t\t\t</dict>\n\t\t</dict>\n'
}

# Editor for what zcel saves (zcel_io::Format::is_read_only is false),
# Viewer for what it only reads.
{
    cat << EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>CFBundleDevelopmentRegion</key>
	<string>en</string>
	<key>CFBundleExecutable</key>
	<string>zcel</string>
	<key>CFBundleIconFile</key>
	<string>zcel</string>
	<key>CFBundleIdentifier</key>
	<string>org.zcel.zcel</string>
	<key>CFBundleInfoDictionaryVersion</key>
	<string>6.0</string>
	<key>CFBundleName</key>
	<string>zcel</string>
	<key>CFBundleDisplayName</key>
	<string>zcel</string>
	<key>CFBundlePackageType</key>
	<string>APPL</string>
	<key>CFBundleShortVersionString</key>
	<string>$version</string>
	<key>CFBundleVersion</key>
	<string>$version</string>
	<key>LSApplicationCategoryType</key>
	<string>public.app-category.productivity</string>
	<key>LSMinimumSystemVersion</key>
	<string>$min_os</string>
	<key>NSHighResolutionCapable</key>
	<true/>
	<key>NSSupportsAutomaticGraphicsSwitching</key>
	<true/>
	<key>NSHumanReadableCopyright</key>
	<string>Licensed under MIT or Apache-2.0.</string>
	<key>CFBundleDocumentTypes</key>
	<array>
EOF
    doc_type "Excel Workbook" Editor org.openxmlformats.spreadsheetml.sheet
    doc_type "Excel Macro-Enabled Workbook" Editor org.openxmlformats.spreadsheetml.sheet.macroenabled
    doc_type "Excel Template" Editor org.openxmlformats.spreadsheetml.template
    doc_type "Excel Macro-Enabled Template" Editor org.openxmlformats.spreadsheetml.template.macroenabled
    doc_type "CSV Document" Editor public.comma-separated-values-text
    doc_type "Tab-Separated Values" Editor public.tab-separated-values-text
    doc_type "Excel 97-2004 Workbook" Viewer com.microsoft.excel.xls
    doc_type "Excel Binary Workbook" Viewer com.microsoft.excel.sheet.binary.macroenabled
    doc_type "OpenDocument Spreadsheet" Viewer org.oasis-open.opendocument.spreadsheet
    printf '\t</array>\n\t<key>UTImportedTypeDeclarations</key>\n\t<array>\n'
    imported_type org.openxmlformats.spreadsheetml.sheet "Excel Workbook" xlsx \
        application/vnd.openxmlformats-officedocument.spreadsheetml.sheet
    imported_type org.openxmlformats.spreadsheetml.sheet.macroenabled "Excel Macro-Enabled Workbook" xlsm \
        application/vnd.ms-excel.sheet.macroEnabled.12
    imported_type org.openxmlformats.spreadsheetml.template "Excel Template" xltx \
        application/vnd.openxmlformats-officedocument.spreadsheetml.template
    imported_type org.openxmlformats.spreadsheetml.template.macroenabled "Excel Macro-Enabled Template" xltm \
        application/vnd.ms-excel.template.macroEnabled.12
    imported_type com.microsoft.excel.xls "Excel 97-2004 Workbook" xls \
        application/vnd.ms-excel
    imported_type com.microsoft.excel.sheet.binary.macroenabled "Excel Binary Workbook" xlsb \
        application/vnd.ms-excel.sheet.binary.macroEnabled.12
    imported_type org.oasis-open.opendocument.spreadsheet "OpenDocument Spreadsheet" ods \
        application/vnd.oasis.opendocument.spreadsheet
    printf '\t</array>\n</dict>\n</plist>\n'
} > "$app/Contents/Info.plist"
plutil -lint -s "$app/Contents/Info.plist"
printf 'APPL????' > "$app/Contents/PkgInfo"

if [ "${ZCEL_CODESIGN:-1}" != 0 ]; then
    identity=${ZCEL_CODESIGN_IDENTITY:--}
    if [ "$identity" = - ]; then
        codesign --force --sign - "$app"
    else
        codesign --force --sign "$identity" --options runtime --timestamp "$app"
    fi
    codesign --verify --strict "$app"
fi

echo "built $app ($version, $arch, macOS $min_os+)"

name="zcel-$version-macos-$arch"
if [ "$zip" = 1 ]; then
    rm -f "$out/$name.zip"
    ditto -c -k --keepParent "$app" "$out/$name.zip"
    echo "packed $out/$name.zip"
fi
if [ "$dmg" = 1 ]; then
    rm -f "$out/$name.dmg"
    hdiutil create -quiet -volname zcel -srcfolder "$app" -format UDZO "$out/$name.dmg"
    echo "packed $out/$name.dmg"
fi
