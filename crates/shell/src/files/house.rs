//! The file manager as a whole: its windows, what is read and watched for them, and the loop in which all of it
//! happens. What hands do is in `hands`, what is done to files in `deeds`.
use super::door::{Visit, TUNE};
use super::frame::{self, Ev, Size};
use super::hands::{Grab, Held, Over};
use super::pane::{Hall, Pane, Stage, Tab};
use super::pics::{Key, Pics};
use super::plan::LEAST;
use super::pop::{Bubble, Pop};
use super::sheet::Cx;
use super::skin::{reach, Part, Skin};
use super::view::PATIENCE;
use super::{drag, News};
use crate::jobs::{Link, Msg};
use crate::state::{Field, State};
use crate::{guard, win};
use smooth_compose::{Backdrop, Bitmap, Gfx};
use smooth_core::color::{Color, Palette};
use smooth_core::config::{Config, Glass, MotionSpeed, MotionStyle, Theme};
use smooth_core::edit::TextBox;
use smooth_core::files::{self, Deed, Entry, Ground, Marks, Order, Place, Settings, SortBy};
use smooth_motion::{Motion, Speed, Style};
use smooth_platform::folder::{self, Job, Thrown, Trouble, Watch};
use smooth_platform::image::Pixels;
use smooth_platform::util::{self, hwnd, thread};
use smooth_platform::{apps, clipboard, pack, wins};
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::Receiver;
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::System::Ole::OleInitialize;
use windows::Win32::System::WinRT::*;
use windows::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Things to do later. The number is that of a window or a tab.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tick {
    /// Pictures have arrived.
    Pics,
    /// Nothing more was typed into the search for a moment.
    Seek(isize),
    /// Something changed in the folder of a tab.
    Reload(u64),
    /// Reading a folder takes long, or something done to files does.
    Patience(isize),
    /// The settings of the bar or of Windows changed.
    Look,
    Disks,
    Save,
    /// What the island at the bottom said is old.
    Said(isize),
    /// The pointer has rested for a while.
    Tip,
    /// Files have been held over a folder for a while.
    Spring,
    /// Something is held near the end of a list.
    Roll,
    /// Nothing has happened for a while: give back what is only kept for speed.
    Trim,
    /// The last window is closed, and something that was started here is not finished.
    Leave,
}

/// One window.
pub struct Room {
    pub win: isize,
    pub skin: Skin,
    pub pane: Pane,
    /// Parts that have to be painted.
    pub dirty: u32,
    /// In the next painting pieces glide to their places.
    pub glide: bool,
    pub field: Option<Field>,
    pub drafts: BTreeMap<Field, TextBox>,
    pub title: String,
    pub small: bool,
    /// Something new, whose name is to be written as soon as it is there.
    pub christen: Option<String>,
    /// It has been closed, and only waits for something to be done.
    pub leaving: bool,
}

#[allow(clippy::large_enum_variant)]
enum Fading {
    Pop(Pop),
    Bubble(Bubble),
}

/// Enough to answer when Windows asks whether a program may change the computer; it takes the question back after two minutes.
const LEAVE: Duration = Duration::from_secs(180);

pub struct House {
    pub gfx: Rc<Gfx>,
    pub hall: Hall,
    pub rooms: Vec<Room>,
    pub link: Link,
    rx: Receiver<Msg>,
    pub host: isize,
    pub motion: Motion,
    timers: Vec<(Tick, Instant)>,
    pub pop: Option<Pop>,
    pub bubble: Option<Bubble>,
    fading: Vec<Fading>,
    pub grab: Grab,
    /// What is under the pointer, and where that is.
    pub over: Option<Over>,
    pub pointer: Option<(isize, f32, f32)>,
    /// Files that are being held over a window.
    pub held: Option<Held>,
    /// What would take back what was done, the last thing at the end; and what would do it again.
    pub undo: Vec<Job>,
    pub redo: Vec<Job>,
    ids: u64,
    /// The window whose texts are in the state at the moment.
    inside: isize,
    /// Those of the settings and of the pinned folders.
    _watches: [Option<Watch>; 2],
    /// Searches under way, by tab.
    seeking: HashMap<u64, Arc<AtomicBool>>,
    /// Letters typed to find a file, and when the last one was.
    pub typed: (String, Option<Instant>),
    pub turned: i32,
    /// This is only a test: keep out of the way.
    quiet: bool,
    pub jobs: HashMap<u64, super::deeds::Origin>,
    /// Since when there is no window.
    empty: Option<Instant>,
}

thread_local! {
    static HOUSE: RefCell<Option<House>> = const { RefCell::new(None) };
}
fn with<T>(f: impl FnOnce(&mut House) -> T) -> Option<T> {
    HOUSE.with(|h| h.try_borrow_mut().ok()?.as_mut().map(f))
}
/// Take care of everything that has happened. Called again from inside, it does nothing: the outer one goes on.
pub fn turn() {
    with(|h| h.turn());
}
/// What letting go of files here would do; `None` for the place when they have left.
pub fn held_over(win: isize, at: Option<(i32, i32)>, v: &[String], keys: drag::Keys) -> Option<Deed> {
    let r = with(|h| h.held_over(win, at, v, keys)).flatten();
    turn();
    r
}
/// The folder something would go into there.
pub fn folder_at(win: isize, at: (i32, i32)) -> Option<String> {
    with(|h| h.folder_at(win, at)).flatten()
}
/// Returns the number of the job.
pub fn dropped(win: isize, at: (i32, i32), v: &[String], d: Deed) -> u64 {
    let r = with(|h| h.dropped(win, at, v, d)).unwrap_or(0);
    turn();
    r
}
pub fn working(job: u64) -> bool {
    with(|h| h.jobs.contains_key(&job)).unwrap_or(false)
}

/// Show a folder, in the copy that is running or in this one. Returns when the last window is closed.
pub fn run(v: Visit) -> Result<()> {
    let since = Instant::now();
    while !guard::alone(guard::FILES) {
        // The other one may only just be starting, or about to end.
        if frame::hand_over(&v) || since.elapsed() > Duration::from_secs(6) {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    unsafe {
        let _ = SetCurrentProcessExplicitAppUserModelID(&HSTRING::from(smooth_core::FILES));
        RoInitialize(RO_INIT_SINGLETHREADED)?;
        // Animations need it for as long as the thread runs.
        let _queue = CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?;
        OleInitialize(None)?;
        let house = House::new()?;
        HOUSE.with(|h| *h.borrow_mut() = Some(house));
        frame::push(Ev::Visit(v));
        let mut m = MSG::default();
        loop {
            turn();
            if with(|h| h.done()).unwrap_or(false) {
                break;
            }
            // As in the bar: the compositor sends what was changed from inside this call.
            if !GetMessageW(&mut m, None, 0, 0).as_bool() {
                break;
            }
            let _ = TranslateMessage(&m);
            DispatchMessageW(&m);
            while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&m);
                DispatchMessageW(&m);
            }
        }
        // The windows go before the thread does, and first the one that others look for.
        let house = HOUSE.with(|h| h.borrow_mut().take());
        if let Some(h) = &house {
            win::destroy(h.host);
        }
        drop(house);
        Ok(())
    }
}

fn file(name: &str) -> std::path::PathBuf {
    util::data_dir().join(name)
}

impl House {
    fn new() -> Result<House> {
        let _ = std::fs::create_dir_all(util::data_dir());
        frame::register()?;
        let host = frame::host()?;
        let (link, rx) = Link::new(host);
        let gfx = Gfx::new()?;
        let st = State::new(Config::load(&file("config.toml")), util::system_look());
        let hall = Hall::new(st, Settings::load(&file("files.toml")), Pics::start(&link));
        let (post, pins) = (link.clone(), link.clone());
        let watches = [Watch::new(&util::data_dir().to_string_lossy(), false, move || post.send(Msg::News(News::Settings))), folder::watch_pins(move || pins.send(Msg::News(News::Pinned)))];
        let mut h = House {
            gfx,
            hall,
            rooms: vec![],
            link,
            rx,
            host,
            motion: Motion::default(),
            timers: vec![],
            pop: None,
            bubble: None,
            fading: vec![],
            grab: Grab::None,
            over: None,
            pointer: None,
            held: None,
            undo: vec![],
            redo: vec![],
            ids: 0,
            inside: 0,
            _watches: watches,
            seeking: HashMap::new(),
            typed: Default::default(),
            turned: 0,
            quiet: std::env::var_os("SMOOTH_TEST").is_some(),
            jobs: HashMap::new(),
            empty: None,
        };
        h.look();
        // The side is there from the first moment; the disks take a little longer.
        h.hall.known = folder::known();
        h.pinned();
        h.places();
        h.clipboard();
        Ok(h)
    }
    /// The last window is closed, and nothing that was started still needs us. Windows and the add-ons of other programs do not
    /// always say that they are finished. When nothing of theirs is on the screen, they get some time and no more.
    fn done(&self) -> bool {
        let quiet = self.rooms.is_empty() && self.fading.is_empty() && self.jobs.is_empty();
        quiet && (!folder::busy() || self.empty.is_some_and(|t| t.elapsed() > LEAVE) && !wins::shows())
    }
    pub fn id(&mut self) -> u64 {
        self.ids += 1;
        self.ids
    }
    /// The window that is being worked on.
    pub fn here(&self) -> Option<usize> {
        self.room(self.inside)
    }
    pub fn room(&self, win: isize) -> Option<usize> {
        self.rooms.iter().position(|r| r.win == win)
    }
    /// The window a tab is in, and its place there.
    pub fn tab(&self, id: u64) -> Option<(usize, usize)> {
        self.rooms.iter().enumerate().find_map(|(n, r)| Some((n, r.pane.tabs.iter().position(|t| t.id == id)?)))
    }
    /// A window, and what is needed to draw something in it.
    pub fn stage(&mut self, n: usize) -> (Cx<'_>, &mut Room) {
        let r = &mut self.rooms[n];
        (Cx { gfx: &self.gfx, hall: &self.hall, motion: self.motion, k: r.skin.k }, r)
    }
    pub fn dirty(&mut self, n: usize, parts: u32) {
        self.rooms[n].dirty |= parts;
    }
    pub fn dirty_all(&mut self, parts: u32) {
        self.rooms.iter_mut().for_each(|r| r.dirty |= parts);
    }

    // How it looks.

    /// The same language, colours and movements as the bar, and what the windows are made of.
    fn look(&mut self) {
        let (cfg, sys) = (&self.hall.st.cfg, self.hall.st.look);
        smooth_core::i18n::set_language(smooth_core::i18n::resolve(&cfg.general.language, sys.language));
        self.gfx.shared.set_family(&cfg.look.font);
        let dark = match cfg.look.theme {
            Theme::Black | Theme::Dark => true,
            Theme::Light => false,
            Theme::Auto => sys.dark,
        };
        let accent = match cfg.look.accent.as_str() {
            "windows" => sys.accent.map(|c| smooth_core::color::readable(smooth_core::color::rgb(c))),
            c => Color::parse(c),
        };
        if accent.is_none() && cfg.look.accent != "windows" {
            // It is that of the wallpaper.
            crate::jobs::wallpaper(&self.link, util::cursor(), vec![]);
        }
        let accent = accent.unwrap_or(self.hall.st.accent);
        self.motion = Motion {
            style: if cfg.look.style == MotionStyle::Calm { Style::Calm } else { Style::Springy },
            speed: match cfg.look.speed {
                MotionSpeed::Relaxed => Speed::Relaxed,
                MotionSpeed::Normal => Speed::Normal,
                MotionSpeed::Snappy => Speed::Snappy,
            },
            reduced: !sys.animations,
        };
        let tint = cfg.look.tint;
        let black = cfg.look.theme == Theme::Black;
        self.tint(dark, black, accent, tint);
    }
    fn tint(&mut self, dark: bool, black: bool, accent: Color, tint: f32) {
        let set = &self.hall.set;
        self.hall.st.pal = match set.ground {
            Ground::Bar if black => Palette::black(accent),
            Ground::Bar => Palette::new(dark, accent, tint),
            Ground::Black => Palette::black(accent),
            Ground::Glass => {
                let p = if black { Palette::black(accent) } else { Palette::new(dark, accent, tint) };
                let c = p.solid.alpha(1.0 - set.clear);
                Palette { tint: (c, c), ..p }
            }
        };
    }
    fn backdrop(&self) -> Backdrop {
        let st = &self.hall.st;
        let glass = match self.hall.set.ground {
            Ground::Bar => st.cfg.look.glass != Glass::Solid && st.cfg.look.theme != Theme::Black,
            Ground::Black => false,
            Ground::Glass => true,
        };
        if glass && st.look.transparency && util::win11() {
            Backdrop::Live
        } else {
            Backdrop::Solid
        }
    }
    /// Colours or the material are different: everything is made anew.
    pub fn restyle(&mut self) {
        self.look();
        self.hall.lines.take();
        self.close_pop();
        self.hush();
        for n in 0..self.rooms.len() {
            self.redo(n);
        }
    }
    fn redo(&mut self, n: usize) {
        let b = self.backdrop();
        let (cx, r) = self.stage(n);
        let _ = r.skin.redo(&cx, b);
        r.dirty = Part::ALL;
        self.over = None;
    }

    // Windows.

    fn first_place(&self, beside: Option<usize>) -> (i32, i32, i32, i32, bool) {
        let old = self.hall.set.window;
        let near = beside.map(|n| frame::place(self.rooms[n].win));
        let (cx, cy) = util::cursor();
        let fits = |f: &files::Frame| {
            let (room, _) = frame::screen(f.x + f.w / 2, f.y + 20);
            f.w > 0 && f.h > 0 && room.contains((f.x + f.w / 2) as f32, (f.y + 20) as f32)
        };
        if let Some(f) = near.filter(fits) {
            let step = 34;
            return (f.x + step, f.y + step, f.w, f.h, false);
        }
        if fits(&old) {
            return (old.x, old.y, old.w, old.h, old.full);
        }
        let (room, k) = frame::screen(cx, cy);
        let (w, h) = ((1080.0 * k).min(room.w * 0.86), (680.0 * k).min(room.h * 0.86));
        let r = room.center(w, h);
        (r.x as i32, r.y as i32, w as i32, h as i32, false)
    }
    /// Another window. `beside`: the one it was asked for from.
    pub fn open(&mut self, at: Place, beside: Option<usize>) -> Result<usize> {
        let (x, y, w, h, full) = self.first_place(beside);
        let (win, behind) = frame::open(x, y, w, h)?;
        let k = frame::scale(win);
        let least = ((LEAST.0 * k) as i32, (LEAST.1 * k) as i32);
        let size = (w.max(least.0), h.max(least.1));
        let made = {
            let cx = Cx { gfx: &self.gfx, hall: &self.hall, motion: self.motion, k };
            Skin::new(&cx, win, behind, size, self.backdrop())
        };
        let skin = made.inspect_err(|_| {
            win::destroy(win);
            win::destroy(behind);
        })?;
        let tab = Tab::new(self.id(), at);
        let mut pane = Pane::new(tab);
        pane.full = full;
        self.rooms.push(Room { win, skin, pane, dirty: Part::ALL, glide: false, field: None, drafts: BTreeMap::new(), title: String::new(), small: false, christen: None, leaving: false });
        let n = self.rooms.len() - 1;
        // Most folders are read faster than a window appears.
        self.arrive(n);
        self.settle();
        frame::attach(win, behind, reach(k));
        drag::accept(win);
        let _ = self.rooms[n].skin.dawn();
        if self.quiet {
            frame::show_behind(win);
        } else {
            frame::show(win, if full { Size::Full } else { Size::Normal });
            win::focus(win);
        }
        self.later(Tick::Trim, 20_000);
        Ok(n)
    }
    /// Take a window away. What it was told is kept.
    pub fn close(&mut self, n: usize) {
        self.keep_place(n);
        let r = &self.rooms[n];
        let (win, tabs) = (r.win, r.pane.tabs.iter().map(|t| t.id).collect::<Vec<_>>());
        tabs.iter().for_each(|t| self.stop_seeking(*t));
        if self.pop.as_ref().is_some_and(|p| p.owner == win) {
            self.close_pop();
        }
        self.hush();
        if self.inside == win {
            self.inside = 0;
            (self.hall.st.field, self.hall.st.drafts) = (None, BTreeMap::new());
        }
        self.over = self.over.take().filter(|o| o.win != win);
        self.pointer = self.pointer.filter(|p| p.0 != win);
        self.grab = Grab::None;
        drag::refuse(win);
        let r = self.rooms.remove(n);
        frame::close(win);
        drop(r);
        if self.rooms.is_empty() {
            self.save();
            self.cancel(Tick::Save);
            self.empty = Some(Instant::now());
            self.later(Tick::Leave, 2000);
        }
    }
    /// Remember where the window was, for the next one.
    pub fn keep_place(&mut self, n: usize) {
        let f = frame::place(self.rooms[n].win);
        if f.w > 0 && f != self.hall.set.window {
            self.hall.set.window = f;
            self.after(Tick::Save, 800);
        }
    }
    fn save(&self) {
        let _ = self.hall.set.save(&file("files.toml"));
    }

    // Folders.

    /// The folders pinned in Windows.
    fn pinned(&self) {
        let link = self.link.clone();
        thread("pins", move || {
            let mut v = folder::pins();
            link.send(Msg::News(News::Pins(v.clone())));
            folder::dress_pins(&mut v);
            link.send(Msg::News(News::Pins(v)));
        });
    }
    /// Folders with a name of their own, disks, archivers, and what was opened last.
    pub fn places(&mut self) {
        let link = self.link.clone();
        thread("places", move || {
            let say = |n| link.send(Msg::News(n));
            say(News::Known(folder::known()));
            say(News::Tools(pack::tools(32)));
            say(News::Disks(folder::disks()));
            let v = apps::recent(12).into_iter().filter_map(|(name, path)| {
                let m = std::fs::metadata(&path).ok()?;
                let time = |t: std::io::Result<std::time::SystemTime>| Some(t.ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs() as i64);
                Some(Entry { name, dir: files::parent(&path), size: m.len(), modified: time(m.modified()).unwrap_or(0), ..Default::default() })
            });
            say(News::Recent(v.collect()));
        });
    }
    /// The tab in front has gone to another place: read what is there.
    pub fn arrive(&mut self, n: usize) {
        self.enter(self.rooms[n].win);
        self.hall.st.drafts.remove(&Field::Find);
        self.drop_field();
        let r = &mut self.rooms[n];
        r.christen = None;
        let t = r.pane.tab;
        let tab = r.pane.now_mut();
        tab.stage = Stage::Reading(Instant::now());
        tab.all.clear();
        tab.thrown.clear();
        tab.hits = None;
        tab.query.clear();
        tab.seeking = false;
        tab.marks = Marks::default();
        tab.fresh = true;
        let id = tab.id;
        self.stop_seeking(id);
        let (cx, r) = self.stage(n);
        let _ = r.skin.turn(&cx);
        self.over = None;
        self.dirty(n, Part::ALL);
        self.watch(n, t);
        self.read(n, t);
    }
    fn watch(&mut self, n: usize, t: usize) {
        let link = self.link.clone();
        let tab = &mut self.rooms[n].pane.tabs[t];
        let id = tab.id;
        tab.watch = tab.dir().and_then(|d| Watch::new(d, false, move || link.send(Msg::News(News::Changed(id)))));
    }
    /// Read the folder of a tab, for the first time or once more.
    pub fn read(&mut self, n: usize, t: usize) {
        let asked = self.id();
        let win = self.rooms[n].win;
        let tab = &mut self.rooms[n].pane.tabs[t];
        tab.asked = asked;
        let (id, place, words) = (tab.id, tab.here().clone(), files::words(&tab.query));
        let (order, hidden) = (self.hall.set.order(&place), self.hall.set.hidden);
        if place == Place::Home {
            tab.stage = Stage::Ready;
            tab.fresh = false;
            self.places();
            return self.dirty(n, Part::Body.bit());
        }
        let link = self.link.clone();
        self.after(Tick::Patience(win), PATIENCE.as_millis() as u64 + 20);
        thread("folder", move || {
            let say = |r, t| link.send(Msg::News(News::List(id, asked, r, t)));
            match place {
                Place::Folder(d) => say(
                    folder::list(&d, hidden).map(|mut v| {
                        order.sort(&mut v);
                        v
                    }),
                    vec![],
                ),
                _ => {
                    let mut v = folder::thrown();
                    v.retain(|t| files::fits(&t.entry.name, &words));
                    sort_thrown(&mut v, order);
                    say(Ok(v.iter().map(|t| t.entry.clone()).collect()), v);
                }
            }
        });
    }
    fn listed(&mut self, id: u64, asked: u64, r: std::result::Result<Vec<Entry>, Trouble>, thrown: Vec<Thrown>) {
        let Some((n, t)) = self.tab(id).filter(|(n, t)| self.rooms[*n].pane.tabs[*t].asked == asked) else { return };
        let front = self.rooms[n].pane.tab == t;
        let tab = &mut self.rooms[n].pane.tabs[t];
        let fresh = std::mem::take(&mut tab.fresh);
        let (all, stage) = match r {
            Ok(v) => (v, Stage::Ready),
            Err(e) => (vec![], Stage::Failed(e)),
        };
        // The same files stay marked, wherever they are now.
        let bin = *tab.here() == Place::Bin;
        let key = |t: &Tab, i: usize| if bin { t.thrown.get(i).map(|x| x.path.clone()) } else { t.all.get(i).map(|e| e.name.clone()) };
        let old: Vec<Option<String>> = (0..if tab.hits.is_some() && !bin { 0 } else { tab.all.len() }).map(|i| key(tab, i)).collect();
        let same = !fresh && all == tab.all && thrown.len() == tab.thrown.len() && stage == tab.stage;
        tab.stage = stage;
        tab.all = all;
        tab.thrown = thrown;
        if bin && !tab.query.is_empty() {
            tab.hits = Some(tab.all.clone());
        }
        if tab.hits.is_none() || bin {
            let new: HashMap<String, usize> = (0..tab.all.len()).filter_map(|i| Some((key(tab, i)?, i))).collect();
            tab.marks = tab.marks.moved(tab.all.len(), |i| old.get(i)?.as_ref().and_then(|k| new.get(k)).copied());
        }
        let mut show = None;
        if fresh {
            // Back in a folder: where it was left.
            let (y, name) = tab.kept.get(&tab.here().key()).cloned().unwrap_or_default();
            tab.scroll = y;
            if let Some(i) = name.and_then(|x| tab.all.iter().position(|e| e.name == x)) {
                tab.marks.only(i);
            }
        }
        if !tab.choose.is_empty() && tab.hits.is_none() {
            let want: HashSet<String> = tab.choose.iter().map(|c| c.to_lowercase()).collect();
            let v: Vec<usize> = tab.all.iter().enumerate().filter(|(_, e)| want.contains(&e.name.to_lowercase())).map(|x| x.0).collect();
            if let Some(first) = v.first() {
                tab.marks.none();
                tab.marks.only(*first);
                v[1..].iter().for_each(|i| tab.marks.set(*i, true));
                show = Some(*first);
                tab.choose.clear();
            }
        }
        if !front {
            return;
        }
        let y = tab.scroll;
        let christen = self.rooms[n].christen.clone().and_then(|c| self.rooms[n].pane.now().all.iter().position(|e| e.name.eq_ignore_ascii_case(&c)));
        if same && show.is_none() && christen.is_none() {
            return;
        }
        if let Some(i) = self.rooms[n].pane.rename.filter(|_| christen.is_none()) {
            // The line whose name is being written may be another one now, or gone.
            let r = &mut self.rooms[n];
            r.pane.rename = old.get(i).cloned().flatten().and_then(|k| r.pane.now().all.iter().position(|e| e.name == k));
            if r.pane.rename.is_none() {
                self.enter(self.rooms[n].win);
                self.drop_field();
            }
        }
        self.dirty(n, Part::Body.bit() | Part::Head.bit() | Part::Isle.bit());
        if fresh {
            self.enter(self.rooms[n].win);
            let (cx, r) = self.stage(n);
            // Everything is there now, so it can be put where it was and come into sight.
            let _ = r.skin.paint(&cx, &r.pane, Part::Body.bit() | Part::Head.bit(), None);
            let _ = r.skin.scroll(&cx, &r.pane, Part::Body, y, None);
            let _ = r.skin.appear(&cx);
        }
        if let Some(i) = show {
            self.settle();
            self.reveal(n, i);
        }
        if let Some(i) = christen {
            self.rooms[n].christen = None;
            self.settle();
            self.rename(n, i);
        }
    }
    /// Put what is listed into another order.
    pub fn sort(&mut self, n: usize) {
        for t in &mut self.rooms[n].pane.tabs {
            let order = self.hall.set.order(t.here());
            let bin = *t.here() == Place::Bin;
            let ids = |t: &Tab| -> Vec<String> { (0..t.rows().len()).map(|i| t.real(i)).collect() };
            let old = ids(t);
            if bin {
                sort_thrown(&mut t.thrown, order);
                t.all = t.thrown.iter().map(|x| x.entry.clone()).collect();
                if t.hits.is_some() {
                    t.hits = Some(t.all.clone());
                }
            } else {
                order.sort(&mut t.all);
                if let Some(h) = &mut t.hits {
                    order.sort(h);
                }
            }
            let new: HashMap<String, usize> = ids(t).into_iter().enumerate().map(|(i, p)| (p, i)).collect();
            t.marks = t.marks.moved(old.len(), |i| new.get(old.get(i)?).copied());
        }
    }
    /// Read again every folder something was done in.
    pub fn touch(&mut self, dirs: &[String]) {
        let v: Vec<(usize, usize)> = self
            .rooms
            .iter()
            .enumerate()
            .flat_map(|(n, r)| r.pane.tabs.iter().enumerate().map(move |(t, tab)| (n, t, tab)))
            .filter(|(_, _, tab)| tab.dir().is_some_and(|d| dirs.iter().any(|x| files::same(x, d))) || *tab.here() == Place::Bin)
            .map(|(n, t, _)| (n, t))
            .collect();
        v.into_iter().for_each(|(n, t)| self.read(n, t));
    }

    // Searching.

    pub fn stop_seeking(&mut self, tab: u64) {
        if let Some(s) = self.seeking.remove(&tab) {
            s.store(true, Relaxed);
        }
    }
    /// Look for what is written in the field.
    pub fn seek(&mut self, win: isize) {
        let Some(n) = self.room(win) else { return };
        self.enter(win);
        let query = self.hall.st.draft(Field::Find).trim().to_string();
        let (t, id, asked) = (self.rooms[n].pane.tab, self.rooms[n].pane.now().id, self.id());
        self.stop_seeking(id);
        let tab = self.rooms[n].pane.now_mut();
        if tab.query == query {
            return;
        }
        tab.query = query.clone();
        tab.asked = asked;
        tab.scroll = 0.0;
        self.dirty(n, Part::ALL);
        let tab = self.rooms[n].pane.now_mut();
        if *tab.here() == Place::Bin {
            tab.hits = None;
            return self.read(n, t);
        }
        if query.is_empty() {
            (tab.hits, tab.seeking) = (None, false);
            tab.marks = Marks::new(tab.all.len());
            // It may have changed in the meantime.
            return self.read(n, t);
        }
        (tab.hits, tab.seeking) = (Some(vec![]), true);
        tab.marks = Marks::new(0);
        let dir = tab.dir().map_or_else(folder::profile, str::to_string);
        let stop = Arc::new(AtomicBool::new(false));
        self.seeking.insert(id, stop.clone());
        let (link, hidden, words) = (self.link.clone(), self.hall.set.hidden, files::words(&query));
        thread("search", move || {
            folder::seek(&dir, &words, hidden, &mut |v, all| {
                link.send(Msg::News(News::Found(id, asked, v, all)));
                !stop.load(Relaxed)
            });
        });
    }
    fn found(&mut self, id: u64, asked: u64, v: Vec<Entry>, all: bool) {
        /// Nobody reads more than this; they write another word.
        const MOST: usize = 3000;
        let Some((n, t)) = self.tab(id) else { return };
        let tab = &mut self.rooms[n].pane.tabs[t];
        let order = self.hall.set.order(tab.here());
        let Some(h) = tab.hits.as_mut().filter(|_| tab.asked == asked) else { return };
        let new = !v.is_empty();
        let path = |e: &Entry| (e.dir.clone(), e.name.clone());
        let marked: Vec<_> = tab.marks.iter().map(|i| (i, path(&h[i]))).collect();
        h.extend(v);
        h.truncate(MOST);
        let len = h.len();
        if new {
            order.sort(h);
            // Usually nothing is marked yet, or one.
            let lead = tab.marks.lead;
            let to: HashMap<usize, usize> = marked.iter().filter_map(|(i, p)| Some((*i, h.iter().position(|e| path(e) == *p)?))).collect();
            tab.marks = tab.marks.moved(len, |i| to.get(&i).copied());
            tab.marks.lead = tab.marks.lead.or(lead.filter(|_| marked.is_empty()));
        }
        if all || len == MOST {
            tab.seeking = false;
        }
        if len == MOST {
            self.stop_seeking(id);
        }
        if new || all || len == MOST {
            self.dirty(n, Part::Body.bit() | Part::Head.bit() | Part::Isle.bit());
        }
    }

    // Texts.

    /// The views look for the texts that are being written in the state, but every window has its own.
    pub fn enter(&mut self, win: isize) {
        if self.inside == win {
            return;
        }
        let st = &mut self.hall.st;
        let (field, drafts) = (st.field.take(), std::mem::take(&mut st.drafts));
        if let Some(r) = self.rooms.iter_mut().find(|r| r.win == self.inside) {
            (r.field, r.drafts) = (field, drafts);
        }
        if let Some(r) = self.rooms.iter_mut().find(|r| r.win == win) {
            (st.field, st.drafts) = (r.field.take(), std::mem::take(&mut r.drafts));
        }
        self.inside = win;
    }
    /// The field that is written in, in the window that is being worked on.
    pub fn field(&self) -> Option<Field> {
        self.hall.st.field
    }
    /// Stop writing without doing anything with it.
    pub fn drop_field(&mut self) {
        let f = self.hall.st.field.take();
        if let Some(n) = self.room(self.inside) {
            let p = &mut self.rooms[n].pane;
            (p.rename, p.address) = (None, false);
            if f.is_some() {
                self.dirty(n, Part::Top.bit() | Part::Body.bit() | Part::Isle.bit());
            }
        }
    }

    // The clipboard.

    fn clipboard(&mut self) {
        let (paths, other) = clipboard::has_files();
        self.hall.paste = paths || other;
        let cut: HashSet<String> = if paths { clipboard::read_files(self.host).filter(|f| f.1) } else { None }.into_iter().flat_map(|f| f.0).map(|p| p.to_lowercase()).collect();
        if cut != self.hall.cut {
            self.hall.cut = cut;
            self.dirty_all(Part::Body.bit());
        }
    }

    // Menus and bubbles.

    pub fn close_pop(&mut self) {
        if let Some(mut p) = self.pop.take() {
            p.close(&Cx { gfx: &self.gfx, hall: &self.hall, motion: self.motion, k: 1.0 });
            self.fading.push(Fading::Pop(p));
        }
    }
    /// No bubble any more.
    pub fn hush(&mut self) {
        self.cancel(Tick::Tip);
        if let Some(mut b) = self.bubble.take() {
            b.close(&Cx { gfx: &self.gfx, hall: &self.hall, motion: self.motion, k: 1.0 });
            self.fading.push(Fading::Bubble(b));
        }
    }

    // The loop.

    pub fn later(&mut self, t: Tick, ms: u64) {
        self.cancel(t);
        self.timers.push((t, Instant::now() + Duration::from_millis(ms)));
    }
    /// As `later`, but a time that has been set already stays.
    pub fn after(&mut self, t: Tick, ms: u64) {
        if !self.timers.iter().any(|x| x.0 == t) {
            self.later(t, ms);
        }
    }
    pub fn cancel(&mut self, t: Tick) {
        self.timers.retain(|x| x.0 != t);
    }
    fn turn(&mut self) {
        // What is done here makes things happen in turn. They come to an end, but nobody has to wait for it.
        for _ in 0..30 {
            let mut any = false;
            while let Some(e) = frame::next() {
                self.event(e);
                any = true;
            }
            self.link.awake();
            while let Ok(m) = self.rx.try_recv() {
                self.message(m);
                any = true;
            }
            let now = Instant::now();
            let due: Vec<Tick> = self.timers.iter().filter(|t| t.1 <= now).map(|t| t.0).collect();
            for t in due {
                self.cancel(t);
                self.tick(t);
                any = true;
            }
            self.settle();
            if !any {
                break;
            }
        }
        self.arm();
    }
    /// Have Windows wake us up when something is due.
    fn arm(&mut self) {
        let now = Instant::now();
        let skins = self.rooms.iter_mut().filter_map(|r| r.skin.tick(now)).min();
        self.fading.retain(|f| {
            match f {
                Fading::Pop(p) => p.gone(),
                Fading::Bubble(b) => b.gone(),
            }
            .is_some_and(|t| t > now)
        });
        let fading = self.fading.iter().filter_map(|f| match f {
            Fading::Pop(p) => p.gone(),
            Fading::Bubble(b) => b.gone(),
        });
        // Somebody else's window may still need us; look again in a while.
        let idle = self.rooms.is_empty().then(|| now + Duration::from_millis(400));
        let next = self.timers.iter().map(|t| t.1).chain(skins).chain(fading).chain(idle).min();
        let ms = next.map_or(60_000, |t| t.saturating_duration_since(now).as_millis().min(60_000) as u32 + 1);
        unsafe {
            SetTimer(Some(hwnd(self.host)), 1, ms, None);
        }
    }

    fn event(&mut self, e: Ev) {
        match e {
            Ev::Move(w, x, y) => self.moved(w, x, y),
            Ev::Leave(w) => self.left(w),
            Ev::Press(w, b, x, y, twice) => self.pressed(w, b, x, y, twice),
            Ev::Release(w, b, x, y) => self.released(w, b, x, y),
            Ev::Lost => self.lost(),
            Ev::Held => {
                self.close_pop();
                self.hush();
                self.end_writing();
            }
            Ev::Wheel(w, by, x, y) => self.wheel(w, by, x, y),
            Ev::Key(w, k) => self.key(w, k),
            Ev::Char(w, c) => self.letter(w, c),
            Ev::Turn(w, by) => {
                if let Some(n) = self.room(w) {
                    self.close_pop();
                    self.act(n, super::Do::Turn(by));
                }
            }
            Ev::Active(w, on) => {
                let Some(n) = self.room(w) else { return };
                if !on {
                    self.close_pop();
                    self.hush();
                    self.enter(w);
                    self.end_writing();
                }
                self.rooms[n].pane.active = on;
                let time = self.motion.content_in();
                let _ = self.rooms[n].skin.active(on, time);
            }
            Ev::Size(w, how, x, y) => {
                let Some(n) = self.room(w) else { return };
                let r = &mut self.rooms[n];
                let back = std::mem::replace(&mut r.small, how == Size::Small);
                if r.small {
                    return;
                }
                let full = how == Size::Full;
                if r.skin.size != (x, y) || r.pane.full != full || back {
                    (r.skin.size, r.pane.full) = ((x, y), full);
                    // What is where follows by itself; the button on top has another picture.
                    r.dirty |= Part::Top.bit();
                    self.over = None;
                }
            }
            Ev::Placed(w) => {
                if let Some(n) = self.room(w) {
                    self.keep_place(n);
                }
            }
            Ev::Scale(w) => {
                if let Some(n) = self.room(w) {
                    let k = frame::scale(w);
                    self.rooms[n].skin.k = k;
                    frame::reach(w, reach(k));
                    self.redo(n);
                }
            }
            Ev::Close(w) => {
                if let Some(n) = self.room(w) {
                    self.act(n, super::Do::Close);
                }
            }
            Ev::Clipboard => self.clipboard(),
            Ev::Look => self.later(Tick::Look, 150),
            Ev::Devices => self.later(Tick::Disks, 400),
            Ev::Visit(v) => self.asked_for(v),
            Ev::Dismissed => {
                let all: Vec<isize> = self.rooms.iter().filter(|r| !r.leaving).map(|r| r.win).collect();
                for w in all {
                    if let Some(n) = self.room(w) {
                        self.act(n, super::Do::Close);
                    }
                }
            }
            Ev::Ending => {
                for n in 0..self.rooms.len() {
                    self.keep_place(n);
                }
                self.save();
            }
        }
    }
    /// The program was started, for the first time or once more, to show something.
    fn asked_for(&mut self, v: Visit) {
        let (place, mark) = v.place();
        let tune = v.at == TUNE;
        let there = self.rooms.iter().rposition(|r| !v.new && !r.leaving && (tune || r.pane.now().here().key() == place.key()));
        let Some(n) = there.or_else(|| self.open(place, None).ok()) else { return };
        self.rooms[n].pane.now_mut().choose = mark;
        if tune && !self.rooms[n].pane.tune {
            self.act(n, super::Do::Tune);
        }
        if there.is_some() {
            let win = self.rooms[n].win;
            if !self.quiet {
                frame::raise(win);
            }
            if !self.rooms[n].pane.now().choose.is_empty() {
                self.read(n, self.rooms[n].pane.tab);
            }
        }
    }

    fn message(&mut self, m: Msg) {
        let n = match m {
            Msg::News(n) => n,
            Msg::Wallpaper(_, accent, _) => {
                if let Some(a) = accent.filter(|a| *a != self.hall.st.accent) {
                    self.hall.st.accent = a;
                    self.restyle();
                }
                return;
            }
            _ => return,
        };
        match n {
            News::List(id, asked, r, thrown) => self.listed(id, asked, r, thrown),
            News::Found(id, asked, v, all) => self.found(id, asked, v, all),
            News::Changed(id) => self.after(Tick::Reload(id), 150),
            News::Settings => self.later(Tick::Look, 200),
            News::Known(v) => {
                if v != self.hall.known {
                    self.hall.known = v;
                    self.dirty_all(Part::ALL);
                }
            }
            News::Pinned => self.pinned(),
            News::Pins(v) => {
                if v != self.hall.pinned {
                    self.hall.pinned = v;
                    self.dirty_all(Part::Side.bit());
                    self.homes();
                }
            }
            News::Disks(v) => {
                if v != self.hall.disks {
                    self.hall.disks = v;
                    self.dirty_all(Part::Side.bit() | Part::Top.bit());
                    self.homes();
                }
            }
            News::Tools(v) => self.hall.tools = v.into_iter().map(|mut t| (t.icon.take().map(drawn), t)).map(|(b, t)| (t, b)).collect(),
            News::Openers(w, path, v) => {
                if let Some(n) = self.room(w) {
                    self.hall.openers = v.into_iter().map(|mut o| (o.icon.take().map(drawn), o)).map(|(b, o)| (o, b)).collect();
                    self.menu_here(n, super::Bill::With(path));
                }
            }
            News::Recent(v) => {
                if v != self.hall.recent {
                    self.hall.recent = v;
                    self.homes();
                }
            }
            News::Kinds(v) => {
                self.hall.kinds.borrow_mut().extend(v);
                self.dirty_all(Part::Body.bit());
            }
            News::Pic(key, px, p) => {
                if matches!(&key, Key::Own(f) if self.hall.pin(f).is_some()) {
                    self.dirty_all(Part::Side.bit());
                }
                self.hall.pics.put(key, px, p);
                self.after(Tick::Pics, 30);
            }
            News::Emptied => self.touch(&[]),
            News::Step(id, done) => self.progress(id, done),
            News::Done(id, r) => self.finished(id, r),
            News::Menu(w, c) => {
                if let (Some(n), folder::Chosen::Rename) = (self.room(w), c) {
                    self.act(n, super::Do::Rename);
                }
            }
            News::Taken => {
                self.grab = Grab::None;
                self.unhold();
            }
            News::Where(w, typed, a) => self.led(w, typed, a),
            News::Goto(w, place) => {
                if let Some(n) = self.room(w) {
                    self.go(n, place);
                }
            }
        }
    }
    /// The first page of every window that shows it.
    fn homes(&mut self) {
        for r in self.rooms.iter_mut().filter(|r| *r.pane.now().here() == Place::Home) {
            r.dirty |= Part::Body.bit();
        }
    }

    fn tick(&mut self, t: Tick) {
        match t {
            Tick::Pics => self.dirty_all(Part::Body.bit()),
            Tick::Seek(w) => self.seek(w),
            Tick::Reload(id) => {
                if let Some((n, t)) = self.tab(id) {
                    self.read(n, t);
                }
            }
            Tick::Patience(w) => {
                if let Some(n) = self.room(w) {
                    self.dirty(n, Part::Body.bit() | Part::Isle.bit());
                }
            }
            Tick::Look => {
                let cfg = Config::load(&file("config.toml"));
                let look = util::system_look();
                if cfg.look != self.hall.st.cfg.look || cfg.general != self.hall.st.cfg.general || look != self.hall.st.look {
                    (self.hall.st.cfg, self.hall.st.look) = (cfg, look);
                    self.restyle();
                }
            }
            Tick::Disks => self.places(),
            Tick::Save => self.save(),
            Tick::Said(w) => {
                if let Some(n) = self.room(w) {
                    self.rooms[n].pane.said = None;
                    self.dirty(n, Part::Isle.bit());
                }
            }
            Tick::Tip => self.tip(),
            Tick::Spring => self.spring(),
            Tick::Roll => self.roll(),
            Tick::Trim => self.gfx.trim(),
            // This alone is enough: whether we are done is asked after everything that happens.
            Tick::Leave if self.rooms.is_empty() => self.later(Tick::Leave, 2000),
            Tick::Leave => {}
        }
    }

    /// Paint what is different.
    pub fn settle(&mut self) {
        for n in 0..self.rooms.len() {
            if self.rooms[n].small || self.rooms[n].dirty == 0 {
                continue;
            }
            let win = self.rooms[n].win;
            // Somebody may be writing in another window.
            let back = self.inside;
            self.enter(win);
            self.hall.st.now = util::local_now();
            self.hall.pics.next();
            let dirty = std::mem::take(&mut self.rooms[n].dirty);
            let on = if std::mem::take(&mut self.rooms[n].glide) { self.motion.follow() } else { None };
            let (cx, r) = self.stage(n);
            if r.skin.paint(&cx, &r.pane, dirty, on).is_err() && self.gfx.recover() {
                // The graphics device was taken away: a new driver, a crash, sleep.
                for n in 0..self.rooms.len() {
                    self.redo(n);
                }
                return self.settle();
            }
            self.hall.pics.ask();
            let ask = self.hall.unnamed.take();
            if !ask.is_empty() {
                let link = self.link.clone();
                thread("kinds", move || link.send(Msg::News(News::Kinds(ask.into_iter().map(|e| (e.clone(), folder::kind(&e, false))).collect()))));
            }
            let r = &mut self.rooms[n];
            frame::zones(win, r.skin.zones(r.pane.ask.is_some()));
            let title = self.hall.title(r.pane.now().here());
            if title != r.title {
                frame::title(win, &title);
                r.title = title;
            }
            if let Some(c) = r.skin.caret() {
                let k = r.skin.k;
                win::caret(win, (c.x * k) as i32, (c.y * k) as i32, (c.h * k) as i32);
            }
            if let Some((_, x, y)) = self.pointer.filter(|p| p.0 == win && self.grab.free()) {
                self.point(n, x, y);
            }
            if back != 0 && back != win && self.room(back).is_some() {
                self.enter(back);
            }
        }
    }
}

/// In the recycle bin the third column says where something was.
fn sort_thrown(v: &mut [Thrown], order: Order) {
    v.sort_by(|a, b| match order.by {
        SortBy::Kind => {
            let o = files::natural(&a.from, &b.from).then_with(|| files::natural(&a.entry.name, &b.entry.name));
            if order.descending {
                o.reverse()
            } else {
                o
            }
        }
        _ => order.compare(&a.entry, &b.entry),
    });
}
/// An icon, ready to be painted.
fn drawn(p: Pixels) -> Rc<Bitmap> {
    Bitmap::new(p.w, p.h, p.bgra)
}
