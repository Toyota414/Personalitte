//! Hands the name from `brand.toml` to the code.
include!("brand.rs");

fn main() {
    println!("cargo:rerun-if-changed=brand.rs");
    let b = brand();
    println!("cargo:rustc-env=BRAND_NAME={}", b.name);
    println!("cargo:rustc-env=BRAND_FILE={}.exe", b.file);
    println!("cargo:rustc-env=BRAND_LANGUAGE={}", b.language);
    println!("cargo:rustc-env=BRAND_REPO={}", b.repo);
    println!("cargo:rustc-env=BRAND_FORMERLY={}", b.formerly);
}
