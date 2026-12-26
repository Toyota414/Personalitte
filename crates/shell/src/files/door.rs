//! The way in: how the bar, a second start and the windows of Explorer have a folder shown.
use super::frame;
use smooth_core::files::{self, Place};
use smooth_platform::explorer::{self, Shows};
use smooth_platform::{folder, util, wins};
use std::process::Command;

/// Something that is to be shown.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Visit {
    /// In a window of its own, even if another one shows it already.
    pub new: bool,
    /// A folder or a file; `BIN` or `TUNE`; nothing for the first page.
    pub at: String,
    /// Names of what is to be marked there.
    pub mark: Vec<String>,
}
/// The recycle bin, where otherwise a path is.
pub const BIN: &str = "bin:";
/// Whatever is open already, with everything that can be changed about it.
pub const TUNE: &str = "tune:";

impl Visit {
    pub fn to(at: &str) -> Visit {
        Visit { at: at.into(), ..Default::default() }
    }
    /// The folder of a file, with the file marked.
    pub fn file(path: &str) -> Visit {
        match files::parent(path) {
            Some(d) => Visit { new: false, at: d, mark: vec![files::name(path).into()] },
            None => Visit::to(path),
        }
    }
    pub fn from_args(args: &[String]) -> Visit {
        Visit { new: false, at: args.first().cloned().unwrap_or_default(), mark: args.iter().skip(1).cloned().collect() }
    }
    /// For another copy. No name has a line break in it.
    pub fn text(&self) -> String {
        std::iter::once(&self.at).chain(&self.mark).map(|s| s.as_str()).collect::<Vec<_>>().join("\n")
    }
    pub fn read(new: bool, text: &str) -> Visit {
        let mut v = text.split('\n').map(str::to_string);
        Visit { new, at: v.next().unwrap_or_default(), mark: v.collect() }
    }
    /// Where that is, and what to mark there. A file is shown in its folder, and what is not there on the first page.
    pub fn place(&self) -> (Place, Vec<String>) {
        let at = self.at.trim().trim_matches('"');
        if at == BIN {
            return (Place::Bin, vec![]);
        }
        if at.is_empty() || at == TUNE {
            return (Place::Home, vec![]);
        }
        if folder::is_dir(at) {
            return (Place::Folder(at.into()), self.mark.clone());
        }
        match files::parent(at).filter(|d| folder::is_dir(d)) {
            Some(d) => (Place::Folder(d), vec![files::name(at).into()]),
            None => (Place::Home, vec![]),
        }
    }
}

/// Have the file manager show something, or start it for that. Takes a moment, so not for the thread of the bar.
pub fn show(v: &Visit) -> bool {
    util::earn_foreground();
    if frame::hand_over(v) {
        return true;
    }
    wins::let_forward();
    std::env::current_exe().is_ok_and(|exe| Command::new(exe).arg("--files").arg(&v.at).args(&v.mark).spawn().is_ok())
}
/// Show what a window of Explorer has been opened for; `explorer` has hidden it.
pub fn replace(win: isize) {
    explorer::replace(win, |s, mark| {
        let at = match s {
            Shows::Folder(p) => p.as_str(),
            Shows::Home => "",
            Shows::Bin => BIN,
            Shows::Other => return false,
        };
        show(&Visit { new: false, at: at.into(), mark: mark.to_vec() })
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arrives_as_it_was_sent() {
        for v in [Visit::default(), Visit::to(r"C:\A b"), Visit { new: true, at: r"C:\x".into(), mark: vec!["a.txt".into(), "ção.png".into()] }] {
            assert_eq!(Visit::read(v.new, &v.text()), v);
        }
        assert_eq!(Visit::file(r"C:\x\a.txt"), Visit { new: false, at: r"C:\x".into(), mark: vec!["a.txt".into()] });
        assert_eq!(Visit::file(r"C:\"), Visit::to(r"C:\"));
        assert_eq!(Visit::from_args(&[]), Visit::default());
    }
    #[test]
    fn leads_to_a_place() {
        assert_eq!(Visit::default().place(), (Place::Home, vec![]));
        assert_eq!(Visit::to(BIN).place(), (Place::Bin, vec![]));
        assert_eq!(Visit::to(TUNE).place(), (Place::Home, vec![]));
        assert_eq!(Visit::to(r"C:\there\is no such\file.txt").place().0, Place::Home);
        let exe = std::env::current_exe().unwrap();
        let (dir, name) = (exe.parent().unwrap().to_string_lossy().into_owned(), exe.file_name().unwrap().to_string_lossy().into_owned());
        assert_eq!(Visit::to(&format!("\"{}\"", exe.display())).place(), (Place::Folder(dir.clone()), vec![name.clone()]));
        assert_eq!(Visit { new: false, at: dir.clone(), mark: vec![name.clone()] }.place(), (Place::Folder(dir), vec![name]));
    }
}
