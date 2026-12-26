//! The windows files are shown in, and their messages. As in the bar, a window procedure only writes down what
//! happened. But while a window is being moved or made larger Windows waits in a loop of its own, in which nothing
//! runs except these procedures: then they also have the program read its list.
use super::door::Visit;
use crate::win::{self, Button};
use smooth_core::Rect;
use smooth_platform::util::{hwnd, id};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Storage::EnhancedStorage::PKEY_AppUserModel_ID;
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Size {
    Normal,
    Full,
    /// Down in the bar.
    Small,
}

/// What happened, in that order. The first number is the window, points are its pixels.
#[derive(Clone, Debug, PartialEq)]
pub enum Ev {
    Move(isize, i32, i32),
    Leave(isize),
    /// The flag: the second click of a double one.
    Press(isize, Button, i32, i32, bool),
    Release(isize, Button, i32, i32),
    /// The mouse was taken away in the middle of something.
    Lost,
    /// Somebody took hold of the frame of a window.
    Held,
    Wheel(isize, i32, i32, i32),
    Key(isize, u16),
    Char(isize, char),
    /// The buttons at the side of the mouse: back or forth.
    Turn(isize, isize),
    Active(isize, bool),
    Size(isize, Size, i32, i32),
    /// It has been moved or made larger, and let go.
    Placed(isize),
    Scale(isize),
    Close(isize),
    Clipboard,
    /// Something changed in the settings of Windows.
    Look,
    /// Disks came or went.
    Devices,
    /// It was started once more, to show this.
    Visit(Visit),
    /// The program is to be exchanged or removed: every window closes.
    Dismissed,
    /// The session ends; keep what must be kept.
    Ending,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cursor {
    Arrow,
    Text,
    /// Something can be moved to the left and right.
    Sides,
}

/// What the frame of a window has to know about what is in it, in pixels.
#[derive(Clone, Debug, Default)]
pub struct Zones {
    /// Not for moving the window.
    pub keep: Vec<Rect>,
    /// The button that makes it fill the screen: resting on it brings up the ways to arrange windows.
    pub max: Rect,
    /// How wide the edge is that can be pulled.
    pub edge: f32,
    /// The window gets no smaller than this.
    pub least: (f32, f32),
}

thread_local! {
    static QUEUE: RefCell<VecDeque<Ev>> = const { RefCell::new(VecDeque::new()) };
    static ZONES: RefCell<HashMap<isize, Zones>> = RefCell::new(HashMap::new());
    /// The shadow of each window, and how far it reaches.
    static SHADES: RefCell<HashMap<isize, (isize, i32)>> = RefCell::new(HashMap::new());
    static CURSOR: Cell<Cursor> = const { Cell::new(Cursor::Arrow) };
    static HIGH: Cell<u16> = const { Cell::new(0) };
    /// The window the pointer is in, and whether that is its frame.
    static WATCHED: Cell<(isize, bool)> = const { Cell::new((0, false)) };
    /// Windows waits in a loop of its own.
    static AWAY: Cell<bool> = const { Cell::new(false) };
    static CALLED: Cell<bool> = const { Cell::new(false) };
}

const MAIN: PCWSTR = w!("IslandsFiles");
const POP: PCWSTR = w!("IslandsFilesMenu");
const SHADE: PCWSTR = w!("IslandsFilesShade");
const HOST: PCWSTR = w!("IslandsFilesHost");

pub fn push(e: Ev) {
    QUEUE.with_borrow_mut(|q| {
        // Only the last of several places and sizes matters.
        let old = match (&e, q.back()) {
            (Ev::Move(a, ..), Some(Ev::Move(b, ..))) => a == b,
            (Ev::Size(a, s, ..), Some(Ev::Size(b, t, ..))) => a == b && s == t,
            _ => false,
        };
        if old {
            q.pop_back();
        }
        q.push_back(e);
    });
    // As in the bar: messages that are sent do not make `GetMessageW` return, one that is posted does.
    if !CALLED.replace(true) {
        unsafe {
            let _ = PostThreadMessageW(GetCurrentThreadId(), WM_NULL, WPARAM(0), LPARAM(0));
        }
    }
}
pub fn next() -> Option<Ev> {
    let e = QUEUE.with_borrow_mut(|q| q.pop_front());
    if e.is_none() {
        CALLED.set(false);
    }
    e
}
fn pump() {
    if AWAY.get() {
        super::house::turn();
    }
}

fn point(l: LPARAM) -> (i32, i32) {
    ((l.0 & 0xffff) as i16 as i32, (l.0 >> 16 & 0xffff) as i16 as i32)
}
fn local(h: HWND, (x, y): (i32, i32)) -> (i32, i32) {
    let mut p = POINT { x, y };
    unsafe {
        let _ = ScreenToClient(h, &mut p);
    }
    (p.x, p.y)
}
fn watch(h: HWND, frame: bool) {
    if WATCHED.replace((id(h), frame)) != (id(h), frame) {
        let flags = if frame { TME_LEAVE | TME_NONCLIENT } else { TME_LEAVE };
        let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: flags, hwndTrack: h, dwHoverTime: 0 };
        unsafe {
            let _ = TrackMouseEvent(&mut t);
        }
    }
}
/// The arrow, or whatever fits what the pointer is over.
pub fn cursor(c: Cursor) {
    if CURSOR.replace(c) != c {
        show_cursor();
    }
}
fn show_cursor() {
    let name = match CURSOR.get() {
        Cursor::Arrow => IDC_ARROW,
        Cursor::Text => IDC_IBEAM,
        Cursor::Sides => IDC_SIZEWE,
    };
    unsafe {
        if let Ok(c) = LoadCursorW(None, name) {
            SetCursor(Some(c));
        }
    }
}

/// What the mouse and the keyboard do inside a window. `None`: something else.
fn input(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> Option<isize> {
    let me = id(h);
    let (x, y) = point(l);
    let press = |b, twice| push(Ev::Press(me, b, x, y, twice));
    let release = |b| push(Ev::Release(me, b, x, y));
    match m {
        WM_MOUSEMOVE => {
            watch(h, false);
            push(Ev::Move(me, x, y));
        }
        // WM_MOUSELEAVE and WM_NCMOUSELEAVE. One of them also comes when the pointer only changes over to the other part.
        0x02A3 | 0x02A2 => {
            if WATCHED.get() == (me, m == 0x02A2) {
                WATCHED.set((0, false));
                push(Ev::Leave(me));
            }
        }
        WM_LBUTTONDOWN => press(Button::Left, false),
        WM_LBUTTONDBLCLK => press(Button::Left, true),
        WM_RBUTTONDOWN | WM_RBUTTONDBLCLK => press(Button::Right, false),
        WM_MBUTTONDOWN | WM_MBUTTONDBLCLK => press(Button::Middle, false),
        WM_LBUTTONUP => release(Button::Left),
        WM_RBUTTONUP => release(Button::Right),
        WM_MBUTTONUP => release(Button::Middle),
        WM_XBUTTONDOWN | WM_XBUTTONDBLCLK => push(Ev::Turn(me, if w.0 >> 16 & 0xffff == 1 { -1 } else { 1 })),
        WM_XBUTTONUP => return Some(1),
        WM_CAPTURECHANGED => push(Ev::Lost),
        WM_MOUSEWHEEL => {
            let (x, y) = local(h, (x, y));
            push(Ev::Wheel(me, (w.0 >> 16) as i16 as i32, x, y));
        }
        WM_SETCURSOR if matches!(l.0 as u32 & 0xffff, HTCLIENT | HTCAPTION | HTMAXBUTTON) => {
            show_cursor();
            return Some(1);
        }
        WM_KEYDOWN => push(Ev::Key(me, w.0 as u16)),
        // Closing the window and its own menu stay as everywhere.
        WM_SYSKEYDOWN if !matches!(VIRTUAL_KEY(w.0 as u16), VK_F4 | VK_SPACE) => push(Ev::Key(me, w.0 as u16)),
        // Otherwise it would beep at every key together with Alt.
        WM_SYSCHAR if w.0 != 0x20 => {}
        WM_CHAR => {
            let u = w.0 as u16;
            if (0xD800..0xDC00).contains(&u) {
                HIGH.set(u);
            } else {
                let pair = [HIGH.take(), u];
                let s = if (0xDC00..0xE000).contains(&u) { &pair[..] } else { &pair[1..] };
                if let Some(Ok(c)) = char::decode_utf16(s.iter().copied()).next() {
                    push(Ev::Char(me, c));
                }
            }
        }
        _ => return None,
    }
    Some(0)
}

/// The part of the screen that windows may fill.
fn room(h: HWND) -> Option<RECT> {
    unsafe {
        let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut i).as_bool().then_some(i.rcWork)
    }
}
/// What a point on the screen is to Windows: an edge to pull, something to move the window by, or ours.
fn hit(h: HWND, at: (i32, i32)) -> u32 {
    let (x, y) = local(h, at);
    let mut c = RECT::default();
    unsafe {
        let _ = GetClientRect(h, &mut c);
    }
    ZONES.with_borrow(|z| {
        let Some(z) = z.get(&id(h)) else { return HTCLIENT };
        let (x, y, w, high) = (x as f32, y as f32, c.right as f32, c.bottom as f32);
        if !unsafe { IsZoomed(h) }.as_bool() {
            let (e, far) = (z.edge, z.edge * 2.6);
            // The corners are round, so what is seen of them is a little further in.
            let near = |reach: f32| (x < reach, y < reach, x >= w - reach, y >= high - reach);
            match near(far) {
                (true, true, ..) => return HTTOPLEFT,
                (_, true, true, _) => return HTTOPRIGHT,
                (true, _, _, true) => return HTBOTTOMLEFT,
                (_, _, true, true) => return HTBOTTOMRIGHT,
                _ => {}
            }
            match near(e) {
                (true, ..) => return HTLEFT,
                (_, true, ..) => return HTTOP,
                (_, _, true, _) => return HTRIGHT,
                (_, _, _, true) => return HTBOTTOM,
                _ => {}
            }
        }
        if z.max.contains(x, y) {
            HTMAXBUTTON
        } else if z.keep.iter().any(|r| r.contains(x, y)) {
            HTCLIENT
        } else {
            HTCAPTION
        }
    })
}

/// Keep the shadow right behind its window.
fn follow(h: HWND) {
    let Some((shade, reach)) = SHADES.with_borrow(|s| s.get(&id(h)).copied()) else { return };
    unsafe {
        let on = IsWindowVisible(h).as_bool() && !IsIconic(h).as_bool() && !IsZoomed(h).as_bool();
        let mut r = RECT::default();
        let _ = GetWindowRect(h, &mut r);
        let flags = SWP_NOACTIVATE | SWP_NOOWNERZORDER | if on { SWP_SHOWWINDOW } else { SWP_HIDEWINDOW };
        let _ = SetWindowPos(hwnd(shade), Some(h), r.left - reach, r.top - reach, r.right - r.left + 2 * reach, r.bottom - r.top + 2 * reach, flags);
    }
}

unsafe extern "system" fn main_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        let me = id(h);
        let over = w.0 as u32;
        let r = match m {
            // All of the window is ours. What fills the screen would otherwise hang over its edges. Whichever struct
            // it is, it begins with the place of the window.
            WM_NCCALCSIZE => {
                if IsZoomed(h).as_bool() {
                    if let Some(r) = room(h) {
                        *(l.0 as *mut RECT) = r;
                    }
                }
                Some(0)
            }
            WM_NCHITTEST => Some(hit(h, point(l)) as isize),
            // There is nothing for Windows to draw.
            WM_NCACTIVATE => return DefWindowProcW(h, m, w, LPARAM(-1)),
            WM_NCPAINT => Some(0),
            WM_ERASEBKGND => Some(1),
            WM_NCMOUSEMOVE => {
                if over == HTMAXBUTTON {
                    watch(h, true);
                    let (x, y) = local(h, point(l));
                    push(Ev::Move(me, x, y));
                } else if WATCHED.get().0 == me {
                    WATCHED.set((0, false));
                    push(Ev::Leave(me));
                }
                None
            }
            WM_NCLBUTTONDOWN | WM_NCLBUTTONDBLCLK if over == HTMAXBUTTON => {
                let (x, y) = local(h, point(l));
                push(Ev::Press(me, Button::Left, x, y, false));
                Some(0)
            }
            WM_NCLBUTTONUP if over == HTMAXBUTTON => {
                let (x, y) = local(h, point(l));
                push(Ev::Release(me, Button::Left, x, y));
                Some(0)
            }
            WM_NCLBUTTONDOWN | WM_NCRBUTTONDOWN => {
                push(Ev::Held);
                None
            }
            WM_GETMINMAXINFO => {
                if let Some(s) = ZONES.with_borrow(|z| z.get(&me).map(|z| z.least)) {
                    (*(l.0 as *mut MINMAXINFO)).ptMinTrackSize = POINT { x: s.0 as i32, y: s.1 as i32 };
                }
                Some(0)
            }
            WM_WINDOWPOSCHANGED => {
                follow(h);
                None
            }
            WM_SIZE => {
                let how = match over {
                    SIZE_MINIMIZED => Size::Small,
                    SIZE_MAXIMIZED => Size::Full,
                    _ => Size::Normal,
                };
                let (x, y) = point(l);
                push(Ev::Size(me, how, x, y));
                Some(0)
            }
            WM_ENTERSIZEMOVE | WM_ENTERMENULOOP => {
                AWAY.set(true);
                Some(0)
            }
            WM_EXITSIZEMOVE | WM_EXITMENULOOP => {
                AWAY.set(false);
                push(Ev::Placed(me));
                Some(0)
            }
            WM_DPICHANGED => {
                let r = &*(l.0 as *const RECT);
                let _ = SetWindowPos(h, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
                push(Ev::Scale(me));
                Some(0)
            }
            WM_ACTIVATE => {
                push(Ev::Active(me, w.0 & 0xffff != WA_INACTIVE as usize));
                None
            }
            // Alt by itself would put the keyboard into a menu that is not there.
            WM_SYSCOMMAND if w.0 as u32 & 0xfff0 == SC_KEYMENU && l.0 != 0x20 => Some(0),
            WM_CLOSE => {
                push(Ev::Close(me));
                Some(0)
            }
            _ => input(h, m, w, l),
        };
        pump();
        r.map_or_else(|| DefWindowProcW(h, m, w, l), LRESULT)
    }
}
unsafe extern "system" fn pop_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let r = match m {
        // The keyboard stays with the window the menu is for.
        WM_MOUSEACTIVATE => Some(MA_NOACTIVATE as isize),
        WM_ERASEBKGND => Some(1),
        _ => input(h, m, w, l),
    };
    r.map_or_else(|| unsafe { DefWindowProcW(h, m, w, l) }, LRESULT)
}
unsafe extern "system" fn shade_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(h, m, w, l) }
}
unsafe extern "system" fn host_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        let mut r = 0;
        match m {
            WM_TIMER | win::WAKE => {}
            WM_CLIPBOARDUPDATE => push(Ev::Clipboard),
            // Also WM_DWMCOLORIZATIONCOLORCHANGED.
            WM_SETTINGCHANGE | WM_DISPLAYCHANGE | 0x0320 => push(Ev::Look),
            WM_DEVICECHANGE => {
                push(Ev::Devices);
                r = 1;
            }
            WM_COPYDATA => {
                let d = &*(l.0 as *const COPYDATASTRUCT);
                if d.dwData == DISMISS {
                    push(Ev::Dismissed);
                    r = 1;
                }
                if matches!(d.dwData, SHOW | NEW) && d.cbData < 0x10_0000 {
                    let b = if d.cbData == 0 { &[] } else { std::slice::from_raw_parts(d.lpData as *const u8, d.cbData as usize) };
                    push(Ev::Visit(Visit::read(d.dwData == NEW, &String::from_utf8_lossy(b))));
                    r = 1;
                }
            }
            WM_QUERYENDSESSION => {
                push(Ev::Ending);
                r = 1;
            }
            _ => return DefWindowProcW(h, m, w, l),
        }
        pump();
        LRESULT(r)
    }
}

pub fn register() -> Result<()> {
    unsafe {
        let hi = GetModuleHandleW(None)?;
        let all: [(PCWSTR, WNDPROC); 4] = [(MAIN, Some(main_proc)), (POP, Some(pop_proc)), (SHADE, Some(shade_proc)), (HOST, Some(host_proc))];
        for (name, proc) in all {
            let wc = WNDCLASSW { style: CS_DBLCLKS, lpfnWndProc: proc, hInstance: hi.into(), lpszClassName: name, hCursor: LoadCursorW(None, IDC_ARROW)?, ..Default::default() };
            if RegisterClassW(&wc) == 0 {
                return Err(Error::from_thread());
            }
        }
        Ok(())
    }
}

/// Mark what somebody else wants to have shown: anywhere, or in a window of its own.
const SHOW: usize = 0x5046;
const NEW: usize = 0x5047;
const DISMISS: usize = 0x5048;

/// Copies with other data are other programs.
fn home() -> HSTRING {
    smooth_platform::util::data_dir().as_os_str().into()
}
/// The window that hears about the system. Never shown.
pub fn host() -> Result<isize> {
    unsafe {
        let hi = GetModuleHandleW(None)?;
        let h = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, HOST, &home(), WS_POPUP, 0, 0, 0, 0, None, None, Some(hi.into()), None)?;
        smooth_platform::clipboard::watch(id(h));
        Ok(id(h))
    }
}
/// Have the copy that is running show something. `false`: there is none.
pub fn hand_over(v: &Visit) -> bool {
    tell(if v.new { NEW } else { SHOW }, &v.text())
}
/// Have it close all its windows. What it is doing to files it still finishes.
pub fn dismiss() -> bool {
    tell(DISMISS, "")
}
fn tell(what: usize, text: &str) -> bool {
    unsafe {
        let Ok(h) = FindWindowW(HOST, &home()) else { return false };
        let mut pid = 0;
        GetWindowThreadProcessId(h, Some(&mut pid));
        let _ = AllowSetForegroundWindow(pid);
        let d = COPYDATASTRUCT { dwData: what, cbData: text.len() as u32, lpData: text.as_ptr() as _ };
        let mut r = 0;
        SendMessageTimeoutW(h, WM_COPYDATA, WPARAM(0), LPARAM(&d as *const _ as isize), SMTO_ABORTIFHUNG, 3000, Some(&mut r)).0 != 0 && r == 1
    }
}

/// The yellow folder everybody knows.
fn icon() -> [HICON; 2] {
    [SHGSI_LARGEICON, SHGSI_SMALLICON].map(|s| unsafe {
        let mut i = SHSTOCKICONINFO { cbSize: size_of::<SHSTOCKICONINFO>() as u32, ..Default::default() };
        let _ = SHGetStockIconInfo(SIID_FOLDER, SHGSI_ICON | s, &mut i);
        i.hIcon
    })
}
unsafe fn set<T>(h: HWND, what: DWMWINDOWATTRIBUTE, v: T) {
    unsafe {
        let _ = DwmSetWindowAttribute(h, what, &v as *const T as _, size_of::<T>() as u32);
    }
}
/// A window, not shown yet, and behind it one for its shadow that lets everything through.
pub fn open(x: i32, y: i32, w: i32, h: i32) -> Result<(isize, isize)> {
    unsafe {
        let hi = GetModuleHandleW(None)?;
        let under = WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_LAYERED;
        let shade = CreateWindowExW(under, SHADE, w!(""), WS_POPUP, x, y, w, h, None, None, Some(hi.into()), None)?;
        let _ = SetLayeredWindowAttributes(shade, COLORREF(0), 255, LWA_ALPHA);
        set(shade, DWMWA_EXCLUDED_FROM_PEEK, BOOL(1));
        let win = CreateWindowExW(WS_EX_NOREDIRECTIONBITMAP, MAIN, w!(""), WS_OVERLAPPEDWINDOW, x, y, w, h, None, None, Some(hi.into()), None).inspect_err(|_| win::destroy(id(shade)))?;
        set(win, DWMWA_USE_HOSTBACKDROPBRUSH, BOOL(1));
        set(win, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND);
        // DWMWA_COLOR_NONE
        set(win, DWMWA_BORDER_COLOR, 0xffff_fffeu32);
        for (n, i) in icon().into_iter().enumerate() {
            // ICON_BIG is 1, ICON_SMALL is 0.
            SendMessageW(win, WM_SETICON, Some(WPARAM(1 - n)), Some(LPARAM(i.0 as isize)));
        }
        belongs(win, true);
        Ok((id(win), id(shade)))
    }
}
/// From now on the shadow keeps to its window. `reach`: how far it is larger, in pixels.
pub fn attach(win: isize, shade: isize, reach: i32) {
    SHADES.with_borrow_mut(|s| s.insert(win, (shade, reach)));
    follow(hwnd(win));
}
pub fn reach(win: isize, reach: i32) {
    SHADES.with_borrow_mut(|s| {
        if let Some(s) = s.get_mut(&win) {
            s.1 = reach;
        }
    });
    follow(hwnd(win));
}
/// A window for a menu, on top of everything and never with the keyboard.
pub fn pop(x: i32, y: i32, w: i32, h: i32, through: bool) -> Result<isize> {
    unsafe {
        let hi = GetModuleHandleW(None)?;
        let ex = WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST | if through { WS_EX_TRANSPARENT | WS_EX_LAYERED } else { WINDOW_EX_STYLE(0) };
        let win = CreateWindowExW(ex, POP, w!(""), WS_POPUP, x, y, w, h, None, None, Some(hi.into()), None)?;
        if through {
            let _ = SetLayeredWindowAttributes(win, COLORREF(0), 255, LWA_ALPHA);
        }
        set(win, DWMWA_USE_HOSTBACKDROPBRUSH, BOOL(1));
        Ok(id(win))
    }
}
pub fn zones(win: isize, z: Zones) {
    ZONES.with_borrow_mut(|all| all.insert(win, z));
}
/// Says on the window whose it is, so that the bar puts it to the folder icon. It has to be taken off in the end.
unsafe fn belongs(h: HWND, on: bool) {
    unsafe {
        if let Ok(s) = SHGetPropertyStoreForWindow::<IPropertyStore>(h) {
            let v = if on { PROPVARIANT::from(smooth_core::FILES) } else { PROPVARIANT::default() };
            let _ = s.SetValue(&PKEY_AppUserModel_ID, &v);
        }
    }
}
pub fn close(win: isize) {
    unsafe { belongs(hwnd(win), false) };
    ZONES.with_borrow_mut(|z| z.remove(&win));
    if let Some((shade, _)) = SHADES.with_borrow_mut(|s| s.remove(&win)) {
        win::destroy(shade);
    }
    win::destroy(win);
}

pub fn title(win: isize, s: &str) {
    unsafe {
        let _ = SetWindowTextW(hwnd(win), &HSTRING::from(s));
    }
}
pub fn scale(win: isize) -> f32 {
    unsafe { GetDpiForWindow(hwnd(win)).max(96) as f32 / 96.0 }
}
/// A point of the window on the desktop.
pub fn on_desktop(win: isize, x: i32, y: i32) -> (i32, i32) {
    let mut p = POINT { x, y };
    unsafe {
        let _ = ClientToScreen(hwnd(win), &mut p);
    }
    (p.x, p.y)
}
/// A point of the desktop in the window.
pub fn in_window(win: isize, x: i32, y: i32) -> (i32, i32) {
    local(hwnd(win), (x, y))
}
/// Behind all others and without the keyboard, so that a test bothers nobody who works here.
pub fn show_behind(win: isize) {
    unsafe {
        let _ = SetWindowPos(hwnd(win), Some(HWND_BOTTOM), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
    }
}
/// In front, wherever it was.
pub fn raise(win: isize) {
    unsafe {
        if IsIconic(hwnd(win)).as_bool() {
            let _ = ShowWindow(hwnd(win), SW_RESTORE);
        }
    }
    win::focus(win);
}
pub fn show(win: isize, how: Size) {
    unsafe {
        let _ = ShowWindow(
            hwnd(win),
            match how {
                Size::Normal => SW_SHOWNORMAL,
                Size::Full => SW_SHOWMAXIMIZED,
                Size::Small => SW_MINIMIZE,
            },
        );
    }
}
/// The buttons on top; the way Windows does it, with its own movements.
pub fn command(win: isize, c: u32) {
    unsafe {
        let _ = PostMessageW(Some(hwnd(win)), WM_SYSCOMMAND, WPARAM(c as usize), LPARAM(0));
    }
}
pub fn full(win: isize) -> bool {
    unsafe { IsZoomed(hwnd(win)).as_bool() }
}
/// The window goes along with the pointer from here on, until the button is let go.
pub fn carry(win: isize) {
    unsafe {
        let _ = ReleaseCapture();
        let (x, y) = smooth_platform::util::cursor();
        let _ = PostMessageW(Some(hwnd(win)), WM_NCLBUTTONDOWN, WPARAM(HTCAPTION as usize), LPARAM((y as isize) << 16 | (x as isize & 0xffff)));
    }
}
/// Where a window is when it neither fills the screen nor is down in the bar.
pub fn place(win: isize) -> smooth_core::files::Frame {
    unsafe {
        let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
        let _ = GetWindowPlacement(hwnd(win), &mut p);
        let full = IsZoomed(hwnd(win)).as_bool() || IsIconic(hwnd(win)).as_bool() && p.flags.contains(WPF_RESTORETOMAXIMIZED);
        let mut r = p.rcNormalPosition;
        if !full && !IsIconic(hwnd(win)).as_bool() {
            // Leaned against an edge of the screen it is somewhere else than it would go back to.
            let _ = GetWindowRect(hwnd(win), &mut r);
        }
        smooth_core::files::Frame { x: r.left, y: r.top, w: r.right - r.left, h: r.bottom - r.top, full }
    }
}
/// The part of the screen at a point that windows may fill: `x, y, w, h`, and its scale.
pub fn screen(x: i32, y: i32) -> (Rect, f32) {
    unsafe {
        use windows::Win32::UI::HiDpi::*;
        let m = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
        let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(m, &mut i);
        let (mut dx, mut dy) = (96, 96);
        let _ = GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
        let r = i.rcWork;
        (smooth_core::rect(r.left as f32, r.top as f32, (r.right - r.left) as f32, (r.bottom - r.top) as f32), dx.max(96) as f32 / 96.0)
    }
}
