fn main() {
    println!("cargo:rerun-if-changed=icone.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut r = winresource::WindowsResource::new();
        r.set_icon("icone.ico").set_language(0x0816);
        r.set("ProductName", "Rafaires").set("FileDescription", "Rafaires").set("OriginalFilename", "rafaires.exe");
        if let Err(e) = r.compile() {
            println!("cargo:warning=O .exe fica sem ícone: {e}");
        }
    }
}
