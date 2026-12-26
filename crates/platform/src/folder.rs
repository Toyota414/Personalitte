//! Folders, and what is done to files: listing, watching, copying, the recycle bin, the menu of Windows.
use crate::image::{self, Pixels};
use crate::util::{hwnd, take, text};
use smooth_core::files::{self, Entry};
use smooth_core::i18n::tr;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::DeleteObject;
use windows::Win32::Storage::EnhancedStorage::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Diagnostics::Debug::{SetThreadErrorMode, SEM_FAILCRITICALERRORS};
use windows::Win32::System::Environment::ExpandEnvironmentStringsW;
use windows::Win32::System::Ole::{IDropTarget, OleInitialize, OleUninitialize};
use windows::Win32::System::SystemServices::{SFGAO_FOLDER, SFGAO_STREAM};
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::PropertiesSystem::PSGetPropertyKeyFromName;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Why a folder cannot be shown.
#[derive(Clone, Debug, PartialEq)]
pub enum Trouble {
    Gone,
    Denied,
    Other(String),
}
fn trouble(e: Error) -> Trouble {
    let is = |v: &[WIN32_ERROR]| v.iter().any(|c| e.code() == c.to_hresult());
    if is(&[ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND, ERROR_INVALID_NAME, ERROR_BAD_NETPATH, ERROR_BAD_NET_NAME, ERROR_NOT_READY, ERROR_DIRECTORY, ERROR_BAD_PATHNAME]) {
        Trouble::Gone
    } else if is(&[ERROR_ACCESS_DENIED]) {
        Trouble::Denied
    } else {
        Trouble::Other(e.message())
    }
}

/// A path that may be longer than the 260 letters most functions stop at.
fn long(p: &str) -> HSTRING {
    if p.len() < 240 || p.starts_with(r"\\?\") {
        p.into()
    } else if let Some(net) = p.strip_prefix(r"\\") {
        format!(r"\\?\UNC\{net}").into()
    } else {
        format!(r"\\?\{p}").into()
    }
}
fn seconds(t: FILETIME) -> i64 {
    ((t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64) as i64 / 10_000_000 - 11_644_473_600
}

/// What is in a folder. What is hidden and belongs to the system stays out of sight, whoever asks.
pub fn list(dir: &str, hidden: bool) -> std::result::Result<Vec<Entry>, Trouble> {
    let mut out = vec![];
    unsafe {
        let mut d = WIN32_FIND_DATAW::default();
        let all = long(&files::join(dir, "*"));
        let h = match FindFirstFileExW(&all, FindExInfoBasic, &mut d as *mut _ as _, FindExSearchNameMatch, None, FIND_FIRST_EX_LARGE_FETCH) {
            Ok(h) => h,
            // An empty disk does not even have `.` in it.
            Err(e) if e.code() == ERROR_FILE_NOT_FOUND.to_hresult() && is_dir(dir) => return Ok(out),
            Err(e) => return Err(trouble(e)),
        };
        loop {
            let has = |f: FILE_FLAGS_AND_ATTRIBUTES| d.dwFileAttributes & f.0 != 0;
            let name = text(&d.cFileName);
            let secret = has(FILE_ATTRIBUTE_HIDDEN);
            if name != "." && name != ".." && !(secret && (!hidden || has(FILE_ATTRIBUTE_SYSTEM))) {
                let folder = has(FILE_ATTRIBUTE_DIRECTORY);
                // Only these can have another name, and few do. Asking takes a while.
                let special = folder && (has(FILE_ATTRIBUTE_READONLY) || has(FILE_ATTRIBUTE_SYSTEM));
                let (label, own) = if special { dress(&files::join(dir, &name)) } else { (None, false) };
                out.push(Entry {
                    label: label.filter(|l| *l != name),
                    name,
                    dir: None,
                    folder,
                    own,
                    hidden: secret,
                    cloud: has(FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS) || has(FILE_ATTRIBUTE_RECALL_ON_OPEN) || has(FILE_ATTRIBUTE_OFFLINE),
                    size: if folder { 0 } else { (d.nFileSizeHigh as u64) << 32 | d.nFileSizeLow as u64 },
                    modified: seconds(d.ftLastWriteTime),
                });
            }
            if FindNextFileW(h, &mut d).is_err() {
                break;
            }
        }
        let _ = FindClose(h);
    }
    Ok(out)
}
/// The name Windows shows for a folder, and whether it has an icon of its own.
fn dress(path: &str) -> (Option<String>, bool) {
    static PLAIN: std::sync::OnceLock<i32> = std::sync::OnceLock::new();
    let ask = |p: &str, at, what| {
        let mut i = SHFILEINFOW::default();
        let ok = unsafe { SHGetFileInfoW(&HSTRING::from(p), at, Some(&mut i), size_of::<SHFILEINFOW>() as u32, SHGFI_SYSICONINDEX | what) };
        (ok != 0).then_some(i)
    };
    let plain = *PLAIN.get_or_init(|| ask("x", FILE_ATTRIBUTE_DIRECTORY, SHGFI_USEFILEATTRIBUTES).map_or(-1, |i| i.iIcon));
    match ask(path, Default::default(), SHGFI_DISPLAYNAME) {
        Some(i) => (Some(text(&i.szDisplayName)).filter(|t| !t.is_empty()), i.iIcon != plain),
        None => (None, false),
    }
}
fn attributes(p: &str) -> Option<u32> {
    Some(unsafe { GetFileAttributesW(&long(p)) }).filter(|a| *a != INVALID_FILE_ATTRIBUTES)
}
pub fn is_dir(p: &str) -> bool {
    attributes(p).is_some_and(|a| a & FILE_ATTRIBUTE_DIRECTORY.0 != 0)
}
pub fn exists(p: &str) -> bool {
    attributes(p).is_some()
}
/// What Windows calls files of a kind: `Documento de texto` for `txt`.
pub fn kind(ext: &str, folder: bool) -> String {
    let mut i = SHFILEINFOW::default();
    let (name, at) = if folder { ("x".into(), FILE_ATTRIBUTE_DIRECTORY) } else { (format!("x.{ext}"), FILE_ATTRIBUTE_NORMAL) };
    unsafe {
        SHGetFileInfoW(&HSTRING::from(name.trim_end_matches('.')), at, Some(&mut i), size_of::<SHFILEINFOW>() as u32, SHGFI_TYPENAME | SHGFI_USEFILEATTRIBUTES);
    }
    text(&i.szTypeName)
}

/// A handle that two threads share.
struct Shared(HANDLE);
unsafe impl Send for Shared {}
unsafe impl Sync for Shared {}
impl Drop for Shared {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}
/// Says when something in a folder changes, for as long as this lives. It costs nothing while nothing does.
pub struct Watch(Arc<Shared>);
impl Watch {
    pub fn new(dir: &str, subtree: bool, post: impl Fn() + Send + 'static) -> Option<Watch> {
        let what = FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_DIR_NAME | FILE_NOTIFY_CHANGE_ATTRIBUTES | FILE_NOTIFY_CHANGE_SIZE | FILE_NOTIFY_CHANGE_LAST_WRITE;
        unsafe {
            let change = FindFirstChangeNotificationW(&long(dir), subtree, what).ok().filter(|h| !h.is_invalid())?.0 as isize;
            let Ok(stop) = CreateEventW(None, true, false, None) else {
                let _ = FindCloseChangeNotification(HANDLE(change as _));
                return None;
            };
            let stop = Arc::new(Shared(stop));
            let mine = stop.clone();
            crate::util::thread("folder", move || {
                let change = HANDLE(change as _);
                while WaitForMultipleObjects(&[change, mine.0], false, INFINITE) == WAIT_OBJECT_0 {
                    // Changes come in heaps: wait for the rest of this one.
                    if WaitForSingleObject(mine.0, 150) == WAIT_OBJECT_0 {
                        break;
                    }
                    if FindNextChangeNotification(change).is_err() {
                        break;
                    }
                    post();
                    // Something that is written to all the time does not need telling all the time.
                    if WaitForSingleObject(mine.0, 250) == WAIT_OBJECT_0 {
                        break;
                    }
                }
                let _ = FindCloseChangeNotification(change);
            });
            Some(Watch(stop))
        }
    }
}
impl Drop for Watch {
    fn drop(&mut self) {
        unsafe {
            let _ = SetEvent(self.0 .0);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spot {
    Desktop,
    Downloads,
    Documents,
    Pictures,
    Music,
    Videos,
    Cloud,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Known {
    pub spot: Spot,
    pub path: String,
    pub name: String,
}
/// The folders everybody has.
pub fn known() -> Vec<Known> {
    let all = [
        (Spot::Desktop, FOLDERID_Desktop),
        (Spot::Downloads, FOLDERID_Downloads),
        (Spot::Documents, FOLDERID_Documents),
        (Spot::Pictures, FOLDERID_Pictures),
        (Spot::Music, FOLDERID_Music),
        (Spot::Videos, FOLDERID_Videos),
        (Spot::Cloud, FOLDERID_SkyDrive),
    ];
    all.into_iter()
        .filter_map(|(spot, id)| {
            let path = unsafe { SHGetKnownFolderPath(&id, KF_FLAG_DEFAULT, None) }.ok().map(take)?;
            if !is_dir(&path) {
                return None;
            }
            let name = dress(&path).0.unwrap_or_else(|| files::name(&path).to_string());
            Some(Known { spot, path, name })
        })
        .collect()
}
pub fn profile() -> String {
    std::env::var("USERPROFILE").unwrap_or_default()
}

/// A folder that is pinned in Windows, where Explorer and every window for opening files show it too.
#[derive(Clone, Debug, PartialEq)]
pub struct Pin {
    pub path: String,
    pub name: String,
    /// It has an icon of its own.
    pub own: bool,
}
/// "Quick access". Folders that are only used often are in it as well.
const QUICK: PCWSTR = w!("shell:::{679f85cb-0220-4080-b29b-5540cc05aab6}");
unsafe fn quick(f: &mut dyn FnMut(&IShellItem2, String)) -> Result<()> {
    unsafe {
        let mut pinned = PROPERTYKEY::default();
        PSGetPropertyKeyFromName(w!("System.Home.IsPinned"), &mut pinned)?;
        let all: IEnumShellItems = SHCreateItemFromParsingName::<_, _, IShellItem>(QUICK, None)?.BindToHandler(None, &BHID_EnumItems)?;
        loop {
            let mut one = [None];
            if all.Next(&mut one, None).is_err() {
                return Ok(());
            }
            let Some(i) = one[0].take() else { return Ok(()) };
            let Ok(x) = i.cast::<IShellItem2>() else { continue };
            if x.GetBool(&pinned).is_ok_and(|p| p.as_bool()) {
                if let Ok(path) = i.GetDisplayName(SIGDN_FILESYSPATH).map(take) {
                    f(&x, path);
                }
            }
        }
    }
}
/// The pinned folders, in the order they have there.
pub fn pins() -> Vec<Pin> {
    let mut v = vec![];
    let mut add = |i: &IShellItem2, path: String| {
        let name = unsafe { i.GetDisplayName(SIGDN_NORMALDISPLAY) }.map(take).unwrap_or_else(|_| files::name(&path).to_string());
        v.push(Pin { own: false, path, name });
    };
    let _ = unsafe { quick(&mut add) };
    v
}
/// Look which of them have an icon of their own. For this a disk may have to wake up.
pub fn dress_pins(v: &mut [Pin]) {
    v.iter_mut().for_each(|p| p.own = dress(&p.path).1);
}
/// Pin a folder in Windows, or take it off. Afterwards `done` gets how it is now.
pub fn pin(owner: isize, path: &str, on: bool, done: impl FnOnce(Vec<Pin>) + Send + 'static) {
    let path = path.to_string();
    apartment("pin", move || unsafe {
        let say = |c: Result<IContextMenu>, verb: PCSTR| {
            let (Ok(c), Ok(m)) = (c, CreatePopupMenu()) else { return };
            // It only knows its own words once it has been asked for all of them.
            if c.QueryContextMenu(m, 0, 1, 0x7fff, CMF_NORMAL).is_ok() {
                let i = CMINVOKECOMMANDINFO { cbSize: size_of::<CMINVOKECOMMANDINFO>() as u32, hwnd: hwnd(owner), lpVerb: verb, nShow: SW_SHOWNORMAL.0, ..Default::default() };
                let _ = c.InvokeCommand(&i);
            }
            let _ = DestroyMenu(m);
        };
        if on {
            say(Ids::new(std::slice::from_ref(&path)).array().and_then(|a| a.BindToHandler(None, &BHID_SFUIObject)), s!("pintohome"));
        } else {
            let _ = quick(&mut |i, p| {
                if files::same(&p, &path) {
                    say(i.BindToHandler(None, &BHID_SFUIObject), s!("unpinfromhome"));
                }
            });
        }
        let mut v = pins();
        dress_pins(&mut v);
        done(v);
    });
}
/// Says when the pinned folders may be others.
pub fn watch_pins(post: impl Fn() + Send + 'static) -> Option<Watch> {
    // Windows keeps them like the files an app has opened last.
    let dir = files::join(&std::env::var("APPDATA").ok()?, r"Microsoft\Windows\Recent\AutomaticDestinations");
    let file = files::join(&dir, "f01b4d95cf55d32a.automaticDestinations-ms");
    let time = move || std::fs::metadata(&file).and_then(|m| m.modified()).ok();
    let last = std::cell::Cell::new(time());
    Watch::new(&dir, false, move || {
        // Every other app has a file in there as well.
        let now = time();
        if last.replace(now) != now {
            post();
        }
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiskKind {
    Fixed,
    Removable,
    Network,
    Disc,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Disk {
    pub path: String,
    /// What it was named; may be empty.
    pub name: String,
    pub kind: DiskKind,
    pub total: u64,
    pub free: u64,
}
/// Every disk that has something in it. A sleeping one takes seconds to answer.
pub fn disks() -> Vec<Disk> {
    unsafe {
        // Or Windows asks for a disc to be put in.
        let _ = SetThreadErrorMode(SEM_FAILCRITICALERRORS, None);
        let mask = GetLogicalDrives();
        (0..26u8)
            .filter(|i| mask >> i & 1 == 1)
            .filter_map(|i| {
                let path = format!("{}:\\", (b'A' + i) as char);
                let p = HSTRING::from(&path);
                let kind = match GetDriveTypeW(&p) {
                    2 => DiskKind::Removable,
                    3 | 6 => DiskKind::Fixed,
                    4 => DiskKind::Network,
                    5 => DiskKind::Disc,
                    _ => return None,
                };
                let mut b = [0u16; 64];
                let there = GetVolumeInformationW(&p, Some(&mut b), None, None, None, None).is_ok();
                if !there && matches!(kind, DiskKind::Removable | DiskKind::Disc) {
                    return None;
                }
                let (mut free, mut total) = (0, 0);
                let _ = GetDiskFreeSpaceExW(&p, Some(&mut free), Some(&mut total), None);
                Some(Disk { path, name: text(&b), kind, total, free })
            })
            .collect()
    }
}

/// Where an address leads that somebody typed or pasted.
#[derive(Clone, Debug, PartialEq)]
pub enum Address {
    Folder(String),
    File(String),
    /// Somewhere without a path, for others to open.
    Other(String),
}
pub fn resolve(typed: &str, here: Option<&str>) -> Option<Address> {
    let t = typed.trim().trim_matches('"').trim();
    if t.is_empty() {
        return None;
    }
    unsafe {
        let mut b = vec![0u16; 4096];
        ExpandEnvironmentStringsW(&HSTRING::from(t), Some(&mut b));
        let mut p = text(&b).replace('/', "\\");
        if p == "~" || p.starts_with("~\\") {
            p.replace_range(..1, &profile());
        }
        if t.contains("://") || t.to_lowercase().starts_with("shell:") || t.starts_with("::") {
            let mut id = std::ptr::null_mut();
            if SHParseDisplayName(&HSTRING::from(t), None, &mut id, 0, None).is_err() {
                return None;
            }
            let item: Result<IShellItem> = SHCreateItemFromIDList(id);
            ILFree(Some(id));
            let path = item.ok()?.GetDisplayName(SIGDN_FILESYSPATH).map(take);
            return Some(path.ok().filter(|p| is_dir(p)).map(Address::Folder).unwrap_or(Address::Other(t.into())));
        }
        // `C:` alone means the folder a program was in on that disk, which nobody here means.
        if p.len() == 2 && p.ends_with(':') {
            p.push('\\');
        }
        let rooted = p.get(1..3) == Some(":\\") || p.starts_with("\\\\");
        if !rooted {
            p = files::join(here?, &p);
        }
        // Without `..` in it, and with the letters as they are on the disk.
        let whole = |f: &dyn Fn(&mut [u16]) -> u32| {
            let mut b = vec![0u16; 4096];
            let n = f(&mut b) as usize;
            (n > 0 && n < b.len()).then(|| text(&b))
        };
        let p = whole(&|b| GetFullPathNameW(&HSTRING::from(&p), Some(b), None))?;
        let p = whole(&|b| GetLongPathNameW(&HSTRING::from(&p), Some(b))).unwrap_or(p);
        let mut p = if p.len() > 3 { p.trim_end_matches('\\').to_string() } else { p };
        if p.get(1..2) == Some(":") {
            p[..1].make_ascii_uppercase();
        }
        if is_dir(&p) {
            Some(Address::Folder(p))
        } else {
            exists(&p).then_some(Address::File(p))
        }
    }
}

/// Everything below a folder whose name fits. `found` gets them a few at a time; `false` from it ends the search.
pub fn seek(dir: &str, words: &[String], hidden: bool, found: &mut dyn FnMut(Vec<Entry>, bool) -> bool) {
    let mut next = std::collections::VecDeque::from([dir.to_string()]);
    let (mut some, mut last) = (vec![], Instant::now());
    while let Some(d) = next.pop_front() {
        for mut e in list(&d, hidden).unwrap_or_default() {
            let path = files::join(&d, &e.name);
            // A folder that is only a pointer to another one could lead round in circles.
            if e.folder && attributes(&path).is_some_and(|a| a & FILE_ATTRIBUTE_REPARSE_POINT.0 == 0) {
                next.push_back(path);
            }
            if files::fits(&e.name, words) || e.label.as_ref().is_some_and(|l| files::fits(l, words)) {
                e.dir = Some(d.clone());
                some.push(e);
            }
        }
        if last.elapsed() > Duration::from_millis(120) {
            if !found(std::mem::take(&mut some), false) {
                return;
            }
            last = Instant::now();
        }
    }
    found(some, true);
}

/// A picture of what is in a file, or `None` if there is none.
pub fn picture(path: &str, px: i32) -> Option<Pixels> {
    unsafe {
        let f: IShellItemImageFactory = SHCreateItemFromParsingName(&HSTRING::from(path), None).ok()?;
        let b = f.GetImage(SIZE { cx: px, cy: px }, SIIGBF_RESIZETOFIT | SIIGBF_THUMBNAILONLY).ok()?;
        let p = image::from_hbitmap(b);
        let _ = DeleteObject(b.into());
        p
    }
}
/// The icon of all files of a kind.
pub fn kind_icon(ext: &str, px: i32) -> Option<Pixels> {
    unsafe {
        // The shell makes up an item for a file that does not have to be there.
        let id = SHSimpleIDListFromPath(&HSTRING::from(format!(r"C:\x.{ext}").trim_end_matches('.')));
        if id.is_null() {
            return None;
        }
        let it: Result<IShellItem> = SHCreateItemFromIDList(id);
        ILFree(Some(id));
        crate::apps::icon_of(&it.ok()?, px)
    }
}

// What is thrown away.

/// How many things are in the recycle bin, and how much room they take.
pub fn bin() -> (u64, u64) {
    let mut i = SHQUERYRBINFO { cbSize: size_of::<SHQUERYRBINFO>() as u32, ..Default::default() };
    unsafe {
        let _ = SHQueryRecycleBinW(None, &mut i);
    }
    (i.i64NumItems.max(0) as u64, i.i64Size.max(0) as u64)
}
#[derive(Clone, Debug, PartialEq)]
pub struct Thrown {
    pub entry: Entry,
    /// The folder it was in.
    pub from: String,
    /// Where it is now.
    pub path: String,
    /// What the shell knows it by.
    pub id: Id,
}
/// An item id list, in bytes of our own.
#[derive(Clone, PartialEq)]
pub struct Id(Vec<u8>);
impl std::fmt::Debug for Id {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} bytes", self.0.len())
    }
}
impl Id {
    unsafe fn of(i: &IShellItem) -> Option<Id> {
        unsafe {
            let p = SHGetIDListFromObject(i).ok()?;
            let v = std::slice::from_raw_parts(p as *const u8, ILGetSize(Some(p)) as usize).to_vec();
            ILFree(Some(p));
            Some(Id(v))
        }
    }
    fn ptr(&self) -> *const ITEMIDLIST {
        self.0.as_ptr() as _
    }
    unsafe fn item(&self) -> Result<IShellItem> {
        unsafe { SHCreateItemFromIDList(self.ptr()) }
    }
}
const fn recycle(pid: u32) -> PROPERTYKEY {
    PROPERTYKEY { fmtid: GUID::from_u128(0x9B174B33_40FF_11D2_A27E_00C04FC30871), pid }
}
pub fn thrown() -> Vec<Thrown> {
    let read = || -> Result<Vec<Thrown>> {
        unsafe {
            let folder: IShellItem = SHGetKnownFolderItem(&FOLDERID_RecycleBinFolder, KF_FLAG_DEFAULT, None)?;
            let all: IEnumShellItems = folder.BindToHandler(None, &BHID_EnumItems)?;
            let mut out = vec![];
            loop {
                let mut one = [None];
                if all.Next(&mut one, None).is_err() {
                    break;
                }
                let Some(i) = one[0].take() else { break };
                let Some(id) = Id::of(&i) else { continue };
                let folder = i.GetAttributes(SFGAO_FOLDER | SFGAO_STREAM).is_ok_and(|a| a.contains(SFGAO_FOLDER) && !a.contains(SFGAO_STREAM));
                let Ok(x) = i.cast::<IShellItem2>() else { continue };
                let word = |k| x.GetString(k).map(take).unwrap_or_default();
                let path = i.GetDisplayName(SIGDN_FILESYSPATH).map(take).unwrap_or_default();
                let mut name = word(&PKEY_ItemNameDisplay);
                // What the shell shows may lack the end the user has hidden everywhere.
                let ext = files::ext(files::name(&path));
                if !folder && !ext.is_empty() && !files::ext(&name).eq_ignore_ascii_case(ext) {
                    name = format!("{name}.{ext}");
                }
                let entry = Entry { name, folder, size: x.GetUInt64(&PKEY_Size).unwrap_or(0), modified: x.GetFileTime(&recycle(3)).map_or(0, seconds), ..Default::default() };
                out.push(Thrown { entry, from: word(&recycle(2)), path, id });
            }
            Ok(out)
        }
    };
    read().unwrap_or_default()
}
/// Everything in it goes for good. The question has to be asked before.
pub fn empty_bin(owner: isize) -> bool {
    unsafe { SHEmptyRecycleBinW(Some(hwnd(owner)), None, SHERB_NOCONFIRMATION | SHERB_NOPROGRESSUI) }.is_ok()
}

// Work on files.

#[derive(Clone, Debug, PartialEq)]
pub enum Job {
    Copy {
        files: Vec<String>,
        to: String,
    },
    Move {
        files: Vec<String>,
        to: String,
    },
    /// Shortcuts to files.
    Link {
        files: Vec<String>,
        to: String,
    },
    Rename {
        file: String,
        name: String,
    },
    /// Into the recycle bin, or for good.
    Delete {
        files: Vec<String>,
        forever: bool,
    },
    /// Things from the recycle bin, for good.
    Burn(Vec<Id>),
    NewFolder {
        dir: String,
        name: String,
    },
    NewFile {
        dir: String,
        name: String,
    },
    /// Every file to a place and a name of its own.
    Put(Vec<(String, String)>),
    /// From the recycle bin to where it was.
    Restore(Vec<(Id, String)>),
}
/// What has become of a job.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Report {
    /// Everything that has a new place or a new name.
    pub made: Vec<String>,
    /// What would undo it.
    pub back: Option<Job>,
    pub stopped: bool,
    /// Windows shows most errors itself; this is for the rest.
    pub error: Option<String>,
}

/// Jobs and windows of other programs that still need this process.
static BUSY: AtomicUsize = AtomicUsize::new(0);
pub fn busy() -> bool {
    BUSY.load(Relaxed) > 0
}
/// A thread for the parts of the shell that want one with windows. It goes on until nothing that was started
/// there needs it any more, such as a window with the properties of a file.
pub(crate) fn apartment(name: &str, f: impl FnOnce() + Send + 'static) {
    BUSY.fetch_add(1, Relaxed);
    let run = move || unsafe {
        let ole = OleInitialize(None);
        // Lives as long as the thread, wherever the shell keeps it.
        let users = Box::into_raw(Box::new(0i32));
        let mut me: Option<IUnknown> = None;
        if SHCreateThreadRef(users, &mut me).is_ok() {
            let _ = SHSetThreadRef(me.as_ref());
        }
        f();
        drop(me);
        let mut m = MSG::default();
        while users.read_volatile() > 0 && GetMessageW(&mut m, None, 0, 0).0 > 0 {
            let _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
        let _ = SHSetThreadRef(None);
        drop(Box::from_raw(users));
        if ole.is_ok() {
            OleUninitialize();
        }
        BUSY.fetch_sub(1, Relaxed);
    };
    if std::thread::Builder::new().name(name.into()).spawn(run).is_err() {
        BUSY.fetch_sub(1, Relaxed);
    }
}

#[derive(Default)]
struct Notes {
    /// Where something was, and where it is now.
    moved: Vec<(String, String)>,
    thrown: Vec<(Id, String)>,
}
#[implement(IFileOperationProgressSink)]
struct Sink {
    notes: Rc<RefCell<Notes>>,
    stop: Arc<AtomicBool>,
    step: Box<dyn Fn(f32)>,
}
unsafe fn path(i: &Ref<IShellItem>) -> Option<String> {
    unsafe { i.as_ref()?.GetDisplayName(SIGDN_FILESYSPATH).ok().map(take) }
}
impl Sink_Impl {
    fn going(&self) -> Result<()> {
        if self.stop.load(Relaxed) {
            // What the shell itself says when somebody presses "Cancel".
            Err(HRESULT(0x80270000u32 as i32).into())
        } else {
            Ok(())
        }
    }
    fn moved(&self, from: &Ref<IShellItem>, hr: HRESULT, to: &Ref<IShellItem>) {
        if let (true, Some(from), Some(to)) = (hr.is_ok(), unsafe { path(from) }, unsafe { path(to) }) {
            self.notes.borrow_mut().moved.push((from, to));
        }
    }
}
impl IFileOperationProgressSink_Impl for Sink_Impl {
    fn StartOperations(&self) -> Result<()> {
        Ok(())
    }
    fn FinishOperations(&self, _: HRESULT) -> Result<()> {
        Ok(())
    }
    fn PreRenameItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> Result<()> {
        self.going()
    }
    fn PostRenameItem(&self, _: u32, i: Ref<IShellItem>, _: &PCWSTR, hr: HRESULT, new: Ref<IShellItem>) -> Result<()> {
        self.moved(&i, hr, &new);
        Ok(())
    }
    fn PreMoveItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR) -> Result<()> {
        self.going()
    }
    fn PostMoveItem(&self, _: u32, i: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR, hr: HRESULT, new: Ref<IShellItem>) -> Result<()> {
        self.moved(&i, hr, &new);
        Ok(())
    }
    fn PreCopyItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR) -> Result<()> {
        self.going()
    }
    fn PostCopyItem(&self, _: u32, i: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR, hr: HRESULT, new: Ref<IShellItem>) -> Result<()> {
        self.moved(&i, hr, &new);
        Ok(())
    }
    fn PreDeleteItem(&self, _: u32, _: Ref<IShellItem>) -> Result<()> {
        self.going()
    }
    fn PostDeleteItem(&self, _: u32, i: Ref<IShellItem>, hr: HRESULT, new: Ref<IShellItem>) -> Result<()> {
        // Nothing new: it is gone for good.
        if let (true, Some(from), Some(id)) = (hr.is_ok(), unsafe { path(&i) }, new.as_ref().and_then(|n| unsafe { Id::of(n) })) {
            self.notes.borrow_mut().thrown.push((id, from));
        }
        Ok(())
    }
    fn PreNewItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> Result<()> {
        self.going()
    }
    fn PostNewItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR, _: &PCWSTR, _: u32, hr: HRESULT, new: Ref<IShellItem>) -> Result<()> {
        if let (true, Some(to)) = (hr.is_ok(), unsafe { path(&new) }) {
            self.notes.borrow_mut().moved.push((String::new(), to));
        }
        Ok(())
    }
    fn UpdateProgress(&self, total: u32, done: u32) -> Result<()> {
        (self.step)(if total == 0 { 0.0 } else { (done as f32 / total as f32).clamp(0.0, 1.0) });
        self.going()
    }
    fn ResetTimer(&self) -> Result<()> {
        Ok(())
    }
    fn PauseTimer(&self) -> Result<()> {
        Ok(())
    }
    fn ResumeTimer(&self) -> Result<()> {
        Ok(())
    }
}

fn item(p: &str) -> Result<IShellItem> {
    unsafe { SHCreateItemFromParsingName(&HSTRING::from(p), None) }
}

/// How much Windows may ask and say.
#[derive(Clone, Copy, PartialEq)]
pub enum Manner {
    /// Questions about files that are there already, about rights and about mistakes, on top of this window.
    Asking(isize),
    /// For tests.
    Mute,
}

/// Do something to files. `step` hears how far it is, 0–1. The thread must be one with windows.
fn work(job: &Job, how: Manner, stop: &Arc<AtomicBool>, step: Box<dyn Fn(f32)>) -> Report {
    if let Job::Link { files, to } = job {
        return link(files, to);
    }
    let notes = Rc::new(RefCell::new(Notes::default()));
    let run = || -> Result<bool> {
        unsafe {
            let op: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
            let mut flags = FOF_ALLOWUNDO | FOFX_ADDUNDORECORD | FOF_NOCONFIRMMKDIR | FOF_SILENT | FOFX_SHOWELEVATIONPROMPT;
            match how {
                Manner::Asking(owner) => op.SetOwnerWindow(hwnd(owner))?,
                Manner::Mute => flags = FOF_ALLOWUNDO | FOF_NO_UI,
            }
            let none = PCWSTR::null();
            let mut any = false;
            let mut add = |r: Result<()>| {
                any |= r.is_ok();
                r
            };
            // One that has gone in the meantime does not hold up the others.
            let mut first = Ok(());
            let mut keep = |r: Result<()>| {
                if first.is_ok() {
                    first = r;
                }
            };
            match job {
                Job::Copy { files, to } => {
                    let dest = item(to)?;
                    if files.iter().all(|f| files::parent(f).is_some_and(|p| files::same(&p, to))) {
                        // Next to the original, under another name.
                        flags |= FOF_RENAMEONCOLLISION | FOFX_PRESERVEFILEEXTENSIONS;
                    }
                    files.iter().for_each(|f| keep(add(item(f).and_then(|i| op.CopyItem(&i, &dest, none, None)))));
                }
                Job::Move { files, to } => {
                    let dest = item(to)?;
                    files.iter().for_each(|f| keep(add(item(f).and_then(|i| op.MoveItem(&i, &dest, none, None)))));
                }
                Job::Rename { file, name } => keep(add(item(file).and_then(|i| op.RenameItem(&i, &HSTRING::from(name), None)))),
                Job::Delete { files, forever } => {
                    if *forever {
                        flags = (flags & !FOF_ALLOWUNDO & !FOFX_ADDUNDORECORD) | FOF_NOCONFIRMATION;
                    } else {
                        flags |= FOFX_RECYCLEONDELETE | FOF_WANTNUKEWARNING;
                    }
                    files.iter().for_each(|f| keep(add(item(f).and_then(|i| op.DeleteItem(&i, None)))));
                }
                Job::Burn(ids) => {
                    flags = (flags & !FOF_ALLOWUNDO & !FOFX_ADDUNDORECORD) | FOF_NOCONFIRMATION;
                    ids.iter().for_each(|i| keep(add(i.item().and_then(|i| op.DeleteItem(&i, None)))));
                }
                Job::NewFolder { dir, name } => keep(add(op.NewItem(&item(dir)?, FILE_ATTRIBUTE_DIRECTORY.0, &HSTRING::from(name), none, None))),
                Job::NewFile { dir, name } => keep(add(op.NewItem(&item(dir)?, FILE_ATTRIBUTE_NORMAL.0, &HSTRING::from(name), none, None))),
                Job::Put(v) => {
                    for (from, to) in v {
                        let dest = files::parent(to).unwrap_or_default();
                        keep(add(item(from).and_then(|i| op.MoveItem(&i, &item(&dest)?, &HSTRING::from(files::name(to)), None))));
                    }
                }
                Job::Restore(v) => {
                    for (id, to) in v {
                        let dest = files::parent(to).unwrap_or_default();
                        let _ = std::fs::create_dir_all(&dest);
                        keep(add(id.item().and_then(|i| op.MoveItem(&i, &item(&dest)?, &HSTRING::from(files::name(to)), None))));
                    }
                }
                Job::Link { .. } => {}
            }
            if !any {
                return first.map(|_| false);
            }
            op.SetOperationFlags(flags)?;
            let sink: IFileOperationProgressSink = Sink { notes: notes.clone(), stop: stop.clone(), step }.into();
            let cookie = op.Advise(&sink)?;
            let r = op.PerformOperations();
            let _ = op.Unadvise(cookie);
            let stopped = op.GetAnyOperationsAborted().is_ok_and(|a| a.as_bool());
            if stopped {
                return Ok(true);
            }
            r.map(|_| false)
        }
    };
    let r = run();
    let n = notes.take();
    // Copying a folder also tells of everything in it.
    let top = |v: Vec<(String, String)>, to: &str| v.into_iter().filter(|m| files::parent(&m.1).is_some_and(|p| files::same(&p, to))).collect::<Vec<_>>();
    let new = |v: &[(String, String)]| v.iter().map(|m| m.1.clone()).collect::<Vec<_>>();
    let undo = |v: Vec<(String, String)>| Job::Put(v.into_iter().map(|(a, b)| (b, a)).collect());
    let (made, back) = match job {
        Job::Copy { to, .. } => {
            let v = new(&top(n.moved, to));
            (v.clone(), Job::Delete { files: v, forever: false })
        }
        Job::NewFolder { .. } | Job::NewFile { .. } => {
            let v = new(&n.moved);
            (v.clone(), Job::Delete { files: v, forever: false })
        }
        Job::Move { to, .. } => {
            let v = top(n.moved, to);
            (new(&v), undo(v))
        }
        Job::Rename { .. } | Job::Put(_) => (new(&n.moved), undo(n.moved)),
        Job::Restore(v) => {
            let v: Vec<String> = v.iter().map(|x| x.1.clone()).filter(|p| exists(p)).collect();
            (v.clone(), Job::Delete { files: v, forever: false })
        }
        Job::Delete { .. } | Job::Burn(_) | Job::Link { .. } => (vec![], Job::Restore(n.thrown)),
    };
    let nothing = match &back {
        Job::Delete { files, .. } => files.is_empty(),
        Job::Put(v) => v.is_empty(),
        Job::Restore(v) => v.is_empty(),
        _ => true,
    };
    // Somebody pressing "Cancel" is no mistake.
    let quiet = |e: &Error| matches!(e.code().0 as u32, 0x80270000 | 0x80004004 | 0x800704C7);
    Report {
        made,
        back: (!nothing).then_some(back),
        stopped: *r.as_ref().unwrap_or(&false) || r.as_ref().is_err_and(quiet),
        error: r.err().filter(|e| !quiet(e)).map(|e| e.message().trim().to_string()),
    }
}
fn link(from: &[String], to: &str) -> Report {
    let mut out = Report::default();
    for f in from {
        let name = files::free(&format!("{} - {}.lnk", files::name(f).trim_end_matches(':'), tr("shortcut")), |n| exists(&files::join(to, n)));
        let at = files::join(to, &name);
        match crate::apps::write_link(std::path::Path::new(&at), f, "", "") {
            Ok(()) => out.made.push(at),
            Err(e) => out.error = Some(e.message()),
        }
    }
    out.back = (!out.made.is_empty()).then(|| Job::Delete { files: out.made.clone(), forever: false });
    out
}
/// Do something to files, on a thread of its own.
pub fn start(job: Job, how: Manner, stop: Arc<AtomicBool>, step: impl Fn(f32) + 'static + Send, done: impl FnOnce(Report) + 'static + Send) {
    apartment("files", move || done(work(&job, how, &stop, Box::new(step))));
}

// Other windows.

/// Open a file with its program, or have Windows ask for one.
pub fn open(owner: isize, path: &str, verb: Option<&'static str>) {
    let path = path.to_string();
    apartment("open", move || unsafe {
        let (file, dir) = (HSTRING::from(&path), HSTRING::from(files::parent(&path).unwrap_or_default()));
        let verb = verb.map(HSTRING::from);
        let mut i = SHELLEXECUTEINFOW {
            cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_NOASYNC,
            hwnd: hwnd(owner),
            lpVerb: verb.as_ref().map_or(PCWSTR::null(), |v| PCWSTR(v.as_ptr())),
            lpFile: PCWSTR(file.as_ptr()),
            lpDirectory: PCWSTR(dir.as_ptr()),
            nShow: SW_SHOWNORMAL.0,
            ..Default::default()
        };
        let _ = ShellExecuteExW(&mut i);
    });
}
pub fn open_with(owner: isize, path: &str) {
    let path = path.to_string();
    apartment("open with", move || unsafe {
        let file = HSTRING::from(&path);
        let i = OPENASINFO { pcszFile: PCWSTR(file.as_ptr()), pcszClass: PCWSTR::null(), oaifInFlags: OAIF_ALLOW_REGISTRATION | OAIF_EXEC };
        let _ = SHOpenWithDialog(Some(hwnd(owner)), &i);
    });
}
/// A command line in a folder.
pub fn terminal(dir: &str) -> bool {
    let quoted = dir.trim_end_matches('\\');
    // A disk needs its backslash, but one before the quotation mark would count as part of the text.
    let at = if quoted.len() == 2 { format!("{quoted}\\\\") } else { quoted.to_string() };
    crate::util::run("wt.exe", &format!("-d \"{at}\""), false) || crate::util::run("powershell.exe", &format!("-NoExit -Command Set-Location -LiteralPath '{}'", dir.replace('\'', "''")), false)
}

/// Id lists that are given back with this.
struct Ids(Vec<*const ITEMIDLIST>);
impl Ids {
    fn new(v: &[String]) -> Ids {
        Ids(v.iter().map(|p| unsafe { ILCreateFromPathW(&HSTRING::from(p)) } as *const ITEMIDLIST).filter(|p| !p.is_null()).collect())
    }
    fn array(&self) -> Result<IShellItemArray> {
        if self.0.is_empty() {
            return Err(E_INVALIDARG.into());
        }
        unsafe { SHCreateShellItemArrayFromIDLists(&self.0) }
    }
}
impl Drop for Ids {
    fn drop(&mut self) {
        self.0.iter().for_each(|p| unsafe { ILFree(Some(*p)) });
    }
}
/// The object Explorer would hand over for these files, so that every program knows what to do with it.
pub fn data(v: &[String]) -> Result<IDataObject> {
    unsafe { Ids::new(v).array()?.BindToHandler(None, &BHID_DataObject) }
}
/// The window with the properties of files.
pub fn properties(owner: isize, v: Vec<String>) {
    apartment("properties", move || unsafe {
        if let [one] = &v[..] {
            let _ = SHObjectProperties(Some(hwnd(owner)), SHOP_FILEPATH, &HSTRING::from(one), None);
        } else if let Ok(d) = data(&v) {
            let _ = SHMultiFileProperties(&d, 0);
        }
    });
}

thread_local! {
    /// The menu that is open on this thread, for the parts of it that draw themselves.
    static OPEN: RefCell<Option<IContextMenu2>> = const { RefCell::new(None) };
}
unsafe extern "system" fn menu_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        if matches!(m, WM_INITMENUPOPUP | WM_DRAWITEM | WM_MEASUREITEM | WM_MENUCHAR) {
            if let Some(c) = OPEN.with_borrow(|o| o.clone()) {
                let mut r = LRESULT(0);
                let done = match c.cast::<IContextMenu3>() {
                    Ok(c) => c.HandleMenuMsg2(m, w, l, Some(&mut r)),
                    Err(_) => c.HandleMenuMsg(m, w, l),
                };
                if done.is_ok() {
                    return if m == WM_MENUCHAR { r } else { LRESULT((m == WM_DRAWITEM || m == WM_MEASUREITEM) as isize) };
                }
            }
        }
        DefWindowProcW(h, m, w, l)
    }
}
/// What was chosen in that menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Chosen {
    Nothing,
    /// That is done where the name is.
    Rename,
    Something,
}
/// The menu that Windows and other programs have for files, or for a folder if there are none. It runs on a thread
/// of its own: an extension that is slow holds up nobody else.
pub fn menu(owner: isize, dir: String, v: Vec<String>, at: (i32, i32), more: bool, done: impl FnOnce(Chosen) + Send + 'static) {
    apartment("menu", move || {
        let r = unsafe { show_menu(owner, &dir, &v, at, more) };
        OPEN.take();
        done(r.unwrap_or(Chosen::Nothing));
    });
}
/// What can be done with files, or in a folder if there are none.
unsafe fn commands(owner: isize, dir: &str, v: &[String]) -> Result<IContextMenu> {
    unsafe {
        if v.is_empty() {
            item(dir)?.BindToHandler::<_, IShellFolder>(None, &BHID_SFObject)?.CreateViewObject(hwnd(owner))
        } else {
            Ids::new(v).array()?.BindToHandler(None, &BHID_SFUIObject)
        }
    }
}
/// Put into a folder what is in the clipboard, whatever that is: the shell knows how to make files of attachments and
/// of things from another computer.
pub fn paste(owner: isize, dir: &str) {
    let dir = dir.to_string();
    apartment("paste", move || unsafe {
        let Ok(c) = commands(owner, &dir, &[]) else { return };
        let Ok(m) = CreatePopupMenu() else { return };
        // It only knows its own words once it has been asked for all of them.
        if c.QueryContextMenu(m, 0, 1, 0x7fff, CMF_NORMAL).is_ok() {
            let i = CMINVOKECOMMANDINFO { cbSize: size_of::<CMINVOKECOMMANDINFO>() as u32, hwnd: hwnd(owner), lpVerb: s!("paste"), nShow: SW_SHOWNORMAL.0, ..Default::default() };
            let _ = c.InvokeCommand(&i);
        }
        let _ = DestroyMenu(m);
    });
}
/// What takes things that are dropped on a folder, whatever they are.
pub fn target(owner: isize, dir: &str) -> Result<IDropTarget> {
    unsafe { item(dir)?.BindToHandler::<_, IShellFolder>(None, &BHID_SFObject)?.CreateViewObject(hwnd(owner)) }
}
unsafe fn show_menu(owner: isize, dir: &str, v: &[String], at: (i32, i32), more: bool) -> Result<Chosen> {
    unsafe {
        let class = WNDCLASSW { lpfnWndProc: Some(menu_proc), lpszClassName: w!("FilesMenu"), ..Default::default() };
        RegisterClassW(&class);
        let h = CreateWindowExW(WS_EX_TOOLWINDOW, w!("FilesMenu"), None, WS_POPUP, at.0, at.1, 0, 0, None, None, None, None)?;
        // Without the keyboard the menu would not go away when something else is clicked.
        let _ = SetForegroundWindow(h);
        let c = commands(owner, dir, v)?;
        OPEN.set(c.cast().ok());
        let m = CreatePopupMenu()?;
        let flags = CMF_NORMAL | CMF_EXPLORE | if v.is_empty() { 0 } else { CMF_CANRENAME | CMF_ITEMMENU } | if more { CMF_EXTENDEDVERBS } else { 0 };
        let r = c.QueryContextMenu(m, 0, 1, 0x7fff, flags);
        let mut out = Chosen::Nothing;
        if r.is_ok() {
            let n = TrackPopupMenuEx(m, (TPM_RETURNCMD | TPM_RIGHTBUTTON).0, at.0, at.1, h, None).0;
            if n > 0 {
                let n = n as usize - 1;
                let mut b = [0u16; 128];
                let verb = c.GetCommandString(n, GCS_VERBW, None, PSTR(b.as_mut_ptr() as _), b.len() as u32).map(|_| text(&b)).unwrap_or_default();
                out = if verb == "rename" { Chosen::Rename } else { Chosen::Something };
                if out == Chosen::Something {
                    let place = HSTRING::from(dir);
                    let i = CMINVOKECOMMANDINFOEX {
                        cbSize: size_of::<CMINVOKECOMMANDINFOEX>() as u32,
                        // The larger struct, with wide letters.
                        fMask: SEE_MASK_UNICODE | CMIC_MASK_PTINVOKE,
                        hwnd: hwnd(owner),
                        lpVerb: PCSTR(n as *const u8),
                        lpVerbW: PCWSTR(n as *const u16),
                        lpDirectoryW: PCWSTR(place.as_ptr()),
                        nShow: SW_SHOWNORMAL.0,
                        ptInvoke: POINT { x: at.0, y: at.1 },
                        ..Default::default()
                    };
                    let _ = c.InvokeCommand(&i as *const _ as *const CMINVOKECOMMANDINFO);
                }
            }
        }
        let _ = DestroyMenu(m);
        let _ = DestroyWindow(h);
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    /// A folder that goes away again.
    struct Temp(PathBuf);
    impl Temp {
        fn new(name: &str) -> Temp {
            let p = std::env::temp_dir().join(format!("folder-test-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&p);
            std::fs::create_dir_all(&p).unwrap();
            // Tests may run where the path has short names in it.
            Temp(std::fs::canonicalize(p).unwrap())
        }
        fn at(&self, p: &str) -> String {
            let s = self.0.join(p).to_string_lossy().trim_start_matches(r"\\?\").to_string();
            s.trim_end_matches('\\').to_string()
        }
        fn write(&self, p: &str, text: &str) -> String {
            std::fs::create_dir_all(self.0.join(p).parent().unwrap()).unwrap();
            std::fs::write(self.0.join(p), text).unwrap();
            self.at(p)
        }
    }
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    fn names(dir: &str) -> Vec<String> {
        let mut v = list(dir, false).unwrap();
        files::Settings::default().order(&files::Place::Home).sort(&mut v);
        v.into_iter().map(|e| e.name).collect()
    }
    fn go(j: Job) -> Report {
        let (tx, rx) = std::sync::mpsc::channel();
        start(j, Manner::Mute, Default::default(), |_| {}, move |r| tx.send(r).unwrap());
        rx.recv_timeout(Duration::from_secs(30)).unwrap()
    }

    #[test]
    fn lists_a_folder() {
        let t = Temp::new("list");
        t.write("ação 10.txt", "12345");
        t.write("ação 9.txt", "");
        t.write("sub/x", "");
        let v = list(&t.at(""), false).unwrap();
        assert_eq!(names(&t.at("")), ["sub", "ação 9.txt", "ação 10.txt"]);
        let e = v.iter().find(|e| e.name == "ação 10.txt").unwrap();
        assert!(e.size == 5 && !e.folder && (crate::util::now() - e.modified).abs() < 60);
        assert_eq!(list(&t.at("nowhere"), false), Err(Trouble::Gone));
        // Deeper than the old limit.
        let deep = format!("{}\\{}", t.at("sub"), ["d".repeat(60), "e".repeat(60), "f".repeat(60), "g".repeat(60)].join("\\"));
        std::fs::create_dir_all(format!(r"\\?\{deep}")).unwrap();
        std::fs::write(format!(r"\\?\{deep}\end"), "").unwrap();
        assert_eq!(names(&deep), ["end"]);
        let mut hits = vec![];
        seek(&t.at(""), &files::words("END"), false, &mut |v, _| {
            hits.extend(v);
            true
        });
        assert_eq!((hits.len(), hits[0].dir.as_deref()), (1, Some(deep.as_str())));
    }
    #[test]
    fn copies_moves_and_takes_it_back() {
        let t = Temp::new("work");
        let a = t.write("a.txt", "a");
        t.write("dir/inner/deep.txt", "d");
        t.write("to/x", "");
        let to = t.at("to");
        let r = go(Job::Copy { files: vec![a.clone(), t.at("dir")], to: to.clone() });
        assert_eq!((r.error.clone(), r.stopped), (None, false));
        let mut made = r.made.clone();
        made.sort();
        assert_eq!(made, [t.at(r"to\a.txt"), t.at(r"to\dir")]);
        assert_eq!(names(&t.at(r"to\dir\inner")), ["deep.txt"]);
        // Next to itself it gets another name.
        let r = go(Job::Copy { files: vec![a.clone()], to: t.at("") });
        assert!(r.made.len() == 1 && r.made[0] != a && r.made[0].ends_with(".txt") && exists(&a), "{r:?}");
        let r = go(Job::Move { files: vec![a.clone()], to: t.at("dir") });
        assert_eq!(r.made, [t.at(r"dir\a.txt")]);
        assert!(!exists(&a));
        let r = go(r.back.unwrap());
        assert!(exists(&a) && !exists(&t.at(r"dir\a.txt")), "{r:?}");
        let r = go(Job::Rename { file: a.clone(), name: "ç b.md".into() });
        assert_eq!(r.made, [t.at("ç b.md")]);
        go(r.back.unwrap());
        assert!(exists(&a));
        let r = go(Job::NewFolder { dir: t.at(""), name: "new".into() });
        assert!(is_dir(&t.at("new")) && r.made == [t.at("new")], "{r:?}");
        let r = go(Job::NewFile { dir: t.at("new"), name: "n.txt".into() });
        assert_eq!((r.made, std::fs::read(t.at(r"new\n.txt")).unwrap().len()), (vec![t.at(r"new\n.txt")], 0));
        let r = go(Job::Link { files: vec![a.clone()], to: t.at("new") });
        assert!(r.made.len() == 1 && r.made[0].ends_with(".lnk") && exists(&r.made[0]));
        go(Job::Delete { files: vec![t.at("new"), t.at("to")], forever: true });
        assert!(!exists(&t.at("new")) && !exists(&t.at("to")) && exists(&a));
        // What is not there is a mistake, not a crash.
        assert!(go(Job::Copy { files: vec![t.at("nothing")], to: t.at("dir") }).error.is_some());
        assert!(!busy() || BUSY.load(Relaxed) < 100);
    }
    #[test]
    fn addresses() {
        let t = Temp::new("address");
        t.write("Sub/file.txt", "");
        let here = t.at("");
        assert_eq!(resolve("sub", Some(&here)), Some(Address::Folder(t.at("Sub"))));
        assert_eq!(resolve("sub/../SUB/", Some(&here)), Some(Address::Folder(t.at("Sub"))));
        assert_eq!(resolve(&format!("\"{}\"", t.at(r"sub\FILE.txt")), None), Some(Address::File(t.at(r"Sub\file.txt"))));
        assert_eq!(resolve("%USERPROFILE%", None), resolve("~", None));
        assert!(matches!(resolve("c:", None), Some(Address::Folder(p)) if p == "C:\\"));
        assert_eq!((resolve("nowhere at all", Some(&here)), resolve(" ", None), resolve("x", None)), (None, None, None));
    }
    #[test]
    fn hears_of_changes() {
        let t = Temp::new("watch");
        let (tx, rx) = std::sync::mpsc::channel();
        let w = Watch::new(&t.at(""), false, move || {
            let _ = tx.send(());
        })
        .unwrap();
        assert!(rx.recv_timeout(Duration::from_millis(300)).is_err());
        t.write("new.txt", "1");
        assert!(rx.recv_timeout(Duration::from_secs(5)).is_ok());
        drop(w);
        // The thread goes, and its end of the channel with it.
        assert!(loop {
            match rx.recv_timeout(Duration::from_secs(5)) {
                Ok(()) => {}
                Err(e) => break e == std::sync::mpsc::RecvTimeoutError::Disconnected,
            }
        });
    }
    #[test]
    fn knows_this_computer() {
        assert!(disks().iter().any(|d| d.kind == DiskKind::Fixed && d.total > d.free && d.free > 0));
        assert!(known().iter().any(|k| k.spot == Spot::Desktop && !k.name.is_empty()));
        // Somebody may have taken all of them off.
        let mut v = pins();
        dress_pins(&mut v);
        assert!(v.iter().all(|p| !p.path.is_empty() && !p.name.is_empty()), "{v:?}");
        assert!(!kind("txt", false).is_empty() && !kind("", true).is_empty() && kind("txt", false) != kind("png", false));
    }
}
