fn main() {
    println!("cargo:rerun-if-changed=../../assets/icons/baruch.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut res = winresource::WindowsResource::new();
    res.set_icon("../../assets/icons/baruch.ico")
        .set("ProductName", "Baruch")
        .set("FileDescription", "Baruch")
        .set("LegalCopyright", "MIT License");
    if let Err(e) = res.compile() {
        panic!("failed to embed Windows resources: {e}");
    }
}
