# zcel

A fast, native spreadsheet app written in Rust with [GPUI](https://gpui.rs).

> **Status:** early prototype. Expect everything to change.

## Layout

| Crate | Purpose |
| --- | --- |
| [`crates/zcel`](crates/zcel) | The desktop app (GPUI window, grid UI) |
| [`crates/zcel_core`](crates/zcel_core) | UI-agnostic engine: cell addressing, sheet storage, formulas and recalculation |
| [`crates/zcel_io`](crates/zcel_io) | File formats: CSV and xlsx (first worksheet) |

## Building

```sh
cargo run                      # launch the app
cargo run -- path/to/book.xlsx # open a file (.xlsx, .xlsm or .csv)
cargo test --workspace
```

CSV files hold values only: fields are always loaded as data (never as
formulas), and saving to CSV writes each cell's displayed value.

Linux needs a few system libraries (Debian/Ubuntu):

```sh
sudo apt-get install -y libxkbcommon-x11-dev libwayland-dev libfontconfig-dev \
  libx11-xcb-dev libxcb1-dev libvulkan1 libssl-dev
```

On NixOS, run `nix-shell` first to get them.

### Note on the `libc` pin

`Cargo.lock` pins `libc` to `0.2.189`. `gpui 0.2.2` depends (via
`zed-async-tar`) on `xattr 0.2.3`, which fails to compile against `libc >= 0.2.190`
because `ENOATTR` was removed on Linux. Drop the pin once gpui updates that dependency.

## Contributing

See [CONTRIBUTING.md](https://github.com/zcel-org/.github/blob/main/CONTRIBUTING.md).

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or
[MIT license](LICENSE-MIT) at your option.
