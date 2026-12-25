// Embeds the icon (resource id 1, also used by the tray), the manifest and version info into the Windows exe.
// `winresource` is pure Rust, so the build script itself compiles on every host.
fn main() {
    println!("cargo:rerun-if-changed=assets");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut res = winresource::WindowsResource::new();
    res.set_icon("assets/icon.ico")
        .set_manifest_file("assets/lampkey.manifest")
        .set("ProductName", "Lampkey")
        .set("FileDescription", "Lampkey keyboard RGB lighting");
    res.compile()
        .expect("cannot embed Windows resources (needs the Windows SDK rc.exe)");
}
