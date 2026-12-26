//! Programs that do something with files: 7-Zip and WinRAR, and those that can open a kind of file.
use crate::apps;
use crate::folder;
use crate::image::Pixels;
use crate::util::{reg_text, take, thread};
use smooth_core::files;
use smooth_core::pack::{commands, Job, Packer};
use std::os::windows::process::CommandExt;
use std::path::Path;
use windows::core::*;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Shell::*;

/// One of the two that is installed.
#[derive(Clone, Debug)]
pub struct Tool {
    pub packer: Packer,
    /// The program with windows of its own.
    exe: String,
    pub icon: Option<Pixels>,
}

/// Those that are installed. Loads their icons.
pub fn tools(px: i32) -> Vec<Tool> {
    let with = |packer, places: Vec<Option<String>>, show: &str| {
        let exe = places.into_iter().flatten().find(|p| Path::new(p).is_file())?;
        // The one that does the work of 7-Zip has no icon worth showing.
        let icon = apps::icon(&files::join(&files::parent(&exe)?, show), px);
        Some(Tool { packer, exe, icon })
    };
    let seven = |root| reg_text(root, r"SOFTWARE\7-Zip", "Path").map(|p| files::join(&p, "7zG.exe"));
    let paths = r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\WinRAR.exe";
    let usual = |p: &str| Some(files::join(&std::env::var("ProgramFiles").ok()?, p));
    [
        with(Packer::SevenZip, vec![seven(HKEY_LOCAL_MACHINE), seven(HKEY_CURRENT_USER), usual(r"7-Zip\7zG.exe")], "7zFM.exe"),
        with(Packer::WinRar, vec![reg_text(HKEY_LOCAL_MACHINE, paths, ""), reg_text(HKEY_CURRENT_USER, paths, ""), usual(r"WinRAR\WinRAR.exe")], "WinRAR.exe"),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// Have it done. The program shows how far it is, asks what it has to and says what went wrong.
pub fn run(t: &Tool, job: Job, paths: Vec<String>) {
    /// A command line has room for 32767 letters.
    const ROOM: usize = 30_000;
    let (packer, mut exe) = (t.packer, t.exe.clone());
    if (packer, job) == (Packer::SevenZip, Job::Open) {
        exe = exe.replace("7zG.exe", "7zFM.exe");
    }
    thread("pack", move || {
        let long = paths.iter().map(|p| p.encode_utf16().count() + 3).sum::<usize>() > ROOM;
        let list = std::env::temp_dir().join(format!("{}-{}.txt", smooth_core::APP, std::process::id()));
        if long && std::fs::write(&list, paths.join("\r\n")).is_err() {
            return;
        }
        let name = list.to_string_lossy().into_owned();
        let dir = paths.first().and_then(|p| files::parent(p)).unwrap_or_default();
        for c in commands(packer, job, &paths, long.then_some(name.as_str()), |p| Path::new(p).exists()) {
            let Ok(mut p) = std::process::Command::new(&exe).raw_arg(c).current_dir(&dir).spawn() else { break };
            // One archive after the other, or they would ask and show their progress all at once.
            if job != Job::Open && (long || paths.len() > 1) {
                let _ = p.wait();
            }
        }
        if long {
            let _ = std::fs::remove_file(&list);
        }
    });
}

/// A program Windows recommends for a kind of file.
#[derive(Clone, Debug)]
pub struct Opener {
    /// What Windows knows it by.
    id: String,
    pub name: String,
    pub icon: Option<Pixels>,
}
fn handlers(path: &str) -> Vec<IAssocHandler> {
    let ext = files::ext(files::name(path));
    if ext.is_empty() {
        return vec![];
    }
    unsafe {
        let Ok(e) = SHAssocEnumHandlers(&HSTRING::from(format!(".{ext}")), ASSOC_FILTER_RECOMMENDED) else { return vec![] };
        std::iter::from_fn(|| {
            let mut one = [None];
            let mut n = 0;
            e.Next(&mut one, Some(&mut n)).ok()?;
            one[0].take().filter(|_| n == 1)
        })
        .take(24)
        .collect()
    }
}
/// The programs for this file, with their icons.
pub fn openers(path: &str, px: i32) -> Vec<Opener> {
    let mut v: Vec<Opener> = vec![];
    for h in handlers(path) {
        unsafe {
            let (Ok(id), Ok(name)) = (h.GetName(), h.GetUIName()) else { continue };
            let (id, name) = (take(id), take(name));
            if name.is_empty() || v.iter().any(|o| o.name == name) {
                continue;
            }
            // An app from the store is known by its id, any other by its file.
            let app = h.cast::<IObjectWithAppUserModelID>().ok().and_then(|a| a.GetAppID().ok()).map(take);
            let icon = Some(&id).filter(|p| Path::new(p).is_file()).or(app.as_ref()).and_then(|p| apps::icon(p, px));
            v.push(Opener { id, name, icon });
        }
    }
    v
}
/// Open a file with one of them.
pub fn open_by(path: &str, o: &Opener) {
    let (path, id) = (path.to_string(), o.id.clone());
    folder::apartment("open by", move || unsafe {
        let by = handlers(&path).into_iter().find(|h| h.GetName().is_ok_and(|n| take(n) == id));
        if let (Some(h), Ok(d)) = (by, folder::data(&[path])) {
            let _ = h.Invoke(&d);
        }
    });
}
