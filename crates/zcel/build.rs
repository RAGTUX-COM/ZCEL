// On Windows, embeds the app icon and version information in zcel.exe, so
// Explorer, the taskbar and the file's Properties dialog show them. Other
// platforms have nothing to embed: macOS gets its icon from the bundle
// (tools/bundle/macos.sh). Also gives the Windows main thread the stack
// the other platforms' main threads have.

/// The main thread's stack, in bytes. Windows gives an exe 1 MB unless
/// the link says otherwise; macOS and Linux give the main thread 8 MB
/// (the usual `ulimit -s`). zcel draws its window on the main thread,
/// and an unoptimised build's frames are large: at the end of 2026 a
/// debug build's first frame used about 310 KB of it, and 860 KB before
/// `Workbook::render` was split. 8 MB on every platform leaves a wide
/// margin, and `ribbon_view/tests.rs` draws the window on a small stack
/// so that growth fails a test before it reaches anyone's start-up.
const MAIN_STACK: u32 = 8 * 1024 * 1024;

fn main() {
    println!("cargo:rerun-if-changed=../../assets/icon/zcel.ico");
    main_stack();
    #[cfg(windows)]
    windows_resources();
}

/// Links the zcel binary with `MAIN_STACK` for its main thread, on
/// Windows: MSVC's linker takes `/STACK`, the GNU toolchain's `--stack`.
/// The size is reserved address space; pages are committed as used.
fn main_stack() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    match std::env::var("CARGO_CFG_TARGET_ENV").as_deref() {
        Ok("msvc") => println!("cargo:rustc-link-arg-bin=zcel=/STACK:{MAIN_STACK}"),
        Ok("gnu") => println!("cargo:rustc-link-arg-bin=zcel=-Wl,--stack,{MAIN_STACK}"),
        _ => {}
    }
}

#[cfg(windows)]
fn windows_resources() {
    // A cross build from Windows to another target has nothing to embed.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut res = winresource::WindowsResource::new();
    // The first icon in the file is the one Explorer shows for the exe.
    res.set_icon("../../assets/icon/zcel.ico")
        .set("ProductName", "zcel")
        .set("FileDescription", "zcel spreadsheet")
        .set("CompanyName", "zcel contributors")
        .set("LegalCopyright", "MIT OR Apache-2.0")
        .set("OriginalFilename", "zcel.exe")
        .set("InternalName", "zcel");
    // FileVersion and ProductVersion come from CARGO_PKG_VERSION.
    if let Err(err) = res.compile() {
        panic!("embedding the Windows resources failed: {err}");
    }
}
