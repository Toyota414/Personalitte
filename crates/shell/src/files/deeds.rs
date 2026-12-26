//! What is asked for is done here: going somewhere, changing files, changing how things look.
use super::house::{House, Tick};
use super::pane::{Ask, Said, Tab, Then, Working};
use super::skin::Part;
use super::{frame, Do, News};
use crate::jobs::Msg;
use crate::state::Field;
use crate::win;
use smooth_core::edit::TextBox;
use smooth_core::files::{self, Deed, Layout, Place, Settings, View, Wrong};
use smooth_core::i18n::{plural, tr};
use smooth_platform::folder::{self, Address, Id, Job, Manner, Report};
use smooth_platform::util::{cursor, run, thread};
use smooth_platform::{apps, clipboard, pack};
use std::cell::Cell;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::Win32::UI::Input::KeyboardAndMouse::VK_SHIFT;
use windows::Win32::UI::WindowsAndMessaging::{SC_MAXIMIZE, SC_MINIMIZE, SC_RESTORE};

/// Whether something is done for the first time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    New,
    Undo,
    Redo,
}
/// What a job was started for.
pub struct Origin {
    win: isize,
    way: Way,
    job: Job,
    /// What was cut has been pasted.
    cut: bool,
}

/// No more files than this are opened at once.
const HEAP: usize = 15;

/// What a number of files are called in a sentence.
fn what(v: &[String]) -> String {
    match v {
        [one] => {
            let n = files::name(one);
            let short: String = n.chars().take(30).collect();
            if short.len() < n.len() {
                format!("{short}…")
            } else {
                short
            }
        }
        _ => plural(v.len() as u64, "item", "items", ["element", "elementy", "elementów"], ["item", "itens"]),
    }
}
/// The folders in which something changes.
fn places(j: &Job) -> Vec<String> {
    let homes = |v: &[String]| v.iter().filter_map(|f| files::parent(f)).collect::<Vec<_>>();
    let mut v = match j {
        Job::Copy { to, .. } | Job::Link { to, .. } => vec![to.clone()],
        Job::Move { files, to } => [homes(files), vec![to.clone()]].concat(),
        Job::Rename { file, .. } => homes(std::slice::from_ref(file)),
        Job::Delete { files, .. } => homes(files),
        Job::NewFolder { dir, .. } | Job::NewFile { dir, .. } => vec![dir.clone()],
        Job::Put(v) => v.iter().flat_map(|(a, b)| [files::parent(a), files::parent(b)]).flatten().collect(),
        Job::Restore(v) => v.iter().filter_map(|x| files::parent(&x.1)).collect(),
        Job::Burn(_) => vec![],
    };
    v.sort();
    v.dedup();
    v
}
fn text(j: &Job, way: Way) -> String {
    let say = |s: &str, v: &[String]| s.replace("{}", &what(v));
    match j {
        _ if way == Way::Undo => tr("Undoing…").into(),
        Job::Copy { files, .. } => say(tr("Copying {}"), files),
        Job::Move { files, .. } => say(tr("Moving {}"), files),
        Job::Delete { files, .. } => say(tr("Deleting {}"), files),
        _ => tr("One moment…").into(),
    }
}

impl House {
    pub fn act(&mut self, n: usize, d: Do) {
        let win = self.rooms[n].win;
        self.enter(win);
        // What was being written is decided by what is clicked, before that happens.
        if !matches!(d, Do::Address | Do::Forget) {
            self.end_writing();
        }
        let t = self.rooms[n].pane.now();
        let (here, dir, marked) = (t.here().clone(), t.dir().map(str::to_string), t.marked());
        let bin = here == Place::Bin;
        match d {
            Do::Turn(by) => {
                if by < 0 && t.hits.is_some() {
                    return self.forget(n);
                }
                if t.trail.can(by) {
                    self.leave(n);
                    let t = self.rooms[n].pane.now_mut();
                    t.trail.turn(by);
                    self.arrive(n);
                }
            }
            Do::Up => match &here {
                Place::Home => {}
                Place::Folder(f) => match files::parent(f) {
                    Some(p) => {
                        let from = files::name(f).to_string();
                        self.go(n, Place::Folder(p));
                        self.rooms[n].pane.now_mut().choose = vec![from];
                    }
                    None => self.go(n, Place::Home),
                },
                Place::Bin => self.go(n, Place::Home),
            },
            Do::Refresh => {
                if t.hits.is_some() && !bin {
                    self.rooms[n].pane.now_mut().query.clear();
                    return self.seek(win);
                }
                let i = self.rooms[n].pane.tab;
                self.read(n, i);
            }
            Do::Go(p) => self.go(n, p),
            Do::InTab(p) => {
                self.leave(n);
                let tab = Tab::new(self.id(), p);
                let r = &mut self.rooms[n];
                let at = r.pane.tab + 1;
                r.pane.tabs.insert(at, tab);
                r.pane.tab = at;
                r.glide = true;
                self.arrive(n);
            }
            Do::InWindow(p) => {
                let _ = self.open(p, Some(n));
            }
            Do::Tab(i) => self.show_tab(n, i),
            Do::CloseTab(i) => self.close_tab(n, i),
            Do::OnlyTab(i) => {
                self.show_tab(n, i);
                let keep = self.rooms[n].pane.now().id;
                while let Some(i) = self.rooms[n].pane.tabs.iter().position(|t| t.id != keep) {
                    self.close_tab(n, i);
                }
            }
            Do::Minimize => frame::command(win, SC_MINIMIZE),
            Do::Maximize => frame::command(win, if frame::full(win) { SC_RESTORE } else { SC_MAXIMIZE }),
            Do::Close => {
                if self.rooms[n].pane.jobs.is_empty() {
                    return self.close(n);
                }
                self.ask(n, tr("Something is still being done here"), tr("The window closes now. The work goes on by itself until it is finished."), tr("Close"), false, Then::Leave);
            }
            Do::View(v) => self.change(move |s| s.view = v),
            // This place only: each has an order of its own.
            Do::Sort(to) => self.change(move |s| s.arrange(&here, to)),
            Do::SortAll => self.change(move |s| s.arrange_all(&here)),
            Do::Menu(b) => self.menu_here(n, b),
            Do::Tune => {
                let r = &mut self.rooms[n];
                r.pane.tune ^= true;
                (r.dirty, r.glide) = (Part::ALL, true);
            }
            Do::Address => {
                if self.field() == Some(Field::Address) {
                    return;
                }
                self.end_writing();
                let mut b = TextBox::new(dir.as_deref().unwrap_or(""));
                b.select_all();
                self.hall.st.drafts.insert(Field::Address, b);
                self.hall.st.field = Some(Field::Address);
                self.rooms[n].pane.address = true;
                self.dirty(n, Part::Top.bit());
            }
            Do::Forget => self.forget(n),
            Do::Open => self.open_marked(n),
            Do::OpenWith => {
                if let Some(f) = marked.first().cloned() {
                    let link = self.link.clone();
                    thread("openers", move || {
                        let v = pack::openers(&f, 32);
                        link.send(Msg::News(News::Openers(win, f, v)));
                    });
                }
            }
            Do::OpenBy(f, i) => self.hall.openers.get(i).iter().for_each(|o| pack::open_by(&f, &o.0)),
            Do::OpenAny(f) => folder::open_with(win, &f),
            Do::Pack(by, job, v) => self.hall.tools.iter().filter(|t| t.0.packer == by).for_each(|t| pack::run(&t.0, job, v.clone())),
            Do::Copy | Do::Cut if bin || marked.is_empty() => {}
            Do::Copy => {
                clipboard::write_files(self.host, &marked, false);
            }
            Do::Cut => {
                clipboard::write_files(self.host, &marked, true);
            }
            Do::Paste => {
                if let Some(d) = dir {
                    self.paste(n, d);
                }
            }
            Do::PasteInto(d) => self.paste(n, d),
            Do::CopyPath(v) => {
                if !v.is_empty() && clipboard::write(self.host, &clipboard::Clip::Text(v.join("\r\n"))) {
                    self.say(n, tr("Copied").into(), false, None);
                }
            }
            Do::Rename => {
                let m = &t.marks;
                if let Some(i) = m.lead.filter(|i| m.has(*i)).or(m.first()).filter(|_| !bin) {
                    self.rename(n, i);
                }
            }
            Do::Delete if bin => self.act(n, Do::Erase),
            Do::Delete => {
                if !marked.is_empty() {
                    self.throw(n, marked);
                }
            }
            Do::Erase => {
                if marked.is_empty() {
                    return;
                }
                let names: Vec<String> = t.marks.iter().filter_map(|i| t.rows().get(i)).map(|e| e.name.clone()).collect();
                let ids: Vec<Id> = t.marks.iter().filter_map(|i| t.thrown.get(i)).map(|x| x.id.clone()).collect();
                let then = if bin { Then::Burn(ids) } else { Then::Erase(marked) };
                let text = tr("{} will not go to the recycle bin and cannot be brought back.").replace("{}", &what(&names));
                self.ask(n, tr("Delete for good?"), &text, tr("Delete"), true, then);
            }
            Do::Restore => {
                let v: Vec<(Id, String)> = t.marks.iter().filter_map(|i| t.thrown.get(i)).map(|x| (x.id.clone(), files::join(&x.from, &x.entry.name))).collect();
                if !v.is_empty() {
                    self.begin(n, Job::Restore(v), Way::New, false);
                }
            }
            Do::EmptyBin => self.ask(n, tr("Empty the recycle bin?"), tr("Everything in it is deleted for good and cannot be brought back."), tr("Empty"), true, Then::EmptyBin),
            Do::NewFolder | Do::NewFile => {
                let Some(dir) = dir else { return };
                let is_folder = matches!(d, Do::NewFolder);
                let name = files::free(if is_folder { tr("New folder") } else { tr("New text file.txt") }, |n| folder::exists(&files::join(&dir, n)));
                if t.hits.is_some() {
                    // It would not be seen among what was searched for.
                    self.forget(n);
                }
                self.begin(n, if is_folder { Job::NewFolder { dir, name } } else { Job::NewFile { dir, name } }, Way::New, false);
            }
            Do::All => {
                self.rooms[n].pane.now_mut().marks.all();
                self.marked(n);
            }
            Do::Properties(v) => {
                if !v.is_empty() {
                    folder::properties(win, v);
                }
            }
            Do::Terminal(d) => {
                folder::terminal(&d);
            }
            Do::Explorer(d) => {
                // The bar would have it opened here again.
                win::call(win::Call::Leave);
                run("explorer.exe", &format!("\"{d}\""), false);
            }
            Do::More(d, v) => {
                let link = self.link.clone();
                self.hush();
                folder::menu(win, d, v, cursor(), win::held(VK_SHIFT), move |c| link.send(Msg::News(News::Menu(win, c))));
            }
            Do::Undo => {
                if let Some(j) = self.undo.pop() {
                    self.begin(n, j, Way::Undo, false);
                }
            }
            Do::Redo => {
                if let Some(j) = self.redo.pop() {
                    self.begin(n, j, Way::Redo, false);
                }
            }
            Do::Stop => self.rooms[n].pane.jobs.iter().for_each(|j| j.stop.store(true, Relaxed)),
            Do::Pin(f) => self.pin(n, &f, true),
            Do::Unpin(f) => self.pin(n, &f, false),
            Do::Color(paths, c) => self.change(move |s| {
                for p in paths {
                    let p = p.to_lowercase();
                    match &c {
                        Some(c) => s.colors.insert(p, c.clone()),
                        None => s.colors.remove(&p),
                    };
                }
            }),
            Do::Set(f) => self.change(move |s| f(s)),
            Do::File(f) => self.open_file(n, f),
            Do::Reveal(f) => {
                let Some(d) = files::parent(&f) else { return };
                if here == Place::Folder(d.clone()) {
                    self.forget(n);
                } else {
                    self.go(n, Place::Folder(d));
                }
                self.rooms[n].pane.now_mut().choose = vec![files::name(&f).to_string()];
            }
            Do::Yes => {
                let Some(a) = self.rooms[n].pane.ask.take() else { return };
                self.dirty(n, Part::Ask.bit());
                match a.then {
                    Then::Erase(files) => {
                        self.begin(n, Job::Delete { files, forever: true }, Way::New, false);
                    }
                    Then::Burn(ids) => {
                        self.begin(n, Job::Burn(ids), Way::New, false);
                    }
                    Then::EmptyBin => {
                        let link = self.link.clone();
                        thread("bin", move || {
                            folder::empty_bin(win);
                            link.send(Msg::News(News::Emptied));
                        });
                    }
                    Then::Leave => {
                        // Questions about files need a window to belong to, so it only goes out of sight.
                        self.keep_place(n);
                        self.close_pop();
                        self.rooms[n].small = true;
                        self.rooms[n].leaving = true;
                        win::visible(win, false);
                    }
                }
            }
            Do::No => {
                self.rooms[n].pane.ask = None;
                self.dirty(n, Part::Ask.bit());
            }
        }
    }

    // Going somewhere.

    /// Remember how a place looked, for coming back.
    fn leave(&mut self, n: usize) {
        let r = &mut self.rooms[n];
        let y = r.skin.sheet(Part::Body).map_or(0.0, |s| s.scroll);
        let t = r.pane.now_mut();
        t.scroll = y;
        if t.hits.is_none() {
            let one = t.one().map(|(_, e)| e.name.clone());
            t.kept.insert(t.here().key(), (y, one));
        }
    }
    pub fn go(&mut self, n: usize, p: Place) {
        let t = self.rooms[n].pane.now();
        if *t.here() == p {
            return if t.hits.is_some() { self.forget(n) } else { self.act(n, Do::Refresh) };
        }
        self.leave(n);
        // The folder it leads into is marked when somebody comes back.
        let into = p.path().filter(|f| files::parent(f).as_deref() == self.rooms[n].pane.now().dir()).map(|f| files::name(f).to_string());
        let t = self.rooms[n].pane.now_mut();
        if let (Some(i), Some(k)) = (into, t.kept.get_mut(&t.trail.here().key())) {
            k.1 = Some(i);
        }
        t.choose.clear();
        t.trail.go(p);
        self.arrive(n);
    }
    pub fn show_tab(&mut self, n: usize, i: usize) {
        if i == self.rooms[n].pane.tab || i >= self.rooms[n].pane.tabs.len() {
            return;
        }
        self.leave(n);
        self.rooms[n].pane.tab = i;
        self.tab_changed(n);
    }
    /// Another tab is in front.
    fn tab_changed(&mut self, n: usize) {
        self.enter(self.rooms[n].win);
        self.drop_field();
        let query = self.rooms[n].pane.now().query.clone();
        self.hall.st.drafts.insert(Field::Find, TextBox::new(&query));
        let y = self.rooms[n].pane.now().scroll;
        let (cx, r) = self.stage(n);
        let _ = r.skin.turn(&cx);
        self.over = None;
        self.dirty(n, Part::ALL);
        self.rooms[n].glide = true;
        self.settle();
        let (cx, r) = self.stage(n);
        let _ = r.skin.scroll(&cx, &r.pane, Part::Body, y, None);
        let _ = r.skin.appear(&cx);
    }
    fn close_tab(&mut self, n: usize, i: usize) {
        let p = &self.rooms[n].pane;
        if i >= p.tabs.len() {
            return;
        }
        if p.tabs.len() == 1 {
            return self.act(n, Do::Close);
        }
        let front = i == p.tab;
        self.stop_seeking(p.tabs[i].id);
        let p = &mut self.rooms[n].pane;
        p.tabs.remove(i);
        if p.tab > i || p.tab == p.tabs.len() {
            p.tab -= 1;
        }
        self.dirty(n, Part::Top.bit());
        self.rooms[n].glide = true;
        if front {
            self.tab_changed(n);
        }
    }
    /// End the search.
    fn forget(&mut self, n: usize) {
        let win = self.rooms[n].win;
        self.hall.st.drafts.remove(&Field::Find);
        self.drop_field();
        self.cancel(Tick::Seek(win));
        self.seek(win);
        self.dirty(n, Part::ALL);
    }

    // Opening.

    fn open_marked(&mut self, n: usize) {
        let t = self.rooms[n].pane.now();
        if *t.here() == Place::Bin {
            return;
        }
        let v: Vec<(String, bool)> = t.marks.iter().filter_map(|i| Some((t.real(i), t.rows().get(i)?.folder))).take(HEAP).collect();
        if let [(f, true)] = &v[..] {
            return self.go(n, Place::Folder(f.clone()));
        }
        let (dirs, rest): (Vec<_>, Vec<_>) = v.into_iter().partition(|x| x.1);
        rest.into_iter().for_each(|f| self.open_file(n, f.0));
        dirs.into_iter().for_each(|d| self.act(n, Do::InTab(Place::Folder(d.0))));
    }
    fn open_file(&mut self, n: usize, path: String) {
        let win = self.rooms[n].win;
        if !files::ext(&path).eq_ignore_ascii_case("lnk") {
            return folder::open(win, &path, None);
        }
        // Shortcuts to folders lead there in this window.
        let link = self.link.clone();
        thread("shortcut", move || match apps::link_target(&path).filter(|t| folder::is_dir(t)) {
            Some(d) => link.send(Msg::News(News::Goto(win, Place::Folder(d)))),
            None => folder::open(win, &path, None),
        });
    }
    /// An address has been written.
    pub fn lead_to(&mut self, n: usize) {
        let typed = self.hall.st.draft(Field::Address).trim().to_string();
        let win = self.rooms[n].win;
        let dir = self.rooms[n].pane.now().dir().map(str::to_string);
        self.drop_field();
        if typed.is_empty() {
            return;
        }
        if ["cmd", "powershell", "pwsh", "wt"].contains(&typed.to_lowercase().trim_end_matches(".exe")) {
            folder::terminal(&dir.unwrap_or_else(folder::profile));
            return;
        }
        // A disk that sleeps or a computer that is off takes a while to answer.
        let link = self.link.clone();
        thread("address", move || {
            let a = folder::resolve(&typed, dir.as_deref());
            link.send(Msg::News(News::Where(win, typed, a)));
        });
    }
    pub fn led(&mut self, win: isize, typed: String, a: Option<Address>) {
        let Some(n) = self.room(win) else { return };
        match a {
            Some(Address::Folder(d)) => self.go(n, Place::Folder(d)),
            Some(Address::File(f)) => self.open_file(n, f),
            Some(Address::Other(a)) => folder::open(win, &a, None),
            None => self.say(n, tr("There is nothing at {}").replace("{}", &typed), true, None),
        }
    }

    // Changing files.

    pub fn say(&mut self, n: usize, text: String, bad: bool, act: Option<(String, Do)>) {
        let ms = if act.is_some() || bad { 7000 } else { 2200 };
        self.rooms[n].pane.said = Some(Said { text, bad, act });
        self.later(Tick::Said(self.rooms[n].win), ms);
        self.dirty(n, Part::Isle.bit());
    }
    fn ask(&mut self, n: usize, title: &str, text: &str, yes: &str, bad: bool, then: Then) {
        self.hush();
        self.rooms[n].pane.ask = Some(Ask { title: title.into(), text: text.into(), yes: yes.into(), bad, then });
        self.over = None;
        self.dirty(n, Part::Ask.bit());
    }
    /// Start doing something to files. Returns the number of the job.
    pub fn begin(&mut self, n: usize, job: Job, way: Way, cut: bool) -> u64 {
        let id = self.id();
        let win = self.rooms[n].win;
        let stop = Arc::new(AtomicBool::new(false));
        self.rooms[n].pane.jobs.push(Working { id, text: text(&job, way), done: 0.0, since: Instant::now(), stop: stop.clone() });
        self.jobs.insert(id, Origin { win, way, job: job.clone(), cut });
        self.counts();
        self.after(Tick::Patience(win), super::view::PATIENCE.as_millis() as u64 + 20);
        let (steps, end) = (self.link.clone(), self.link.clone());
        // Windows counts in very small steps.
        let last = Cell::new((Instant::now(), 0.0f32));
        let step = move |done: f32| {
            let (then, was) = last.get();
            if then.elapsed() > Duration::from_millis(80) && (done - was).abs() >= 0.005 {
                last.set((Instant::now(), done));
                steps.send(Msg::News(News::Step(id, done)));
            }
        };
        folder::start(job, Manner::Asking(win), stop, step, move |r| end.send(Msg::News(News::Done(id, r))));
        id
    }
    pub fn progress(&mut self, id: u64, done: f32) {
        let Some(n) = self.jobs.get(&id).and_then(|o| self.room(o.win)) else { return };
        if let Some(j) = self.rooms[n].pane.jobs.iter_mut().find(|j| j.id == id) {
            j.done = done;
            self.dirty(n, Part::Isle.bit());
        }
    }
    pub fn finished(&mut self, id: u64, r: Report) {
        let Some(o) = self.jobs.remove(&id) else { return };
        if let Some(back) = r.back.clone() {
            match o.way {
                Way::New => {
                    self.undo.push(back);
                    self.redo.clear();
                }
                Way::Redo => self.undo.push(back),
                Way::Undo => self.redo.push(back),
            }
            // Nobody remembers more than that.
            let extra = self.undo.len().saturating_sub(60);
            self.undo.drain(..extra);
        }
        self.counts();
        if o.cut && !r.stopped && r.error.is_none() {
            clipboard::clear(self.host);
        }
        if let Some(n) = self.room(o.win) {
            self.rooms[n].pane.jobs.retain(|j| j.id != id);
            self.dirty(n, Part::Isle.bit());
            self.outcome(n, &o, &r);
            if self.rooms[n].leaving && self.rooms[n].pane.jobs.is_empty() {
                self.close(n);
            }
        }
        // What is watched would be read again anyway, but the recycle bin and some disks in the network are not.
        self.touch(&places(&o.job));
    }
    /// Show what has become of it.
    fn outcome(&mut self, n: usize, o: &Origin, r: &Report) {
        if let Some(e) = &r.error {
            return self.say(n, e.clone(), true, None);
        }
        let undo = || r.back.is_some().then(|| (tr("Undo").to_string(), Do::Undo));
        let dir = self.rooms[n].pane.now().dir().map(str::to_string);
        let to = r.made.first().and_then(|f| files::parent(f));
        if dir.is_some() && to.as_deref().zip(dir.as_deref()).is_some_and(|(a, b)| files::same(a, b)) {
            let names: Vec<String> = r.made.iter().map(|f| files::name(f).to_string()).collect();
            if matches!(o.job, Job::NewFolder { .. } | Job::NewFile { .. }) && o.way == Way::New {
                self.rooms[n].christen = names.into_iter().next();
            } else {
                self.rooms[n].pane.now_mut().choose = names;
            }
        } else if let (Some(to), Job::Copy { .. } | Job::Move { .. } | Job::Link { .. }) = (&to, &o.job) {
            // It went somewhere that cannot be seen here.
            let s = if matches!(o.job, Job::Move { .. }) { tr("Moved to {}") } else { tr("Copied to {}") };
            return self.say(n, s.replace("{}", &self.hall.folder_name(to)), false, undo());
        }
        if let (Job::Delete { forever: false, .. }, Way::New) = (&o.job, o.way) {
            // Without a way back it was too large for the bin, and Windows has asked about it.
            if r.back.is_some() {
                self.say(n, tr("Moved to the recycle bin").into(), false, undo());
            }
        }
    }
    fn counts(&mut self) {
        (self.hall.undo, self.hall.redo) = (self.undo.len(), self.redo.len());
    }
    /// Copy, move or link files to a folder.
    pub fn put(&mut self, n: usize, v: Vec<String>, to: String, d: Deed, cut: bool) -> u64 {
        let job = match d {
            Deed::Copy => Job::Copy { files: v, to },
            Deed::Move => Job::Move { files: v, to },
            Deed::Link => Job::Link { files: v, to },
        };
        self.begin(n, job, Way::New, cut)
    }
    /// Into the recycle bin.
    pub fn throw(&mut self, n: usize, files: Vec<String>) -> u64 {
        self.begin(n, Job::Delete { files, forever: false }, Way::New, false)
    }
    fn paste(&mut self, n: usize, to: String) {
        match clipboard::read_files(self.host) {
            Some((v, cut)) => {
                // Cut and pasted where it was: nothing to do.
                if !cut || v.iter().any(|f| files::parent(f).is_none_or(|p| !files::same(&p, &to))) {
                    self.put(n, v, to, if cut { Deed::Move } else { Deed::Copy }, cut);
                }
            }
            None if clipboard::has_files().1 => folder::paste(self.rooms[n].win, &to),
            None => {}
        }
    }

    // Names.

    /// Let the name of a file be written.
    pub fn rename(&mut self, n: usize, i: usize) {
        self.enter(self.rooms[n].win);
        self.end_writing();
        let whole = self.hall.set.extensions;
        let t = self.rooms[n].pane.now_mut();
        let Some(e) = t.rows().get(i).cloned() else { return };
        t.marks.only(i);
        let end = if e.folder { e.name.len() } else { files::stem(&e.name) };
        // Usually everything but the extension is to be another.
        let mut b = TextBox::new(if whole || e.folder { &e.name } else { &e.name[..end] });
        (b.anchor, b.caret) = (0, e.name[..end].chars().count());
        self.hall.st.drafts.insert(Field::Rename, b);
        self.hall.st.field = Some(Field::Rename);
        self.rooms[n].pane.rename = Some(i);
        self.over = None;
        self.marked(n);
        self.settle();
        self.reveal(n, i);
    }
    /// The name has been written. `stay`: if it cannot be used, it can still be changed.
    pub fn name_it(&mut self, stay: bool) {
        let Some(n) = self.here() else { return };
        let mut name = self.hall.st.draft(Field::Rename).trim().to_string();
        let t = self.rooms[n].pane.now();
        let Some((e, file)) = self.rooms[n].pane.rename.and_then(|i| Some((t.rows().get(i)?, t.real(i)))) else { return self.drop_field() };
        if !self.hall.set.extensions && !e.folder {
            name.push_str(&e.name[files::stem(&e.name)..]);
        }
        let taken = !files::same(&e.name, &name)
            && match &t.hits {
                None => t.all.iter().any(|x| files::same(&x.name, &name)),
                Some(_) => files::parent(&file).is_some_and(|d| folder::exists(&files::join(&d, &name))),
            };
        let why = match files::wrong(&name) {
            // Nothing was written, or the same: the old one stays.
            Some(Wrong::Empty) => return self.drop_field(),
            None if name == e.name => return self.drop_field(),
            None if taken => tr("There is something called {} already").replace("{}", &what(std::slice::from_ref(&name))),
            None => {
                self.drop_field();
                self.begin(n, Job::Rename { file, name }, Way::New, false);
                return;
            }
            Some(Wrong::Sign(c)) => tr("A name cannot have {} in it").replace("{}", &c.to_string()),
            Some(Wrong::Reserved) => tr("Windows keeps this name for itself").into(),
            Some(Wrong::End) => tr("A name cannot end with a dot").into(),
            Some(Wrong::Long) => tr("This name is too long").into(),
        };
        if !stay {
            self.drop_field();
        }
        self.say(n, why, true, None);
    }

    // How things look.

    /// Pin a folder, or take it off the side; in Windows, so that it is the same everywhere.
    pub fn pin(&mut self, n: usize, f: &str, on: bool) {
        if self.hall.pin(f).is_some() != on {
            let link = self.link.clone();
            folder::pin(self.rooms[n].win, f, on, move |v| link.send(Msg::News(News::Pins(v))));
        }
    }
    /// Change the settings, and everything that follows from them.
    pub fn change(&mut self, f: impl FnOnce(&mut Settings)) {
        let old = self.hall.set.clone();
        // What is at the top now stays there when files become larger or smaller.
        let tops: Vec<Option<(usize, f32)>> = (0..self.rooms.len())
            .map(|n| {
                let y = self.rooms[n].skin.sheet(Part::Body)?.scroll;
                let flow = self.scene(n).flow();
                let i = flow.index(flow.at.0 + 1.0, y.max(flow.at.1)).filter(|_| y > 0.0)?;
                Some((i, (y - flow.cell(i).y) / flow.cell.1))
            })
            .collect();
        f(&mut self.hall.set);
        self.hall.set.repair();
        let new = self.hall.set.clone();
        if new == old {
            return;
        }
        self.after(Tick::Save, 600);
        let sizes = |s: &Settings| (s.view, s.icon, s.density, s.layout, s.sidebar);
        if sizes(&new) != sizes(&old) {
            for (n, top) in tops.into_iter().enumerate() {
                let Some((i, part)) = top else { continue };
                let flow = self.scene(n).flow();
                if let Some(s) = self.rooms[n].skin.sheet_mut(Part::Body).filter(|_| i < flow.n) {
                    s.scroll = (flow.cell(i).y + part * flow.cell.1).max(0.0);
                }
            }
        }
        let orders = |s: &Settings| (s.order, s.folders_first, s.orders.clone());
        if orders(&new) != orders(&old) {
            (0..self.rooms.len()).for_each(|n| self.sort(n));
        }
        if new.hidden != old.hidden {
            for n in 0..self.rooms.len() {
                (0..self.rooms[n].pane.tabs.len()).for_each(|t| self.read(n, t));
            }
        }
        if (new.ground, new.clear, new.round, new.layout) != (old.ground, old.clear, old.round, old.layout) {
            self.restyle();
        }
        let moves = new.sidebar != old.sidebar || new.layout == Layout::Panel && new.view != old.view && new.view == View::Grid;
        for r in &mut self.rooms {
            (r.dirty, r.glide) = (Part::ALL, r.glide || moves);
        }
    }
}
