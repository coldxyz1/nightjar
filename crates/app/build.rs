//! Gives the .exe its icon and version.
fn main() {
    println!("cargo:rerun-if-changed=../../assets/nightjar.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut r = winresource::WindowsResource::new();
        r.set("ProductName", "Nightjar").set("FileDescription", "Nightjar").set("LegalCopyright", "MIT License");
        if std::path::Path::new("../../assets/nightjar.ico").exists() {
            r.set_icon("../../assets/nightjar.ico");
        }
        if let Err(e) = r.compile() {
            println!("cargo:warning=The program gets no icon: {e}");
        }
    }
}
