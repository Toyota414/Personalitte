//! What a window shows: its tabs, and in each a folder.
use crate::files::pics::Pics;
use crate::files::Do;
use crate::state::State;
use smooth_compose::Bitmap;
use smooth_core::files::{self, Entry, Marks, Place, Settings, Trail};
use smooth_core::i18n::tr;
use smooth_platform::folder::{Disk, Known, Pin, Thrown, Trouble, Watch};
use smooth_platform::pack::{Opener, Tool};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::Instant;

/// A name on one line or two.
type Lines = (String, Option<String>);

/// What all windows know.
pub struct Hall {
    pub st: State,
    pub set: Settings,
    pub pics: Pics,
    pub known: Vec<Known>,
    /// The folders pinned in Windows.
    pub pinned: Vec<Pin>,
    pub disks: Vec<Disk>,
    /// What was opened last, with the folders these are in.
    pub recent: Vec<Entry>,
    /// The archivers that are installed, and what can open the file that was asked about last; each with its icon.
    pub tools: Vec<(Tool, Option<Rc<Bitmap>>)>,
    pub openers: Vec<(Opener, Option<Rc<Bitmap>>)>,
    /// Paths of what was cut and waits to be put somewhere, in small letters.
    pub cut: HashSet<String>,
    /// There are files in the clipboard.
    pub paste: bool,
    /// What Windows calls files, by extension, and the extensions still to be asked about.
    pub kinds: RefCell<HashMap<String, String>>,
    pub unnamed: RefCell<Vec<String>>,
    /// Names broken into lines, and for which width that is.
    pub lines: RefCell<(u32, HashMap<String, Lines>)>,
    /// How much can be undone, and done again.
    pub undo: usize,
    pub redo: usize,
}
impl Hall {
    pub fn new(st: State, set: Settings, pics: Pics) -> Hall {
        Hall {
            st,
            set,
            pics,
            known: vec![],
            pinned: vec![],
            disks: vec![],
            recent: vec![],
            tools: vec![],
            openers: vec![],
            cut: Default::default(),
            paste: false,
            kinds: Default::default(),
            unnamed: Default::default(),
            lines: Default::default(),
            undo: 0,
            redo: 0,
        }
    }
    /// The folders on the side: those pinned in Windows, or if there are none those everybody has.
    pub fn pins(&self) -> Vec<Pin> {
        if self.pinned.is_empty() {
            return self.known.iter().map(|k| Pin { path: k.path.clone(), name: k.name.clone(), own: false }).collect();
        }
        self.pinned.clone()
    }
    pub fn pin(&self, path: &str) -> Option<&Pin> {
        self.pinned.iter().find(|p| files::same(&p.path, path))
    }
    pub fn known(&self, path: &str) -> Option<&Known> {
        self.known.iter().find(|k| files::same(&k.path, path))
    }
    /// The disk this is the root of.
    pub fn disk(&self, path: &str) -> Option<&Disk> {
        self.disks.iter().find(|d| files::same(&d.path, path))
    }
    /// What a place is called.
    pub fn title(&self, p: &Place) -> String {
        match p {
            Place::Home => tr("Home").into(),
            Place::Bin => tr("Recycle bin").into(),
            Place::Folder(f) => self.folder_name(f),
        }
    }
    pub fn folder_name(&self, f: &str) -> String {
        if let Some(k) = self.known(f) {
            return k.name.clone();
        }
        match self.disk(f) {
            Some(d) => disk_name(d),
            None => files::name(f).to_string(),
        }
    }
}
/// `Windows (C:)`.
pub fn disk_name(d: &Disk) -> String {
    use smooth_platform::folder::DiskKind;
    let plain = match d.kind {
        DiskKind::Fixed => tr("Local disk"),
        DiskKind::Removable => tr("Removable disk"),
        DiskKind::Network => tr("Network drive"),
        DiskKind::Disc => tr("Disc"),
    };
    format!("{} ({})", if d.name.is_empty() { plain } else { &d.name }, d.path.trim_end_matches('\\'))
}

/// How a folder is doing.
#[derive(Clone, Debug, PartialEq)]
pub enum Stage {
    /// It is being read, since then.
    Reading(Instant),
    Ready,
    Failed(Trouble),
}

pub struct Tab {
    pub id: u64,
    pub trail: Trail,
    pub stage: Stage,
    /// Everything in the folder, in order.
    pub all: Vec<Entry>,
    /// In the recycle bin: the same things, with where they came from.
    pub thrown: Vec<Thrown>,
    /// What fits the search, in this folder and below.
    pub hits: Option<Vec<Entry>>,
    pub query: String,
    pub seeking: bool,
    pub marks: Marks,
    pub scroll: f32,
    /// How far each folder was scrolled, and what was marked there, for coming back.
    pub kept: HashMap<String, (f32, Option<String>)>,
    /// Names to mark as soon as they are there.
    pub choose: Vec<String>,
    /// Nothing of this place has been shown yet.
    pub fresh: bool,
    /// The number of the last question; answers to others are old.
    pub asked: u64,
    pub watch: Option<Watch>,
}
impl Tab {
    pub fn new(id: u64, at: Place) -> Tab {
        Tab {
            id,
            trail: Trail::new(at),
            stage: Stage::Reading(Instant::now()),
            all: vec![],
            thrown: vec![],
            hits: None,
            query: String::new(),
            seeking: false,
            marks: Marks::default(),
            scroll: 0.0,
            kept: Default::default(),
            choose: vec![],
            fresh: true,
            asked: 0,
            watch: None,
        }
    }
    pub fn here(&self) -> &Place {
        self.trail.here()
    }
    pub fn dir(&self) -> Option<&str> {
        self.here().path()
    }
    /// What is listed.
    pub fn rows(&self) -> &[Entry] {
        self.hits.as_deref().unwrap_or(&self.all)
    }
    pub fn path(&self, e: &Entry) -> String {
        match e.dir.as_deref().or(self.dir()) {
            Some(d) => files::join(d, &e.name),
            None => String::new(),
        }
    }
    /// Where a line of the list really is; in the recycle bin files have other names.
    pub fn real(&self, i: usize) -> String {
        match self.here() {
            Place::Bin => self.thrown.get(i).map(|t| t.path.clone()).unwrap_or_default(),
            _ => self.rows().get(i).map(|e| self.path(e)).unwrap_or_default(),
        }
    }
    /// The paths of everything that is marked.
    pub fn marked(&self) -> Vec<String> {
        self.marks.iter().map(|i| self.real(i)).filter(|p| !p.is_empty()).collect()
    }
    /// The one thing that is marked.
    pub fn one(&self) -> Option<(usize, &Entry)> {
        let i = self.marks.first().filter(|_| self.marks.count() == 1)?;
        Some((i, self.rows().get(i)?))
    }
}

/// A question that has to be answered first.
#[derive(Clone)]
pub struct Ask {
    pub title: String,
    pub text: String,
    /// What the button says that does it.
    pub yes: String,
    pub bad: bool,
    /// What then happens.
    pub then: Then,
}
#[derive(Clone)]
pub enum Then {
    Erase(Vec<String>),
    Burn(Vec<smooth_platform::folder::Id>),
    EmptyBin,
    /// The window closes although something is still being done.
    Leave,
}

/// Something the island at the bottom says for a moment.
#[derive(Clone)]
pub struct Said {
    pub text: String,
    pub bad: bool,
    /// What can be done about it: a word and an action.
    pub act: Option<(String, Do)>,
}
/// Work on files that is under way.
#[derive(Clone)]
pub struct Working {
    pub id: u64,
    pub text: String,
    pub done: f32,
    pub since: Instant,
    pub stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

pub struct Pane {
    pub tabs: Vec<Tab>,
    pub tab: usize,
    /// The panel with the settings is open.
    pub tune: bool,
    pub ask: Option<Ask>,
    /// The line whose name is being changed.
    pub rename: Option<usize>,
    /// The address is being written.
    pub address: bool,
    pub said: Option<Said>,
    pub jobs: Vec<Working>,
    /// The window fills the screen.
    pub full: bool,
    pub active: bool,
    /// The line that what is being dragged would go into.
    pub over: Option<usize>,
}
impl Pane {
    pub fn new(t: Tab) -> Pane {
        Pane { tabs: vec![t], tab: 0, tune: false, ask: None, rename: None, address: false, said: None, jobs: vec![], full: false, active: true, over: None }
    }
    pub fn now(&self) -> &Tab {
        &self.tabs[self.tab]
    }
    pub fn now_mut(&mut self) -> &mut Tab {
        &mut self.tabs[self.tab]
    }
}
