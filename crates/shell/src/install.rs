//! Everything written outside the data folder: starting with Windows and the installed copy (what is
//! written for Claude Code is in `claude.rs`). All of it belongs to the current user and can be undone.
use crate::files::frame;
use crate::win::{call, Call};
use smooth_core::i18n::tr;
use smooth_core::{APP, EXE, FORMERLY};
use smooth_platform::{apps, taskbar, util};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;
use windows::core::{Error, HSTRING};
use windows::Win32::Foundation::E_FAIL;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows::Win32::System::Registry::HKEY_CURRENT_USER;
use windows::Win32::System::Threading::CREATE_NO_WINDOW;
use windows::Win32::UI::WindowsAndMessaging::*;

type Done = windows::core::Result<()>;

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
/// Task Manager's switch for it.
const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
const UNINSTALL: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall";
const REMOVE: &str = concat!(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\", env!("BRAND_NAME"));

fn exe() -> PathBuf {
    std::env::current_exe().unwrap_or_default()
}
fn wrong(m: impl std::fmt::Display) -> Error {
    Error::new(E_FAIL, m.to_string())
}

pub fn autostart() -> bool {
    starts(APP)
}
fn starts(name: &str) -> bool {
    let off = util::reg_bytes(HKEY_CURRENT_USER, APPROVED, name).is_some_and(|b| b.first().is_some_and(|b| b & 1 != 0));
    !off && util::reg_text(HKEY_CURRENT_USER, RUN, name).is_some()
}
pub fn set_autostart(on: bool) -> Done {
    util::reg_delete(HKEY_CURRENT_USER, APPROVED, APP);
    if on {
        util::reg_set_text(HKEY_CURRENT_USER, RUN, APP, &format!("\"{}\"", exe().display()))
    } else {
        util::reg_delete(HKEY_CURRENT_USER, RUN, APP);
        Ok(())
    }
}

fn folder(var: &str, rest: &str) -> PathBuf {
    PathBuf::from(std::env::var_os(var).unwrap_or_default()).join(rest)
}
fn home() -> PathBuf {
    folder("LOCALAPPDATA", concat!(r"Programs\", env!("BRAND_NAME")))
}
fn shortcut(name: &str) -> PathBuf {
    folder("APPDATA", r"Microsoft\Windows\Start Menu\Programs").join(format!("{name}.lnk"))
}
/// The installed copy. It keeps its file, even if the program has another name by now.
fn installed() -> PathBuf {
    util::reg_text(HKEY_CURRENT_USER, REMOVE, "DisplayIcon").map_or_else(|| home().join(EXE), PathBuf::from)
}

/// Somebody put the program elsewhere, or it got another name: it goes on with what was kept for it.
pub fn moved() {
    // Whoever chose a folder with a variable wants everything else to be left alone.
    if std::env::var_os("SMOOTH_HOME").is_some() {
        return;
    }
    // Windows would look for it in vain.
    if starts(APP) && util::reg_text(HKEY_CURRENT_USER, RUN, APP).is_some_and(|p| !Path::new(p.trim_matches('"')).exists()) {
        let _ = set_autostart(true);
    }
    if FORMERLY.is_empty() || FORMERLY == APP {
        return;
    }
    let now = util::data_dir();
    carry(&now.with_file_name(FORMERLY), &now);
    let on = starts(FORMERLY);
    if util::reg_text(HKEY_CURRENT_USER, RUN, FORMERLY).is_some() && (!on || set_autostart(true).is_ok()) {
        util::reg_delete(HKEY_CURRENT_USER, RUN, FORMERLY);
        util::reg_delete(HKEY_CURRENT_USER, APPROVED, FORMERLY);
    }
    let before = format!("{UNINSTALL}\\{FORMERLY}");
    let here = exe();
    if util::reg_text(HKEY_CURRENT_USER, &before, "DisplayIcon").is_some_and(|p| Path::new(&p) == here) && list(&here).is_ok() {
        util::reg_delete_tree(HKEY_CURRENT_USER, &before);
        let _ = std::fs::remove_file(shortcut(FORMERLY));
    }
}
/// Move what is in a folder to another one, without touching what is there already.
fn carry(from: &Path, to: &Path) {
    let Ok(all) = std::fs::read_dir(from) else { return };
    if std::fs::create_dir_all(to).is_err() {
        return;
    }
    for f in all.flatten() {
        let there = to.join(f.file_name());
        if !there.exists() {
            let _ = std::fs::rename(f.path(), there);
        }
    }
    // Only if nothing is left in it.
    let _ = std::fs::remove_dir(from);
}

/// Ask the running copy to leave, and wait until its file is free.
fn stop(file: &Path) -> Done {
    call(Call::Quit);
    frame::dismiss();
    for _ in 0..60 {
        if !file.exists() || std::fs::OpenOptions::new().write(true).open(file).is_ok() {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Err(wrong(tr("Smooth is still running")))
}

/// Give a copy a shortcut and an entry in *Installed apps*.
fn list(file: &Path) -> Done {
    // Shortcuts are written by a COM object. Whoever has another kind of apartment already can use it too.
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let path = file.to_string_lossy();
    apps::write_link(&shortcut(APP), &path, "", tr("A shell for Windows 11"))?;
    let size = file.metadata().map(|m| m.len() / 1024).unwrap_or(0) as u32;
    for (k, v) in [
        ("DisplayName", APP),
        ("DisplayVersion", env!("CARGO_PKG_VERSION")),
        ("Publisher", APP),
        ("DisplayIcon", &path),
        ("InstallLocation", &file.parent().unwrap_or(file).to_string_lossy()),
        ("UninstallString", &format!("\"{path}\" --uninstall")),
    ] {
        util::reg_set_text(HKEY_CURRENT_USER, REMOVE, k, v)?;
    }
    for (k, v) in [("EstimatedSize", size), ("NoModify", 1), ("NoRepair", 1)] {
        util::reg_set_u32(HKEY_CURRENT_USER, REMOVE, k, v)?;
    }
    Ok(())
}

/// Copy this program to the user's programs, with a shortcut and an entry in Installed apps.
pub fn install() -> Done {
    let (from, to) = (exe(), installed());
    if from != to {
        stop(&to)?;
        std::fs::create_dir_all(to.parent().unwrap_or(&to)).map_err(wrong)?;
        std::fs::copy(&from, &to).map_err(wrong)?;
    }
    let path = to.to_string_lossy();
    list(&to)?;
    if from != to {
        // From now on Windows starts the installed copy, not the downloaded one.
        if util::reg_text(HKEY_CURRENT_USER, RUN, APP).is_some() {
            util::reg_set_text(HKEY_CURRENT_USER, RUN, APP, &format!("\"{path}\""))?;
        }
        Command::new(&to).spawn().map_err(wrong)?;
    }
    Ok(())
}

/// After an update: *Installed apps* in Windows should show the version that is there now.
pub fn refresh() {
    let to = installed();
    if exe() != to || util::reg_text(HKEY_CURRENT_USER, REMOVE, "DisplayVersion").is_none() {
        return;
    }
    let size = to.metadata().map(|m| m.len() / 1024).unwrap_or(0) as u32;
    let _ = util::reg_set_text(HKEY_CURRENT_USER, REMOVE, "DisplayVersion", env!("CARGO_PKG_VERSION"));
    let _ = util::reg_set_u32(HKEY_CURRENT_USER, REMOVE, "EstimatedSize", size);
}

/// Undo all of it. Settings and lists are deleted only when the user says so.
pub fn uninstall() -> Done {
    let ask = |text: &str, kind| unsafe { MessageBoxW(None, &HSTRING::from(text), &HSTRING::from(APP), kind | MB_SETFOREGROUND) };
    if ask(tr("Remove Smooth from this computer?"), MB_YESNO | MB_ICONQUESTION) != IDYES {
        return Ok(());
    }
    let to = installed();
    let home = to.parent().unwrap_or(&to).to_path_buf();
    call(Call::Quit);
    frame::dismiss();
    std::thread::sleep(Duration::from_millis(1500));
    taskbar::restore();
    crate::claude::disconnect();
    set_autostart(false)?;
    let _ = std::fs::remove_file(shortcut(APP));
    crate::update::clean_beside(&to);
    util::reg_delete_tree(HKEY_CURRENT_USER, REMOVE);
    // A folder chosen by a variable may hold more than our files.
    let ours = std::env::var_os("SMOOTH_HOME").is_none() && util::data_dir().exists();
    if ours && ask(tr("Delete your settings, notes and lists too?"), MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2) == IDYES {
        let _ = std::fs::remove_dir_all(util::data_dir());
    } else if ours {
        smooth_core::store::forget(&util::data_dir());
    }
    ask(tr("Smooth has been removed."), MB_OK | MB_ICONINFORMATION);
    if exe() == to {
        // A running program cannot delete itself, so a command does it a moment later:
        // this one file, and its folder if nothing else is in it.
        let line = format!("/C ping -n 4 127.0.0.1 >nul & del /q \"{}\" & rmdir \"{}\"", to.display(), home.display());
        Command::new("cmd.exe").raw_arg(line).current_dir(std::env::temp_dir()).creation_flags(CREATE_NO_WINDOW.0).spawn().map_err(wrong)?;
    } else {
        let _ = std::fs::remove_file(&to);
        let _ = std::fs::remove_dir(home);
    }
    Ok(())
}

pub fn failed(e: &Error) {
    if std::env::var_os("SMOOTH_TEST").is_some() {
        return eprintln!("{e}");
    }
    unsafe {
        MessageBoxW(None, &HSTRING::from(e.message()), &HSTRING::from(APP), MB_OK | MB_ICONERROR);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn settings_move_along() {
        let dir = std::env::temp_dir().join(format!("smooth-moved-{}", std::process::id()));
        let (old, new) = (dir.join("Old"), dir.join("New"));
        std::fs::create_dir_all(old.join("stash")).unwrap();
        std::fs::create_dir_all(&new).unwrap();
        for (f, s) in [(old.join("config.toml"), "mine"), (old.join("stash").join("1.png"), "a picture"), (old.join("files.toml"), "older"), (new.join("files.toml"), "newer")] {
            std::fs::write(f, s).unwrap();
        }
        carry(&old, &new);
        let read = |f: &str| std::fs::read_to_string(new.join(f)).unwrap();
        assert_eq!((read("config.toml"), read(r"stash\1.png"), read("files.toml")), ("mine".into(), "a picture".into(), "newer".into()));
        // Nothing is thrown away that could not be moved.
        assert!(old.join("files.toml").exists() && !old.join("config.toml").exists());
        std::fs::remove_file(old.join("files.toml")).unwrap();
        carry(&old, &new);
        assert!(!old.exists());
        carry(&old, &new);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
