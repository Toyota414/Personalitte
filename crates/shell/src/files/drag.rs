//! Files dragged into a window, and out of one.
use super::{frame, house, News};
use crate::jobs::{Link, Msg};
use smooth_core::files::Deed;
use smooth_platform::util::hwnd;
use smooth_platform::{clipboard, folder};
use std::cell::RefCell;
use std::rc::Rc;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Ole::*;
use windows::Win32::System::SystemServices::{MK_CONTROL, MK_SHIFT, MODIFIERKEYS_FLAGS};
use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Ctrl, Shift and Alt.
pub type Keys = (bool, bool, bool);

/// The shell's own way of taking something, for what is no file yet: a picture from a web page, an attachment.
struct Guest {
    data: IDataObject,
    /// The folder it is over, and what takes it there.
    at: Option<(String, IDropTarget)>,
}
#[implement(IDropTarget)]
struct Target {
    win: isize,
    files: RefCell<Rc<Vec<String>>>,
    guest: RefCell<Option<Guest>>,
    /// Draws the dragged picture under the pointer.
    helper: Option<IDropTargetHelper>,
}

fn files(d: &IDataObject) -> Vec<String> {
    unsafe {
        let f = FORMATETC { cfFormat: CF_HDROP.0, ptd: std::ptr::null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: TYMED_HGLOBAL.0 as u32 };
        let Ok(mut m) = d.GetData(&f) else { return vec![] };
        let v = if m.tymed == TYMED_HGLOBAL.0 as u32 { clipboard::paths(HDROP(m.u.hGlobal.0), u32::MAX) } else { vec![] };
        ReleaseStgMedium(&mut m);
        v
    }
}
fn held(k: MODIFIERKEYS_FLAGS) -> Keys {
    (k.contains(MK_CONTROL), k.contains(MK_SHIFT), unsafe { GetKeyState(VK_MENU.0 as i32) } < 0)
}

impl Target {
    fn at(&self, p: &POINTL) -> (i32, i32) {
        frame::in_window(self.win, p.x, p.y)
    }
    /// What would happen here. `may`: what whoever started this allows.
    fn deed(&self, keys: MODIFIERKEYS_FLAGS, p: &POINTL, may: DROPEFFECT) -> Option<Deed> {
        let f = self.files.borrow().clone();
        let d = house::held_over(self.win, Some(self.at(p)), &f, held(keys))?;
        let fits = |d| {
            may.contains(match d {
                Deed::Copy => DROPEFFECT_COPY,
                Deed::Move => DROPEFFECT_MOVE,
                Deed::Link => DROPEFFECT_LINK,
            })
        };
        [d, Deed::Copy].into_iter().find(|d| fits(*d))
    }
    /// Lets the shell have a look at something that is no file yet.
    fn guest(&self, keys: MODIFIERKEYS_FLAGS, p: &POINTL, may: DROPEFFECT) -> DROPEFFECT {
        let mut g = self.guest.borrow_mut();
        let Some(g) = &mut *g else { return DROPEFFECT_NONE };
        let to = house::folder_at(self.win, self.at(p));
        let mut e = may;
        unsafe {
            if g.at.as_ref().map(|a| &a.0) != to.as_ref() {
                if let Some((_, t)) = g.at.take() {
                    let _ = t.DragLeave();
                }
                g.at = to.and_then(|d| folder::target(self.win, &d).ok().map(|t| (d, t)));
                return match &g.at {
                    Some((_, t)) if t.DragEnter(&g.data, keys, *p, &mut e).is_ok() => e,
                    _ => DROPEFFECT_NONE,
                };
            }
            match &g.at {
                Some((_, t)) if t.DragOver(keys, *p, &mut e).is_ok() => e,
                _ => DROPEFFECT_NONE,
            }
        }
    }
    fn effect(&self, keys: MODIFIERKEYS_FLAGS, p: &POINTL, may: DROPEFFECT) -> DROPEFFECT {
        if self.guest.borrow().is_some() {
            return self.guest(keys, p, may);
        }
        match self.deed(keys, p, may) {
            Some(Deed::Copy) => DROPEFFECT_COPY,
            Some(Deed::Move) => DROPEFFECT_MOVE,
            Some(Deed::Link) => DROPEFFECT_LINK,
            None => DROPEFFECT_NONE,
        }
    }
    fn end(&self) {
        house::held_over(self.win, None, &[], Keys::default());
        self.files.take();
        self.guest.take();
    }
}
impl IDropTarget_Impl for Target_Impl {
    fn DragEnter(&self, d: Ref<IDataObject>, keys: MODIFIERKEYS_FLAGS, p: &POINTL, out: *mut DROPEFFECT) -> Result<()> {
        let Some(d) = d.as_ref() else { return Ok(()) };
        let f = files(d);
        self.guest.replace(f.is_empty().then(|| Guest { data: d.clone(), at: None }));
        self.files.replace(Rc::new(f));
        unsafe {
            *out = self.effect(keys, p, *out);
            if let Some(h) = &self.helper {
                let _ = h.DragEnter(hwnd(self.win), d, &POINT { x: p.x, y: p.y }, *out);
            }
        }
        Ok(())
    }
    fn DragOver(&self, keys: MODIFIERKEYS_FLAGS, p: &POINTL, out: *mut DROPEFFECT) -> Result<()> {
        unsafe {
            *out = self.effect(keys, p, *out);
            if let Some(h) = &self.helper {
                let _ = h.DragOver(&POINT { x: p.x, y: p.y }, *out);
            }
        }
        Ok(())
    }
    fn DragLeave(&self) -> Result<()> {
        unsafe {
            if let Some(h) = &self.helper {
                let _ = h.DragLeave();
            }
            if let Some((_, t)) = self.guest.borrow_mut().as_mut().and_then(|g| g.at.take()) {
                let _ = t.DragLeave();
            }
        }
        self.end();
        Ok(())
    }
    fn Drop(&self, d: Ref<IDataObject>, keys: MODIFIERKEYS_FLAGS, p: &POINTL, out: *mut DROPEFFECT) -> Result<()> {
        unsafe {
            let may = *out;
            let e = self.effect(keys, p, may);
            if let (Some(h), Some(d)) = (&self.helper, d.as_ref()) {
                let _ = h.Drop(d, &POINT { x: p.x, y: p.y }, e);
            }
            *out = e;
            let guest = self.guest.borrow_mut().take();
            if let Some(g) = guest {
                if let (Some((_, t)), true) = (g.at, e != DROPEFFECT_NONE) {
                    let _ = t.Drop(&g.data, keys, *p, out);
                }
            } else if let Some(d) = self.deed(keys, p, may) {
                let f = self.files.borrow().clone();
                let job = house::dropped(self.win, self.at(p), &f, d);
                if e == DROPEFFECT_MOVE {
                    // Nobody else has to remove them.
                    *out = DROPEFFECT_NONE;
                }
                self.end();
                // Archives put files into a folder for the moment and take them away as soon as this returns.
                let passing = std::env::temp_dir().to_string_lossy().trim_end_matches('\\').to_lowercase();
                if f.iter().any(|f| f.to_lowercase().starts_with(&passing)) {
                    wait(job);
                }
                return Ok(());
            }
            self.end();
        }
        Ok(())
    }
}
/// Go on as usual until a job is done.
fn wait(job: u64) {
    unsafe {
        let mut m = MSG::default();
        while house::working(job) && GetMessageW(&mut m, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&m);
            DispatchMessageW(&m);
            house::turn();
        }
    }
}

/// Let things be dropped on a window.
pub fn accept(win: isize) {
    unsafe {
        let helper = CoCreateInstance(&CLSID_DragDropHelper, None, CLSCTX_INPROC_SERVER).ok();
        let t: IDropTarget = Target { win, files: Default::default(), guest: RefCell::new(None), helper }.into();
        let _ = RegisterDragDrop(hwnd(win), &t);
    }
}
pub fn refuse(win: isize) {
    unsafe {
        let _ = RevokeDragDrop(hwnd(win));
    }
}

/// Drag files out of a window, while the button is down. Windows does this in a loop of its own, so it happens on
/// another thread and the windows here go on living. The answer is `News::Taken`.
pub fn start(link: &Link, win: isize, files: Vec<String>) -> bool {
    let link = link.clone();
    let ui = unsafe { GetCurrentThreadId() };
    let run = move || unsafe {
        let ole = OleInitialize(None);
        let me = GetCurrentThreadId();
        // The button went down in a window of the other thread. Sharing the state of the input lets this one have the mouse.
        let shared = AttachThreadInput(me, ui, true).as_bool();
        let button = if GetSystemMetrics(SM_SWAPBUTTON) != 0 { VK_RBUTTON } else { VK_LBUTTON };
        if GetAsyncKeyState(button.0 as i32) < 0 {
            if let Ok(d) = folder::data(&files) {
                // The shell brings what else is needed, such as the picture under the pointer.
                let _ = SHDoDragDrop(Some(hwnd(win)), &d, None, DROPEFFECT_COPY | DROPEFFECT_MOVE | DROPEFFECT_LINK);
            }
        }
        if shared {
            let _ = AttachThreadInput(me, ui, false);
        }
        link.send(Msg::News(News::Taken));
        if ole.is_ok() {
            OleUninitialize();
        }
    };
    std::thread::Builder::new().name("drag".into()).spawn(run).is_ok()
}
