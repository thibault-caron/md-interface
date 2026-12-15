// Embeds the app icon into mdi.exe on Windows (Explorer, taskbar, title bar).
fn main() {
    println!("cargo:rerun-if-changed=assets/mdi.rc");
    println!("cargo:rerun-if-changed=assets/md-interface.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        embed_resource::compile("assets/mdi.rc", embed_resource::NONE)
            .manifest_optional()
            .expect("failed to embed the Windows icon");
    }
}
