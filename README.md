# zcel

An open-source functional clone of Microsoft Excel: fast, native, written
in Rust with [GPUI](https://gpui.rs).

zcel aims to open your Excel files, compute what Excel computes, keep
everything in the file on save, and look and behave like Excel 365 for
Windows, down to its Fluent design. What Excel does not do, zcel does not
try to do.

> **Status:** early prototype. Expect everything to change. The engine and
> file handling are well ahead of the interface. The ribbon is in place
> (File is still a menu, and KeyTips and the contextual tabs' rules are
> to come); the screenshots below show it as it is.
> See [ROADMAP.md](ROADMAP.md) for what is planned and in what order,
> including "The Fluent plan" for the interface.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/screenshots/dark.png">
  <img alt="zcel showing a workbook with a table, formulas, conditional formatting and a stacked column chart" src="assets/screenshots/light.png">
</picture>

## Documentation

- [Supported functions](docs/functions.md): the 514 worksheet functions
  zcel evaluates, with their arguments.
- [Keyboard shortcuts](docs/shortcuts.md), with the macOS differences.
- [Known limitations](docs/limitations.md): what zcel does not do yet or
  does differently from Excel, including what can be lost on save. Read
  this before trusting zcel with a workbook.
- [Architecture](docs/architecture.md): the crates, cell storage,
  recalculation and spilling, for contributors.
- [Design](docs/design.md): measurements of Excel's interface and the
  tokens zcel's interface is drawn from, for contributors.
- [CHANGELOG.md](CHANGELOG.md): what changed in each release, and the
  versioning policy.

The function and shortcut pages are generated from the code; `just docs`
rewrites them, and the tests fail when they fall behind.
`tools/screenshots/capture.ps1` retakes the screenshots above on Windows.
[tools/zcel_shots](tools/zcel_shots/README.md) pictures any dialog, theme or
scale on a desktop nobody sees, for looking at a change.

## Layout

| Crate | Purpose |
| --- | --- |
| [`crates/zcel`](crates/zcel) | The desktop app (GPUI window, grid UI) |
| [`crates/zcel_core`](crates/zcel_core) | UI-agnostic engine: cell addressing, sheet storage, formulas and recalculation |
| [`crates/zcel_io`](crates/zcel_io) | File formats: CSV and xlsx |

## Building

```sh
cargo run                      # launch the app
cargo run -- path/to/book.xlsx # open a file (.xlsx, .xlsm or .csv)
cargo test --workspace
```

With [just](https://github.com/casey/just) installed, `just` lists shortcuts
for these and more: `just run book.xlsx`, `just test`, `just lint`, and
`just ci` to run everything CI checks.

### macOS app bundle

```sh
just bundle          # or tools/bundle/macos.sh
just bundle --zip    # also pack it as a zip (--dmg for a disk image)
just bundle --universal  # Apple silicon and Intel in one binary
open target/release/bundle/zcel.app
```

`tools/bundle/macos.sh` builds the release binary and wraps it in
`target/release/bundle/zcel.app` with an icon and the document types zcel
handles, so Finder offers it under "Open With" for .xlsx, .xlsm, .csv and
.tsv, .xlsb and .ods (to edit) and .xls (to view) without taking them over
from Excel or Numbers. It needs only the tools macOS ships with. The bundle
is signed ad-hoc, which runs on the Mac that built it; set
`ZCEL_CODESIGN_IDENTITY` to a Developer ID identity to sign it for others
(notarisation is not automated yet), or `ZCEL_CODESIGN=0` to skip signing.
The icon is a placeholder drawn by `tools/bundle/make_icon.py` into
`assets/icon/zcel-1024.png`.

### Linux packages

```sh
just appimage        # or tools/bundle/linux.sh; needs appimagetool
just archive         # the tarball, with install.sh
nix-build            # the Nix package, in ./result
```

`tools/bundle/linux.sh` builds `zcel-<version>-linux-x86_64.AppImage`, a
single file that runs without installing (`chmod +x` it first; without
FUSE, add `--appimage-extract-and-run`). The tarball's `install.sh` copies
zcel, its desktop entry, icons and AppStream metadata into `~/.local` (or
`--prefix /usr/local` for everyone, `--uninstall` to remove them), which
adds zcel to the application menu and to "Open With" for the formats it
reads without making it the default. Both use the system's graphics and
font libraries, listed under [Notes](#notes), and need a glibc at least as
new as Ubuntu 22.04's. `nix/package.nix` installs the same files and can
be added to a NixOS configuration with `pkgs.callPackage`.

### Releases

Pushing a tag `vX.Y.Z` runs the [Release workflow](.forgejo/workflows/release.yml):
it checks the tag matches the workspace version, builds a universal macOS
`zcel.app` (zip and dmg), a Linux x86_64 AppImage and tarball, a Linux
arm64 tarball, and Windows x86_64 and arm64 zips and installers,
and publishes a Forgejo release with a `SHA256SUMS` file and that version's
[CHANGELOG.md](CHANGELOG.md) section as its notes. Running the workflow by
hand builds the same artefacts without publishing. `just archive` packs the
Linux or Windows archive locally, and `just notes 0.2.0` prints the notes a
release will carry. The versioning policy and the steps to cut a release are
in the changelog.

GitHub is zcel's public home. The [Push to GitHub workflow](.forgejo/workflows/github.yml)
copies `main` and the tags there after every push to Forgejo, without ever
forcing or deleting a branch. Copy each published release to GitHub by hand,
with the same files and notes:
`gh release create vX.Y.Z -R RAGTUX-COM/ZCEL --verify-tag --title "zcel X.Y.Z" --notes-file <(just notes X.Y.Z) <files>`.

## Testing against Excel

Excel is the oracle for file compatibility. `crates/zcel_io/tests/fixtures/corpus/`
holds workbooks saved by Excel for Mac, one per feature; the tests load
each, compare every value zcel computes with the value Excel saved, and
save and load it again. On a Mac with Excel, `tools/oracle/oracle` (or
`just oracle`) opens a file and reports whether Excel wanted to repair it,
dumps Excel's recalculated values as JSON, or saves a file through Excel;
`just fixtures` rebuilds the corpus that way, and `just compare book.xlsx`
lists where zcel and Excel disagree. See [tools/oracle/README.md](tools/oracle/README.md).

xlsx files keep every sheet, formulas (including references between
sheets, and dynamic arrays: formulas that spill, such as `=SORT(A1:A9)`, and
spill references such as `=SUM(B1#)`, in the form Excel reads and writes),
defined names (book-wide and per-sheet), number formats, cell styles (font family and
size, bold, italic, underline, strikethrough, font and fill colours, alignment,
borders), conditional
formatting (rules comparing values or text, formulas, top/bottom and
above/below average, duplicates, blanks, errors and dates, with their
formats, and colour scales, data bars and icon sets), data validation
rules (whole numbers, decimals, lists, dates, times, text lengths and custom
formulas, with their input messages and error alerts, including the
extension form Excel uses for lists read from other sheets), column widths,
row heights, hidden rows and columns, frozen panes, hidden sheets, merged
cells, hyperlinks, notes, every kind of AutoFilter criterion, theme colours
and the 1904 date system. It also opens and saves .xlsb and .ods files,
opens .xls files read only, and reads delimited text in any common
delimiter or encoding. Saving a
file writes into the package it
came from, so what zcel does not model (the VBA project, charts, pictures,
comments, tables, pivot tables, print settings and anything else) stays
as it was. Opening a file reports what zcel holds but does not show, and
what it did not understand, so nothing is lost in silence.
Column widths are kept in the file's unit (characters),
so a column holds the same number of digits in zcel as in other
spreadsheets.

CSV files hold one sheet of values (no formatting or merged cells): fields are always loaded as data
(never as formulas), and saving to CSV writes the current sheet's
displayed values.

Running zcel on Linux (the AppImage or the tarball) needs xkbcommon's X11
library and a Vulkan driver, which most desktops already have; on a minimal
Debian/Ubuntu system:

```sh
sudo apt-get install -y libxkbcommon-x11-0 libvulkan1 mesa-vulkan-drivers
```

Building it needs a few more (Debian/Ubuntu):

```sh
sudo apt-get install -y libxkbcommon-x11-dev libwayland-dev libfontconfig-dev \
  libx11-xcb-dev libxcb1-dev libvulkan1 libssl-dev
```

On NixOS, run `nix-shell` first to get them.

## Contributing

Issues and pull requests are welcome at <https://github.com/RAGTUX-COM/ZCEL>. Report security
problems privately, as [SECURITY.md](SECURITY.md) describes.

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or
[MIT license](LICENSE-MIT) at your option.

### Third-party assets

Icons from Fluent UI System Icons, Copyright (c) 2020 Microsoft
Corporation, MIT licence; see
[`assets/icons/fluent/LICENSE`](assets/icons/fluent/LICENSE). The files
are unmodified, and [`assets/icons/fluent/SOURCE`](assets/icons/fluent/SOURCE)
names the commit they come from. Some of zcel's own icons in
`assets/icons/zcel/` are composed from two of them;
[`assets/icons/zcel/SOURCE`](assets/icons/zcel/SOURCE) lists which.

The English spelling dictionary in `assets/dictionaries/en_US/` is made
from SCOWL (Spell Checker Oriented Word Lists), Copyright (c) 2000-2026 by
Kevin Atkinson and others, under the permissive licences in
[`assets/dictionaries/en_US/LICENSE`](assets/dictionaries/en_US/LICENSE);
[`assets/dictionaries/en_US/SOURCE`](assets/dictionaries/en_US/SOURCE)
says where it comes from. `zcel.txt` beside it is zcel's own.

The names of characters and of the blocks they are in, in
`assets/unicode/`, are from the Unicode Character Database, Copyright (c)
1991-2026 Unicode, Inc., under the Unicode License V3 in
[`assets/unicode/LICENSE`](assets/unicode/LICENSE);
[`assets/unicode/SOURCE`](assets/unicode/SOURCE) says which files.

The outlines of the preset shapes in `crates/zcel_core/src/shape/presets.txt`
are the definitions of ECMA-376 Part 1, 5th edition, Copyright Ecma
International, used to implement the standard as its copyright licence, set
out in that file, permits.

zcel is an independent project, not affiliated with, endorsed or sponsored
by Microsoft. Microsoft and Excel are trademarks of Microsoft Corporation.
