//! Gives the program its icon, its manifest and what Explorer says about it.
include!("../core/brand.rs");

fn main() {
    println!("cargo:rerun-if-changed=res");
    let b = brand();
    println!("cargo:rustc-env=BRAND_NAME={}", b.name);
    let mut r = winresource::WindowsResource::new();
    r.set_icon("res/smooth.ico").set_manifest_file("res/smooth.manifest").set("ProductName", &b.name).set("FileDescription", &b.name);
    r.set("LegalCopyright", "GPL-3.0. Based on Smooth, by the Smooth contributors.").set("OriginalFilename", &format!("{}.exe", b.file));
    if let Err(e) = r.compile() {
        // The program works without it, for those who build without the resource compiler.
        println!("cargo:warning=no icon: {e}");
    }
}
