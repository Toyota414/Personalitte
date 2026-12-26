// What `brand.toml` says. Read while building by the build scripts of `core` and `shell`:
// the program carries the answers, not the file.
#[allow(dead_code)] // Each of them needs only a part.
struct Brand {
    name: String,
    /// The name as a file name: what the program is called in a release.
    file: String,
    /// What it speaks until somebody chooses: a code like `pt` or `en`, or `auto` for the language of Windows.
    language: String,
    repo: String,
    /// What it was called before, so that settings can move along.
    formerly: String,
}

fn brand() -> Brand {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../brand.toml");
    println!("cargo:rerun-if-changed={path}");
    let text = std::fs::read_to_string(path).expect("brand.toml is missing");
    let get = |key: &str| {
        let line = text.lines().filter(|l| !l.trim_start().starts_with('#')).filter_map(|l| l.split_once('=')).find(|(k, _)| k.trim() == key);
        line.map(|(_, v)| v.trim().trim_matches('"').trim().to_string()).unwrap_or_default()
    };
    let (name, language, repo, formerly) = (get("name"), get("language"), get("repo"), get("formerly"));
    // It becomes a folder, a registry key and a file.
    let fine = |c: char| c.is_alphanumeric() || " -_".contains(c);
    assert!(!name.is_empty() && name.chars().count() <= 40 && name.chars().all(fine), "brand.toml: `name` may have letters, digits, spaces, - and _");
    let known = |l: &str| std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../core/src/lang")).join(l.to_string() + ".txt").is_file();
    assert!(["", "auto", "en"].contains(&language.as_str()) || known(&language), "brand.toml: `language` is auto, en or one of crates/core/src/lang");
    let part = |p: &str| !p.is_empty() && p.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c));
    assert!(repo.is_empty() || repo.split('/').count() == 2 && repo.split('/').all(part), "brand.toml: `repo` is written as owner/name");
    // GitHub changes other letters in the names of files.
    let file: String = name.chars().filter(|c| c.is_ascii_alphanumeric() || "-_".contains(*c)).collect();
    Brand { file: if file.is_empty() { "app".into() } else { file }, name, language, repo, formerly }
}
