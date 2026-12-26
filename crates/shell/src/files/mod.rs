//! The file manager: windows with folders in them, made of the same stuff as the bar. It runs in a process of its
//! own, because what other programs put into its menus and pictures must not be able to take the bar with it, and
//! because everything it needs is given back when the last window closes.
pub mod deeds;
pub mod door;
pub mod drag;
pub mod frame;
pub mod hands;
pub mod house;
pub mod pane;
pub mod pics;
pub mod plan;
pub mod pop;
pub mod sheet;
pub mod show;
pub mod skin;
pub mod view;

use pane::{Hall, Pane};
use smooth_core::color::{Color, Palette};
use smooth_core::files::{Entry, Place, Settings, Sorting, View};
use smooth_core::pack::{Job, Packer};
use smooth_platform::folder::{Address, Chosen, Disk, Known, Pin, Report, Thrown, Trouble};
use smooth_platform::image::Pixels;
use smooth_platform::pack::{Opener, Tool};
use std::rc::Rc;

/// What there is to see in a window, as far as it decides where things are.
pub fn shown(h: &Hall, p: &Pane) -> plan::Shown {
    let t = p.now();
    let listed = h.set.view == View::List || t.hits.is_some();
    plan::Shown {
        tabs: p.tabs.len(),
        head: listed && !t.rows().is_empty() && (*t.here() != Place::Home || t.hits.is_some()),
        seeking: h.st.field == Some(crate::state::Field::Find) || !t.query.is_empty(),
        tune: p.tune,
        full: p.full,
    }
}
/// The ground of what floats over the rest: menus, questions, the island at the bottom.
pub fn raised(p: &Palette) -> Color {
    if p.dark {
        p.solid.mix(Color::WHITE, 0.09)
    } else {
        Color::WHITE
    }
}

/// What can be asked for in a window.
#[derive(Clone)]
pub enum Do {
    /// Back or forth.
    Turn(isize),
    Up,
    Refresh,
    Go(Place),
    InTab(Place),
    InWindow(Place),
    Tab(usize),
    CloseTab(usize),
    Minimize,
    Maximize,
    Close,
    View(View),
    /// Put the folder that is shown into another order.
    Sort(Sorting),
    /// Put all folders into the order of this one.
    SortAll,
    /// Show one of the menus.
    Menu(Bill),
    /// The panel with everything that can be changed.
    Tune,
    /// Write an address.
    Address,
    /// No longer look for anything.
    Forget,
    Open,
    /// Ask which program is to open what is marked.
    OpenWith,
    /// Open a file with one of those the menu offers.
    OpenBy(String, usize),
    /// Choose from all programs there are.
    OpenAny(String),
    /// Pack these, or take them out.
    Pack(Packer, Job, Vec<String>),
    Copy,
    Cut,
    Paste,
    /// Into a folder that is not the one that is shown.
    PasteInto(String),
    CopyPath(Vec<String>),
    Rename,
    Delete,
    /// For good.
    Erase,
    Restore,
    EmptyBin,
    NewFolder,
    NewFile,
    All,
    Properties(Vec<String>),
    /// A command line in a folder.
    Terminal(String),
    /// The folder in a window of Windows' own Explorer.
    Explorer(String),
    /// The menu of Windows, for files in a folder or for the folder itself.
    More(String, Vec<String>),
    Undo,
    Redo,
    /// End what is being done to files.
    Stop,
    Pin(String),
    Unpin(String),
    /// Of these folders; `None`: like all others.
    Color(Vec<String>, Option<String>),
    Set(Rc<dyn Fn(&mut Settings)>),
    /// Open one file.
    File(String),
    /// Show the folder a file is in, with the file marked.
    Reveal(String),
    /// Close all tabs but this one.
    OnlyTab(usize),
    Yes,
    No,
}

/// What a menu is about.
#[derive(Clone, Debug, PartialEq)]
pub enum Bill {
    /// How files are shown.
    View,
    New,
    /// What is marked.
    Files,
    /// The folder that is being shown.
    Here,
    /// A place on the side, on the first page or among the steps to here.
    Place(Place),
    /// A file on the first page.
    File(String),
    /// Everything an archiver can do with these.
    Pack(Packer, Vec<String>),
    /// The programs that can open a file.
    With(String),
    Tab(usize),
}

/// Something that can be dragged from one end to the other.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Knob {
    Icon,
    Round,
    Clear,
}

/// What comes back from other threads.
pub enum News {
    /// What is in a folder, for the tab with this number and the question with this one.
    List(u64, u64, Result<Vec<Entry>, Trouble>, Vec<Thrown>),
    /// Something that was searched for; `true` when that was all.
    Found(u64, u64, Vec<Entry>, bool),
    /// Something changed in the folder of a tab.
    Changed(u64),
    /// Something changed in the folder with the settings.
    Settings,
    Known(Vec<Known>),
    Pins(Vec<Pin>),
    /// They may have changed in Windows.
    Pinned,
    Disks(Vec<Disk>),
    /// The recycle bin has been emptied.
    Emptied,
    Recent(Vec<Entry>),
    Tools(Vec<Tool>),
    /// What can open a file, for the window that asked.
    Openers(isize, String, Vec<Opener>),
    Kinds(Vec<(String, String)>),
    Pic(pics::Key, i32, Option<Pixels>),
    Step(u64, f32),
    Done(u64, Report),
    Menu(isize, Chosen),
    /// What was dragged out has been let go.
    Taken,
    /// A shortcut led to a folder.
    Goto(isize, Place),
    /// What an address that was written in a window leads to.
    Where(isize, String, Option<Address>),
}
