// Windows: uygulama simgesini exe'ye göm. GPUI pencere ve görev çubuğu simgesini
// kaynak kimliği 1 olan simgeden yükler.
fn main() {
    println!("cargo:rerun-if-changed=assets/reyminal.rc");
    println!("cargo:rerun-if-changed=assets/reyminal.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        embed_resource::compile("assets/reyminal.rc", embed_resource::NONE).manifest_optional().unwrap();
    }
}
