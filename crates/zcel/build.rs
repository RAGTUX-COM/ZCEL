// On Windows, embeds the app icon and version information in zcel.exe, so
// Explorer, the taskbar and the file's Properties dialog show them. Other
// platforms have nothing to embed: macOS gets its icon from the bundle
// (tools/bundle/macos.sh).

fn main() {
    println!("cargo:rerun-if-changed=../../assets/icon/zcel.ico");
    #[cfg(windows)]
    windows_resources();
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
