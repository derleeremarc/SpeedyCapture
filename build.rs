fn main() {
    println!("cargo:rerun-if-changed=assets/speedycapture.ico");
    println!("cargo:rerun-if-changed=assets/app.manifest");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/speedycapture.ico")
            .set_manifest_file("assets/app.manifest")
            .set("FileDescription", "SpeedyCapture")
            .set("ProductName", "SpeedyCapture")
            .set("CompanyName", "SpeedyCapture")
            .set("LegalCopyright", "SpeedyCapture");
        if let Err(e) = res.compile() {
            println!("cargo:warning=Ressourcen konnten nicht eingebettet werden: {e}");
        }
    }
}
