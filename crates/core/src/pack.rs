//! Packing files and taking them out again, with the program that is there for it: how 7-Zip and WinRAR want to be asked.
use crate::files::{ext, free, join, name, parent, stem};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Packer {
    SevenZip,
    WinRar,
}
impl Packer {
    pub const ALL: [Packer; 2] = [Packer::SevenZip, Packer::WinRar];
    pub fn name(self) -> &'static str {
        match self {
            Packer::SevenZip => "7-Zip",
            Packer::WinRar => "WinRAR",
        }
    }
    /// What its own kind of archive ends with.
    pub fn own(self) -> &'static str {
        match self {
            Packer::SevenZip => "7z",
            Packer::WinRar => "rar",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Job {
    /// Look into an archive.
    Open,
    /// Into the folder the archive is in.
    Here,
    /// Each archive into a folder with its name.
    Apart,
    Zip,
    /// Into the kind of archive that belongs to the program.
    Own,
    /// Let the program ask how; only 7-Zip.
    Ask,
}

pub fn is_archive(file: &str) -> bool {
    const KNOWN: [&str; 21] = ["zip", "7z", "rar", "tar", "gz", "tgz", "bz2", "tbz", "tbz2", "xz", "txz", "zst", "tzst", "cab", "iso", "wim", "arj", "lzh", "lha", "001", "r00"];
    KNOWN.contains(&ext(file).to_lowercase().as_str())
}
/// The name for what these are packed into, without its ending: that of the only one, or of the folder they are in.
pub fn title(paths: &[String]) -> String {
    let one = |p: &str| name(p)[..if std::path::Path::new(p).is_dir() { name(p).len() } else { stem(name(p)) }].to_string();
    match paths {
        [p] => one(p),
        _ => paths.first().and_then(|p| parent(p)).map(|d| name(&d).trim_end_matches(':').to_string()).unwrap_or_default(),
    }
}
/// A folder for WinRAR, which wants a backslash behind it. A single one before the quotation mark would count as part of
/// the text.
fn folder(p: &str) -> String {
    format!("\"{}\\\\\"", p.trim_end_matches('\\'))
}
/// A folder for 7-Zip, which compares its name with what is in the archive, so there is nothing behind it.
fn plain(p: &str) -> String {
    match p.trim_end_matches('\\') {
        disk if disk.len() == 2 => format!("{disk}\\"),
        p => format!("\"{p}\""),
    }
}

/// The command lines that do it, one after the other. `list`: a file with all the paths, one in each line, when there
/// are too many for a command line. `taken`: whether there already is something with that path.
pub fn commands(by: Packer, job: Job, paths: &[String], list: Option<&str>, taken: impl Fn(&str) -> bool) -> Vec<String> {
    let Some(dir) = paths.first().and_then(|p| parent(p)) else { return vec![] };
    let all = || match (list, by) {
        (Some(l), Packer::SevenZip) => format!("-scsUTF-8 @\"{l}\""),
        (Some(l), Packer::WinRar) => format!("-scfl @\"{l}\""),
        _ => paths.iter().map(|p| format!("\"{p}\"")).collect::<Vec<_>>().join(" "),
    };
    // Never into an archive that is there already.
    let into = |end: &str| join(&dir, &free(&format!("{}.{end}", title(paths)), |n| taken(&join(&dir, n))));
    let each = |f: &dyn Fn(&str) -> String| paths.iter().map(|p| f(p)).collect();
    let apart = |p: &str| join(&dir, &name(p)[..stem(name(p))]);
    match (by, job) {
        (_, Job::Open) => each(&|p| format!("\"{p}\"")),
        (Packer::SevenZip, Job::Here) => each(&|p| format!("x \"{p}\" -o{}", plain(&dir))),
        // When all of it is in one folder with the same name already, there is no second one around it.
        (Packer::SevenZip, Job::Apart) => each(&|p| format!("x \"{p}\" -o{} -spe", plain(&apart(p)))),
        (Packer::SevenZip, Job::Zip) => vec![format!("a -tzip \"{}\" {}", into("zip"), all())],
        (Packer::SevenZip, Job::Own) => vec![format!("a -t7z \"{}\" {}", into("7z"), all())],
        (Packer::SevenZip, Job::Ask) => vec![format!("a -ad \"{}\" {}", join(&dir, &title(paths)), all())],
        (Packer::WinRar, Job::Here) => each(&|p| format!("x \"{p}\" {}", folder(&dir))),
        (Packer::WinRar, Job::Apart) => each(&|p| format!("x \"{p}\" {}", folder(&apart(p)))),
        (Packer::WinRar, Job::Zip) => vec![format!("a -afzip -ep1 \"{}\" {}", into("zip"), all())],
        (Packer::WinRar, Job::Own | Job::Ask) => vec![format!("a -ep1 \"{}\" {}", into("rar"), all())],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_programs_are_told() {
        let v = |p: &[&str]| p.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let go = |by, job, p: &[&str]| commands(by, job, &v(p), None, |_| false);
        assert_eq!(go(Packer::SevenZip, Job::Here, &[r"C:\a b\x.zip"]), [r#"x "C:\a b\x.zip" -o"C:\a b""#]);
        assert_eq!(go(Packer::SevenZip, Job::Here, &[r"C:\x.zip"]), [r#"x "C:\x.zip" -oC:\"#]);
        assert_eq!(go(Packer::SevenZip, Job::Apart, &[r"C:\x.zip", r"C:\y.7z"]), [r#"x "C:\x.zip" -o"C:\x" -spe"#, r#"x "C:\y.7z" -o"C:\y" -spe"#]);
        assert_eq!(go(Packer::WinRar, Job::Here, &[r"C:\x.rar"]), [r#"x "C:\x.rar" "C:\\""#]);
        assert_eq!(go(Packer::WinRar, Job::Zip, &[r"C:\d\one.txt"]), [r#"a -afzip -ep1 "C:\d\one.zip" "C:\d\one.txt""#]);
        assert_eq!(go(Packer::SevenZip, Job::Own, &[r"C:\d\one.txt", r"C:\d\two"]), [r#"a -t7z "C:\d\d.7z" "C:\d\one.txt" "C:\d\two""#]);
        // What is there already stays as it is, and too many for a command line go into a file.
        let many = commands(Packer::SevenZip, Job::Zip, &v(&[r"C:\d\one.txt"]), Some(r"C:\t\l"), |p| p == r"C:\d\one.zip");
        assert_eq!(many, [r#"a -tzip "C:\d\one (2).zip" -scsUTF-8 @"C:\t\l""#]);
        assert!(go(Packer::WinRar, Job::Zip, &[]).is_empty());
        assert_eq!(title(&v(&[r"C:\a", r"C:\b"])), "C");
    }
    #[test]
    fn archives() {
        assert!(is_archive("a.ZIP") && is_archive("b.tar.gz") && !is_archive("zip") && !is_archive("a.zipx.txt"));
    }
}
