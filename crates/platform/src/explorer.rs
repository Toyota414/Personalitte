//! The folder windows of Windows' own Explorer, whose place the file manager takes. "Open file location", a folder on
//! the desktop, the folder of a download: whatever opens one, the same folder is shown by us instead.
//!
//! Nothing is put into Explorer for this and nothing is changed in Windows. A window of it that has just come up is
//! hidden, asked what it shows, in the way any script may ask it, and closed. Without us everything is as it was.
use crate::util::{hwnd, take, thread};
use smooth_core::files;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Whether new windows are to be replaced.
pub static TAKE: AtomicBool = AtomicBool::new(false);
/// Until then, in milliseconds since the start of Windows, a new window is meant to be there.
static LEAVE: AtomicU64 = AtomicU64::new(0);
/// Hidden, and not decided about yet.
static HIDDEN: Mutex<Vec<isize>> = Mutex::new(vec![]);
/// We are about to show these again.
static BACK: Mutex<Vec<isize>> = Mutex::new(vec![]);

/// Somebody wants to see Explorer itself: leave the next window alone.
pub fn leave_next() {
    LEAVE.store(unsafe { GetTickCount64() } + 6000, Relaxed);
}

/// Take no more of them. One that is still being asked what it shows is seen again rather than lost.
pub fn stop() {
    TAKE.store(false, Relaxed);
    let since = Instant::now();
    while !HIDDEN.lock().unwrap().is_empty() && since.elapsed() < Duration::from_millis(800) {
        std::thread::sleep(Duration::from_millis(20));
    }
    for w in HIDDEN.lock().unwrap().drain(..) {
        let _ = unsafe { ShowWindowAsync(hwnd(w), SW_SHOW) };
    }
}

pub(crate) fn is_folder_window(class: &str) -> bool {
    matches!(class, "CabinetWClass" | "ExploreWClass")
}
/// A folder window has come up. It need not be new: Explorer keeps one ready, hidden, for the next time.
/// `true`: it is hidden again and waits for `replace`.
pub(crate) fn came(h: HWND) -> bool {
    let id = h.0 as isize;
    let mut hidden = HIDDEN.lock().unwrap();
    if hidden.contains(&id) {
        // It was not finished yet and shows itself once more.
        hide(h);
        return false;
    }
    let mut back = BACK.lock().unwrap();
    let ours = back.contains(&id);
    back.retain(|w| *w != id);
    if ours || !TAKE.load(Relaxed) || LEAVE.swap(0, Relaxed) > unsafe { GetTickCount64() } {
        return false;
    }
    hidden.push(id);
    hide(h);
    true
}
fn hide(h: HWND) {
    let h = h.0 as isize;
    // Explorer has a lot to do right now. Asked nicely it would hide when it is done, and be seen until then. Like this
    // it is hidden at once and told afterwards, which takes as long as it takes.
    thread("hide", move || unsafe {
        let _ = SetWindowPos(hwnd(h), None, 0, 0, 0, 0, SWP_HIDEWINDOW | SWP_NOSENDCHANGING | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
    });
}

/// What a folder window shows.
#[derive(Clone, Debug, PartialEq)]
pub enum Shows {
    Folder(String),
    /// "This PC", "Quick access" or "Home".
    Home,
    Bin,
    /// Something that is not a folder on a disk: the control panel, a phone, an archive.
    Other,
}

/// The window of what is in the list of folder windows.
unsafe fn window(d: &IDispatch) -> Option<HWND> {
    const DISPID_HWND: i32 = -515;
    let mut v = VARIANT::default();
    unsafe { d.Invoke(DISPID_HWND, &GUID::zeroed(), 0, DISPATCH_PROPERTYGET, &DISPPARAMS::default(), Some(&mut v), None, None) }.ok()?;
    i64::try_from(&v).ok().map(|w| hwnd(w as isize))
}
/// Everything that can be asked of the one tab a new window has.
fn view(win: HWND) -> Option<IFolderView2> {
    unsafe {
        let all: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_ALL).ok()?;
        (0..all.Count().ok()?).rev().find_map(|i| {
            let d = all.Item(&VARIANT::from(i)).ok()?;
            if window(&d)? != win {
                return None;
            }
            let b: IShellBrowser = d.cast::<IServiceProvider>().ok()?.QueryService(&SID_STopLevelBrowser).ok()?;
            b.QueryActiveShellView().ok()?.cast().ok()
        })
    }
}
fn place(v: &IFolderView2) -> Option<Shows> {
    unsafe {
        let id = v.GetFolder::<IPersistFolder2>().ok()?.GetCurFolder().ok()?;
        let i = SHCreateItemFromIDList::<IShellItem>(id);
        CoTaskMemFree(Some(id as _));
        let i = i.ok()?;
        let name = |how| i.GetDisplayName(how).map(take).unwrap_or_default();
        Some(sort(&name(SIGDN_FILESYSPATH), &name(SIGDN_DESKTOPABSOLUTEPARSING), crate::folder::is_dir))
    }
}
/// `path`: where it is on a disk, `parsing`: what the shell calls it.
fn sort(path: &str, parsing: &str, is_dir: impl Fn(&str) -> bool) -> Shows {
    let last = parsing.rsplit('\\').next().unwrap_or_default().to_ascii_lowercase();
    match last.as_str() {
        "::{645ff040-5081-101b-9f08-00aa002f954e}" => return Shows::Bin,
        "::{20d04fe0-3aea-1069-a2d8-08002b30309d}" | "::{679f85cb-0220-4080-b29b-5540cc05aab6}" | "::{f874310e-b6b7-47dc-bc84-b9e6b38f5903}" => return Shows::Home,
        _ => {}
    }
    // Windows shows the fonts and its assemblies in a way of its own.
    let own = std::env::var("SystemRoot").is_ok_and(|w| ["Fonts", "assembly"].iter().any(|n| files::same(&files::join(&w, n), path)));
    if path.is_empty() || own || !is_dir(path) {
        Shows::Other
    } else {
        Shows::Folder(path.into())
    }
}
fn marked(v: &IFolderView2) -> Vec<String> {
    unsafe {
        let Ok(all) = v.GetSelection(false) else { return vec![] };
        (0..all.GetCount().unwrap_or(0).min(2000)).filter_map(|n| all.GetItemAt(n).ok()?.GetDisplayName(SIGDN_PARENTRELATIVEPARSING).ok().map(take)).collect()
    }
}

/// How long a window may take to say what it shows.
const PATIENCE: Duration = Duration::from_millis(4000);
/// Files that are to be marked are marked after they have been listed. Longer than this nobody waits for it.
const MARKS: Duration = Duration::from_millis(1500);

/// Take the place of a window that `wins::watch` has reported. `show` gets the folder at once, and once more with the
/// files that are marked there, as soon as that is known. `false`: it could not show it. Takes a moment.
pub fn replace(win: isize, show: impl Fn(&Shows, &[String]) -> bool) {
    let (h, since) = (hwnd(win), Instant::now());
    let there = || unsafe { IsWindow(Some(h)) }.as_bool();
    let mut found = None;
    while found.is_none() && there() && since.elapsed() < PATIENCE {
        found = view(h).and_then(|v| Some((place(&v)?, v)));
        if found.is_none() {
            std::thread::sleep(Duration::from_millis(15));
        }
    }
    let known = found.filter(|(p, _)| *p != Shows::Other).filter(|(p, v)| {
        let first = marked(v);
        if !show(p, &first) {
            return false;
        }
        let since = Instant::now();
        while first.is_empty() && there() && since.elapsed() < MARKS {
            std::thread::sleep(Duration::from_millis(30));
            let m = marked(v);
            if !m.is_empty() {
                show(p, &m);
                break;
            }
        }
        true
    });
    HIDDEN.lock().unwrap().retain(|w| *w != win);
    unsafe {
        if known.is_some() {
            let _ = PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0));
        } else if there() {
            BACK.lock().unwrap().push(win);
            let _ = ShowWindowAsync(h, SW_SHOW);
            crate::wins::front(win);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_can_be_shown_and_what_cannot() {
        let ask = |path: &str, parsing: &str| sort(path, parsing, |p| !p.ends_with(".zip"));
        assert_eq!(ask(r"C:\Games", r"C:\Games"), Shows::Folder(r"C:\Games".into()));
        // Documents, reached through "This PC".
        assert_eq!(ask(r"C:\Users\a\Documents", r"::{20D04FE0-3AEA-1069-A2D8-08002B30309D}\::{D3162B92-9365-467A-956B-92703ACA08AF}"), Shows::Folder(r"C:\Users\a\Documents".into()));
        assert_eq!(ask("", "::{20D04FE0-3AEA-1069-A2D8-08002B30309D}"), Shows::Home);
        assert_eq!(ask("", "::{645FF040-5081-101B-9F08-00AA002F954E}"), Shows::Bin);
        for (path, parsing) in [("", r"::{26EE0668-A00A-44D7-9371-BEB064C98683}\0"), ("", r"::{20D04FE0-3AEA-1069-A2D8-08002B30309D}\\\?\usb#vid_04e8"), (r"C:\a.zip", r"C:\a.zip"), ("", "")] {
            assert_eq!(ask(path, parsing), Shows::Other, "{parsing}");
        }
        if let Ok(w) = std::env::var("SystemRoot") {
            let fonts = format!(r"{w}\Fonts");
            assert_eq!(ask(&fonts, &fonts), Shows::Other);
        }
    }
}
