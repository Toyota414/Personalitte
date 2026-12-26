//! What is in a window of the file manager. These functions only read and draw, and say what can be clicked.
use super::pane::*;
use super::plan::Plan;
use super::{Bill, Do, Knob};
use crate::state::{Act, Field, Slide, State};
use crate::ui::{bytes, g, Role, Ui};
use smooth_compose::painter::Shared;
use smooth_core::color::{rgb, Color};
use smooth_core::date::{minutes, Date};
use smooth_core::files::{self, Density, Entry, Flow, Ground, Layout, Place, Settings, SortBy, View};
use smooth_core::i18n::{plural, short_date, tr};
use smooth_core::{rect, Rect};
use smooth_platform::folder::{self, DiskKind, Trouble};
use smooth_platform::util::to_local;
use std::time::Duration;

/// The colour folders have in Windows.
pub const YELLOW: Color = rgb(0xf7bd3f);
/// Colours to choose from for folders. `""`: as in Windows.
pub const COLORS: [&str; 10] = ["", "accent", "#e5534b", "#f08a3c", "#4cc38a", "#38b6c8", "#8e7cf0", "#e86aa6", "#9aa0aa", "#e9e9ee"];
/// Room under the last file, so that the island at the bottom hides none.
const FOOT: f32 = 66.0;
/// Something that takes longer than this says that it is still at it.
pub const PATIENCE: Duration = Duration::from_millis(300);

pub fn act(d: Do) -> Act {
    Act::Files(d)
}
/// Changes one of the settings.
fn set(f: impl Fn(&mut Settings) + 'static) -> Act {
    act(Do::Set(std::rc::Rc::new(f)))
}
/// The mark on a folder everybody has.
pub fn sign(s: folder::Spot) -> char {
    match s {
        folder::Spot::Desktop => g::SCREEN,
        folder::Spot::Downloads => g::DOWNLOAD,
        folder::Spot::Documents => g::FILE,
        folder::Spot::Pictures => g::PICTURE,
        folder::Spot::Music => g::MUSIC,
        folder::Spot::Videos => g::VIDEO,
        folder::Spot::Cloud => g::CLOUD,
    }
}
fn disk_sign(k: DiskKind) -> char {
    match k {
        DiskKind::Fixed => g::DISK,
        DiskKind::Removable => g::STICK,
        DiskKind::Network => g::SHARE,
        DiskKind::Disc => g::DISC,
    }
}
pub fn sort_name(s: SortBy) -> &'static str {
    match s {
        SortBy::Name => tr("Name"),
        SortBy::Modified => tr("Modified"),
        SortBy::Kind => tr("Type"),
        SortBy::Size => tr("Size"),
    }
}
/// `Today, 14:32`, or the day.
fn when(st: &State, utc: i64) -> String {
    if utc <= 0 {
        return String::new();
    }
    let t = to_local(utc);
    let day = Date::of(t);
    let word = match st.today().days() - day.days() {
        0 => tr("Today").to_string(),
        1 => tr("Yesterday").to_string(),
        _ => short_date(day),
    };
    format!("{word}, {}", st.clock(minutes(t)))
}
/// As much of the end of a path as there is room for: it says more than the beginning.
fn ending(sh: &Shared, path: &str, size: f32, w: f32) -> String {
    let fits = |s: &str| sh.measure(s, size, 400, None).0 <= w;
    if fits(path) {
        return path.into();
    }
    let short = path.match_indices('\\').map(|(i, _)| format!("…{}", &path[i..])).find(|s| fits(s));
    short.unwrap_or_else(|| files::name(path).into())
}
/// A name in at most two lines of this width. What does not fit goes from the middle: names differ at both ends.
fn broken(sh: &Shared, name: &str, size: f32, w: f32) -> (String, Option<String>) {
    let fits = |s: &str| sh.measure(s, size, 400, None).0 <= w;
    if fits(name) {
        return (name.into(), None);
    }
    let v: Vec<char> = name.chars().collect();
    let text = |v: &[char]| v.iter().collect::<String>();
    let mut n = sh.char_at(name, size, 400, w).clamp(1, v.len());
    while n > 1 && !fits(&text(&v[..n])) {
        n -= 1;
    }
    // Rather between two words, if that does not leave the first line nearly empty. A name goes on from its extension.
    let after = |signs: &[char]| (n * 35 / 100..n).rev().find(|i| signs.contains(&v[*i])).map(|i| i + 1);
    let cut = after(&[' ']).or_else(|| after(&['-', '_', ')', '.'])).unwrap_or(n);
    let first = text(&v[..cut]).trim_end().to_string();
    let rest = text(&v[cut..]);
    if fits(&rest) {
        return (first, Some(rest));
    }
    let tail = |from: usize| format!("…{}", text(&v[from..]));
    let (mut lo, mut hi) = (cut, v.len());
    while lo < hi {
        let mid = (lo + hi) / 2;
        if fits(&tail(mid)) {
            hi = mid;
        } else {
            lo = mid + 1;
        }
    }
    (first, Some(tail(lo)))
}
/// Pictures are loaded in these sizes only, so that a slider does not load all of them again and again.
fn step(px: f32) -> i32 {
    [16, 20, 24, 32, 40, 48, 64, 80, 96, 128, 160, 192, 256].into_iter().find(|s| *s as f32 >= px - 0.5).unwrap_or(384)
}
/// The round mark on whatever is chosen.
fn check(ui: &Ui, x: f32, y: f32, r: f32) {
    ui.p.circle(x, y, r, ui.c.accent);
    ui.p.icon(g::CHECK, rect(x - r, y - r, r * 2.0, r * 2.0), r * 1.1, ui.c.on_accent);
}

/// A column of the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Col {
    Name,
    Modified,
    Kind,
    Size,
}
impl Col {
    fn sort(self) -> SortBy {
        match self {
            Col::Name => SortBy::Name,
            Col::Modified => SortBy::Modified,
            Col::Kind => SortBy::Kind,
            Col::Size => SortBy::Size,
        }
    }
}

/// What the island at the bottom is about.
pub enum Talk<'a> {
    Work(&'a Working),
    Said(&'a Said),
    Marks,
    Bin,
}

#[derive(Clone, Copy)]
pub struct Scene<'a> {
    pub hall: &'a Hall,
    pub pane: &'a Pane,
    pub plan: &'a Plan,
}

impl<'a> Scene<'a> {
    fn q(&self, r: f32) -> f32 {
        r * self.hall.set.round
    }
    fn glyph(&self, p: &Place) -> char {
        match p {
            Place::Home => g::HOME,
            Place::Bin => g::DELETE,
            Place::Folder(f) => match (self.hall.known(f), self.hall.disk(f)) {
                (Some(k), _) => sign(k.spot),
                (_, Some(d)) => disk_sign(d.kind),
                _ => g::FOLDER,
            },
        }
    }
    /// The colour of a folder.
    pub fn color(&self, ui: &Ui, path: &str) -> Color {
        color(ui.c.accent, self.hall.set.color_of(path))
    }

    // On top.

    pub fn top(&self, ui: &mut Ui) {
        let (c, p) = (ui.c, self.plan);
        if self.hall.set.layout == Layout::Panel {
            for r in [Some(p.nav), p.crumbs, Some(p.seek), Some(p.tools), Some(p.control)].into_iter().flatten() {
                ui.p.fill(r, self.q(r.h / 2.0), c.card);
            }
        }
        if let Some(r) = p.tabs {
            self.tabs(ui, r);
        }
        let t = self.pane.now();
        let up = *t.here() != Place::Home;
        let mut v = vec![(g::BACK, tr("Back"), t.trail.can(-1), Do::Turn(-1)), (g::FORWARD, tr("Forward"), t.trail.can(1), Do::Turn(1)), (g::ABOVE, tr("One folder up"), up, Do::Up)];
        if p.tight {
            v.remove(1);
        }
        self.buttons(ui, p.nav, 14.0, &v);
        if let Some(r) = p.crumbs {
            self.crumbs(ui, r);
        }
        self.seek(ui, p.seek);
        let set = &self.hall.set;
        let list = self.listed();
        let files = *t.here() != Place::Home;
        let mut v = vec![
            (if list { g::GRID } else { g::LIST }, if list { tr("Show as a grid") } else { tr("Show as a list") }, files, Do::View(if set.view == View::List { View::Grid } else { View::List })),
            (g::SORT, tr("View and order"), files || p.tight, Do::Menu(Bill::View)),
            (g::ADD, tr("New"), true, Do::Menu(Bill::New)),
            (g::BRUSH, tr("Customise"), true, Do::Tune),
        ];
        if p.tight {
            // Both of these are in the menu as well.
            v.retain(|b| matches!(b.3, Do::Menu(_)));
        }
        self.buttons(ui, p.tools, 15.0, &v);
        if self.pane.tune && !p.tight {
            let r = p.tools.inset(3.0, 3.0).columns(4, 0.0)[3];
            ui.p.icon(g::BRUSH, r, 15.0, c.accent);
        }
        let full = if self.pane.full { (g::NORMAL, tr("Restore")) } else { (g::MAXIMIZE, tr("Maximise")) };
        self.buttons(ui, p.control, 10.0, &[(g::MINIMIZE, tr("Minimise"), true, Do::Minimize), (full.0, full.1, true, Do::Maximize), (g::SHUT, tr("Close"), true, Do::Close)]);
    }
    fn buttons(&self, ui: &mut Ui, r: Rect, size: f32, v: &[(char, &str, bool, Do)]) {
        for ((glyph, label, on, d), cell) in v.iter().zip(r.inset(3.0, 3.0).columns(v.len(), 0.0)) {
            ui.p.icon(*glyph, cell, size, if *on { ui.c.text.alpha(0.86) } else { ui.c.faint.alpha(0.2) });
            if *on {
                let q = self.q(cell.h / 2.0);
                ui.spot(cell, label, q, act(d.clone())).tip = Some(label.to_string());
            }
        }
    }
    fn tabs(&self, ui: &mut Ui, r: Rect) {
        let c = ui.c;
        let mut a = if self.hall.set.layout == Layout::Panel { r } else { r.inset(3.0, 3.0) };
        let n = self.pane.tabs.len();
        let add = a.cut_right(a.h);
        a.cut_right(4.0);
        let w = ((a.w - 4.0 * (n - 1) as f32) / n as f32).min(210.0);
        for (i, t) in self.pane.tabs.iter().enumerate() {
            let r = a.cut_left(w);
            a.cut_left(4.0);
            let on = i == self.pane.tab;
            let q = self.q(r.h / 2.0);
            if on {
                ui.p.fill(r, q, c.track);
            }
            let title = self.hall.title(t.here());
            ui.spot(r, &title, q, act(Do::Tab(i))).role = Role::Radio(on);
            if let Some(s) = ui.out.spots.last_mut() {
                s.alt = act(Do::Menu(Bill::Tab(i)));
            }
            let mut b = r.inset(11.0, 0.0);
            if w > 84.0 {
                let x = b.cut_right(20.0);
                ui.p.icon(g::SHUT, x, 8.0, if on { c.dim } else { c.faint });
                ui.spot(x.center(22.0, 22.0), tr("Close the tab"), 11.0, act(Do::CloseTab(i)));
            }
            ui.p.icon(self.glyph(t.here()), b.cut_left(16.0), 13.0, if on { c.accent } else { c.dim });
            b.cut_left(8.0);
            ui.text(&title, b, 12.5, if on { 600 } else { 400 }, if on { c.text } else { c.dim });
        }
        ui.p.icon(g::ADD, add, 12.0, c.dim);
        ui.spot(add, tr("New tab"), self.q(add.h / 2.0), act(Do::InTab(Place::Home))).tip = Some(tr("New tab").into());
    }
    /// The steps to where we are, from the nearest folder that has a name of its own.
    fn way(&self) -> Vec<(String, Place)> {
        let h = self.hall;
        match self.pane.now().here() {
            Place::Folder(f) => {
                let v = files::crumbs(f);
                let from = v.iter().rposition(|s| h.known(&s.1).is_some() || h.disk(&s.1).is_some()).unwrap_or(0);
                v[from..].iter().map(|s| (h.folder_name(&s.1), Place::Folder(s.1.clone()))).collect()
            }
            p => vec![(h.title(p), p.clone())],
        }
    }
    fn crumbs(&self, ui: &mut Ui, r: Rect) {
        let c = ui.c;
        if self.pane.address {
            let s = ui.spot(r, tr("Address"), 0.0, Act::Field(Field::Address));
            (s.role, s.glow) = (Role::Field, None);
            ui.edit(r.inset(18.0, 0.0), Field::Address, tr("Where to?"), 13.0);
            return;
        }
        // Wherever there is no step, a click lets the address be written.
        ui.spot(r, tr("Write the address"), 0.0, act(Do::Address)).glow = None;
        let way = self.way();
        let mut a = r.inset(5.0, 5.0);
        let q = self.q(a.h / 2.0);
        const NEXT: f32 = 14.0;
        let wide = |s: &str, last: bool| ui.p.measure(s, 13.0, if last { 600 } else { 400 }) + 20.0;
        let n = way.len();
        let widths: Vec<f32> = way.iter().enumerate().map(|(i, s)| wide(&s.0, i + 1 == n).min(220.0)).collect();
        // The first steps give way to the last ones.
        let room = a.w - 28.0;
        let mut from = 0;
        while from + 1 < n && widths[from..].iter().sum::<f32>() + NEXT * (n - from - 1) as f32 + if from > 0 { 24.0 + NEXT } else { 0.0 } > room {
            from += 1;
        }
        let icon = a.cut_left(28.0);
        ui.p.icon(self.glyph(&way[from].1), icon, 14.0, c.accent);
        if from > 0 {
            let r = a.cut_left(24.0);
            ui.center("…", r, 13.0, 600, c.dim);
            ui.spot(r, &way[from - 1].0, q, act(Do::Go(way[from - 1].1.clone())));
            ui.p.icon(g::RIGHT, a.cut_left(NEXT), 8.0, c.faint);
        }
        for i in from..n {
            let last = i + 1 == n;
            let r = a.cut_left(widths[i].min(a.w));
            if r.w < 16.0 {
                break;
            }
            ui.text(&way[i].0, r.inset(10.0, 0.0), 13.0, if last { 600 } else { 400 }, if last { c.text } else { c.dim });
            if last {
                // It leads nowhere, but things can be dropped on it, and it has a menu.
                ui.spot(r, &way[i].0, q, act(Do::Address)).alt = act(Do::Menu(Bill::Place(way[i].1.clone())));
            } else {
                ui.spot(r, &way[i].0, q, act(Do::Go(way[i].1.clone()))).alt = act(Do::Menu(Bill::Place(way[i].1.clone())));
                ui.p.icon(g::RIGHT, a.cut_left(NEXT), 8.0, c.faint);
            }
        }
    }
    fn seek(&self, ui: &mut Ui, r: Rect) {
        let c = ui.c;
        let t = self.pane.now();
        if r.w < 60.0 {
            ui.p.icon(g::SEARCH, r, 14.0, c.text.alpha(0.86));
            ui.spot(r.inset(3.0, 3.0), tr("Search"), self.q(18.0), Act::Field(Field::Find)).tip = Some(tr("Search").into());
            return;
        }
        let s = ui.spot(r, tr("Search"), 0.0, Act::Field(Field::Find));
        (s.role, s.glow) = (Role::Field, None);
        let mut a = r.inset(14.0, 0.0);
        ui.p.icon(g::SEARCH, a.cut_left(16.0), 14.0, if t.query.is_empty() { c.dim } else { c.accent });
        a.cut_left(9.0);
        if !ui.st.draft(Field::Find).is_empty() {
            let x = a.cut_right(20.0);
            ui.p.icon(g::SHUT, x, 9.0, c.dim);
            ui.spot(x.center(26.0, 26.0), tr("Stop searching"), 13.0, act(Do::Forget));
            a.cut_right(4.0);
        }
        ui.edit(a, Field::Find, tr("Search"), 13.0);
    }

    // On the side.

    pub fn side(&self, ui: &mut Ui) -> f32 {
        let h = self.hall;
        let w = ui.p.size.0;
        let mut a = rect(8.0, 8.0, w - 16.0, 1e5);
        self.place(ui, a.cut_top(34.0), tr("Home"), Place::Home);
        let pins = h.pins();
        self.title(ui, a.cut_top(34.0), tr("Pinned"));
        for f in &pins {
            self.place(ui, a.cut_top(34.0), &f.name, Place::Folder(f.path.clone()));
        }
        // Explorer shows it apart from the others, too.
        if let Some(k) = h.known.iter().find(|k| k.spot == folder::Spot::Cloud && !pins.iter().any(|p| files::same(&p.path, &k.path))) {
            self.place(ui, a.cut_top(34.0), &k.name, Place::Folder(k.path.clone()));
        }
        if !h.disks.is_empty() {
            self.title(ui, a.cut_top(34.0), tr("Disks"));
            for d in &h.disks {
                let r = a.cut_top(46.0);
                self.place(ui, rect(r.x, r.y, r.w, 42.0), &disk_name(d), Place::Folder(d.path.clone()));
            }
        }
        a.cut_top(6.0);
        self.place(ui, a.cut_top(34.0), tr("Recycle bin"), Place::Bin);
        a.y + 8.0
    }
    fn title(&self, ui: &Ui, r: Rect, s: &str) {
        ui.text(s, rect(r.x + 10.0, r.y + 8.0, r.w - 10.0, r.h - 8.0), 12.0, 600, ui.c.dim);
    }
    fn place(&self, ui: &mut Ui, r: Rect, name: &str, p: Place) {
        let (c, h) = (ui.c, self.hall);
        let r = r.inset(0.0, 1.0);
        let q = self.q(11.0);
        let on = *self.pane.now().here() == p || matches!((self.pane.now().dir(), p.path()), (Some(a), Some(b)) if files::same(a, b));
        if on {
            ui.p.fill(r, q, c.track);
        }
        let s = ui.spot(r, name, q, act(Do::Go(p.clone())));
        s.role = Role::Radio(on);
        s.alt = act(Do::Menu(Bill::Place(p.clone())));
        let mut a = r.inset(10.0, 0.0);
        let own = p.path().and_then(|f| self.hall.set.colors.get(&f.to_lowercase()));
        let tint = match own {
            Some(o) => color(c.accent, o),
            None if on => c.accent,
            None => c.dim,
        };
        let icon = a.cut_left(18.0);
        let pic = p.path().filter(|f| h.pin(f).is_some_and(|p| p.own) && h.known(f).is_none()).and_then(|f| h.pics.own(f, step(18.0 * ui.p.scale)));
        match pic {
            Some(b) => ui.p.image_fit(&b, icon.center(18.0, 18.0), 1.0),
            None => ui.p.icon(self.glyph(&p), icon, 15.0, tint),
        }
        a.cut_left(10.0);
        let weight = if on { 600 } else { 400 };
        match p.path().and_then(|f| self.hall.disk(f)).filter(|d| d.total > 0) {
            Some(d) => {
                ui.text(name, rect(a.x, r.y + 5.0, a.w, 18.0), 13.0, weight, c.text);
                self.gauge(ui, rect(a.x, r.bottom() - 11.0, a.w, 4.0), d);
            }
            None => ui.text(name, a, 13.0, weight, if on { c.text } else { c.text.alpha(0.9) }),
        }
    }
    /// How full a disk is.
    fn gauge(&self, ui: &Ui, r: Rect, d: &folder::Disk) {
        let used = 1.0 - d.free as f32 / d.total as f32;
        ui.p.fill(r, r.h / 2.0, ui.c.track);
        ui.p.fill(rect(r.x, r.y, (r.w * used).max(r.h), r.h), r.h / 2.0, if used > 0.92 { ui.c.bad } else { ui.c.accent });
    }

    // The files.

    /// Whether they are shown in lines.
    pub fn listed(&self) -> bool {
        self.hall.set.view == View::List || self.pane.now().hits.is_some()
    }
    pub fn flow(&self) -> Flow {
        let set = &self.hall.set;
        let t = self.pane.now();
        let (n, w) = (t.rows().len(), self.plan.body.w);
        if self.listed() {
            // What was searched for also says where it is.
            let row = if t.hits.is_some() { set.row().max(48.0) } else { set.row() };
            return Flow::list(n, w, row, 2.0, 2.0, FOOT);
        }
        let (side, air) = match set.density {
            Density::Compact => (24.0, 0.0),
            Density::Normal => (42.0, 6.0),
            Density::Roomy => (64.0, 18.0),
        };
        Flow::grid(n, w, ((set.icon + side).max(92.0), set.icon + 62.0 + air), 4.0, FOOT)
    }
    /// What lights up under the pointer for a file, and its corners.
    pub fn under(&self, f: &Flow, i: usize) -> (Rect, f32) {
        if self.listed() {
            (f.cell(i).inset(0.0, 1.0), self.q(11.0))
        } else {
            (f.cell(i).inset(3.0, 3.0), self.q(14.0))
        }
    }
    /// What more there is to say about a file: what does not fit in a grid.
    pub fn about(&self, i: usize) -> Option<String> {
        let t = self.pane.now();
        let e = t.rows().get(i)?;
        if self.listed() {
            return None;
        }
        let mut s = e.name.clone();
        let what = if e.folder { tr("Folder").to_string() } else { format!("{} · {}", self.kind(e), bytes(e.size)) };
        for more in [what, when(&self.hall.st, e.modified)] {
            if !more.is_empty() {
                s = format!("{s}\n{more}");
            }
        }
        Some(s)
    }
    /// Where the columns of the list are, for lines of this width.
    pub fn columns(&self, w: f32) -> Vec<(Col, Rect)> {
        let [date, kind, size] = self.hall.set.columns;
        let mut v = vec![(Col::Modified, date), (Col::Kind, kind), (Col::Size, size)];
        const CHECK: f32 = 30.0;
        // The least important one goes first where there is no room for all.
        for gone in [Col::Kind, Col::Modified, Col::Size] {
            if w - v.iter().map(|c| c.1).sum::<f32>() - CHECK < 230.0 {
                v.retain(|c| c.0 != gone);
            }
        }
        let mut x = w - CHECK - v.iter().map(|c| c.1).sum::<f32>();
        let mut out = vec![(Col::Name, rect(0.0, 0.0, x, 1.0))];
        for (c, w) in v {
            out.push((c, rect(x, 0.0, w, 1.0)));
            x += w;
        }
        out
    }
    /// The titles above a list.
    pub fn head(&self, ui: &mut Ui) {
        let c = ui.c;
        let a = ui.p.area();
        let now = self.hall.set.sorting(self.pane.now().here());
        let icon = self.small() + 13.0;
        for (col, r) in self.columns(a.w - 4.0) {
            let r = rect(r.x + 2.0 + if col == Col::Name { icon } else { 0.0 }, a.y, r.w - if col == Col::Name { icon } else { 0.0 }, a.h);
            let on = now.by == col.sort();
            let name = if col == Col::Kind && *self.pane.now().here() == Place::Bin { tr("Was in") } else { sort_name(col.sort()) };
            let mut b = r.inset(8.0, 0.0);
            let w = ui.p.measure(name, 12.0, 600).min(b.w);
            let ink = if on { c.text } else { c.dim };
            if col == Col::Size {
                // Right-aligned, like the numbers below it.
                ui.right(name, b, 12.0, 600, ink);
                b.x = b.right() - w - 18.0;
                if on {
                    ui.p.icon(if now.descending { g::DESCENDING } else { g::ASCENDING }, b.cut_left(14.0), 8.0, c.accent);
                }
            } else {
                ui.text(name, b, 12.0, 600, ink);
                if on {
                    b.cut_left(w + 4.0);
                    ui.p.icon(if now.descending { g::DESCENDING } else { g::ASCENDING }, b.cut_left(14.0), 8.0, c.accent);
                }
            }
            ui.spot(r.inset(1.0, 1.0), name, self.q(9.0), act(Do::Sort(now.click(col.sort())))).role = Role::Radio(on);
        }
    }
    /// Size of the pictures in the list.
    fn small(&self) -> f32 {
        match self.hall.set.density {
            Density::Compact => 18.0,
            Density::Normal => 22.0,
            Density::Roomy => 30.0,
        }
    }

    /// Everything that scrolls in the middle; `seen` is the part that is being painted. Returns how high all of it is.
    pub fn body(&self, ui: &mut Ui, seen: Rect) -> f32 {
        let t = self.pane.now();
        if *t.here() == Place::Home && t.hits.is_none() && !t.seeking {
            return self.home(ui);
        }
        let high = self.plan.body.h;
        if let (Stage::Failed(e), None) = (&t.stage, &t.hits) {
            let (title, sub) = match e {
                Trouble::Gone => (tr("This folder is not there any more"), tr("It was moved, renamed or deleted")),
                Trouble::Denied => (tr("Windows does not let you in here"), tr("This folder needs other rights")),
                Trouble::Other(s) => (tr("This folder cannot be opened"), s.as_str()),
            };
            ui.empty(rect(0.0, 0.0, ui.p.size.0, high), g::WARNING, title, sub);
            return high;
        }
        let rows = t.rows();
        if rows.is_empty() {
            let r = rect(0.0, 0.0, ui.p.size.0, high);
            match (&t.stage, t.hits.is_some()) {
                (_, true) if t.seeking => ui.empty(r, g::SEARCH, tr("Searching…"), &t.query),
                (_, true) => ui.empty(r, g::SEARCH, tr("Nothing found"), &t.query),
                // It is about to be there: nothing is better than a word that flashes up.
                (Stage::Reading(since), _) if since.elapsed() < PATIENCE => {}
                (Stage::Reading(_), _) => ui.empty(r, g::REFRESH, tr("One moment…"), ""),
                _ if *t.here() == Place::Bin => ui.empty(r, g::DELETE, tr("The recycle bin is empty"), ""),
                _ => ui.empty(r, g::FOLDER, tr("This folder is empty"), tr("Drop files here, or paste them with Ctrl+V")),
            }
            return high;
        }
        let f = self.flow();
        let listed = self.listed();
        for i in f.between(seen.y, seen.bottom()) {
            if listed {
                self.line(ui, &f, i, &rows[i]);
            } else {
                self.tile(ui, &f, i, &rows[i]);
            }
        }
        f.height()
    }
    /// The ground under something that is marked, or that something is held over.
    fn ground(&self, ui: &Ui, r: Rect, q: f32, i: usize) {
        let (c, t) = (ui.c, self.pane.now());
        if self.pane.over == Some(i) {
            ui.p.fill(r, q, c.accent.alpha(0.26));
            ui.p.stroke(r, q, 1.5, c.accent);
        } else if t.marks.has(i) {
            ui.p.fill(r, q, c.accent.alpha(if c.dark { 0.17 } else { 0.14 }));
        } else if t.marks.lead == Some(i) && t.marks.count() > 0 {
            ui.p.stroke(r, q, 1.0, c.faint);
        }
    }
    /// A folder, with its own icon if it has one and nobody has given it a colour.
    fn folder(&self, ui: &Ui, path: &str, own: bool, r: Rect, fade: f32) {
        let known = self.hall.known(path).map(|k| sign(k.spot));
        if own && known.is_none() && !self.hall.set.colors.contains_key(&path.to_lowercase()) {
            if let Some(b) = self.hall.pics.own(path, step(r.h * ui.p.scale)) {
                return ui.p.image_fit(&b, r.center(r.w * 0.94, r.h * 0.94), fade);
            }
        }
        ui.p.folder(r, self.color(ui, path).alpha(fade), known);
    }
    fn picture(&self, ui: &Ui, e: &Entry, path: &str, r: Rect, faded: bool) {
        let fade = if faded { 0.42 } else { 1.0 };
        if e.folder {
            return self.folder(ui, path, e.own, r, fade);
        }
        let px = step(r.h * ui.p.scale);
        match self.hall.pics.of(e, path, px, self.hall.set.previews && r.h > 27.0) {
            Some((b, true)) => {
                let k = (r.w / b.w as f32).min(r.h / b.h as f32);
                let to = r.center(b.w as f32 * k, b.h as f32 * k);
                ui.p.image(&b, to, (r.h * 0.09).min(10.0), fade);
            }
            Some((b, _)) => ui.p.image_fit(&b, r.center(r.w * 0.92, r.h * 0.92), fade),
            None => ui.p.fill(r.center(r.w * 0.66, r.h * 0.82), r.h * 0.1, ui.c.track.alpha(0.05)),
        }
        if e.cloud && r.h > 30.0 {
            ui.p.icon(g::CLOUD, rect(r.x, r.bottom() - 16.0, 16.0, 16.0), 13.0, ui.c.dim);
        }
    }
    /// The name of a file while it is being written.
    fn naming(&self, ui: &mut Ui, r: Rect) {
        ui.p.fill(r, 8.0, ui.c.solid);
        ui.p.stroke(r, 8.0, 1.5, ui.c.accent);
        let s = ui.spot(r, tr("New name"), 0.0, Act::Field(Field::Rename));
        (s.role, s.glow) = (Role::Field, None);
        ui.edit(r.inset(8.0, 0.0), Field::Rename, "", 12.5);
    }
    fn faded(&self, e: &Entry, path: &str) -> bool {
        e.hidden || !self.hall.cut.is_empty() && self.hall.cut.contains(&path.to_lowercase())
    }
    fn tile(&self, ui: &mut Ui, f: &Flow, i: usize, e: &Entry) {
        let (c, set, t) = (ui.c, &self.hall.set, self.pane.now());
        let cell = f.cell(i).inset(3.0, 3.0);
        self.ground(ui, cell, self.q(14.0), i);
        let path = t.real(i);
        let faded = self.faded(e, &path);
        let air = if set.density == Density::Roomy { 14.0 } else { 9.0 };
        let pic = rect(cell.cx() - set.icon / 2.0, cell.y + air, set.icon, set.icon);
        self.picture(ui, e, &path, pic, faded);
        let under = rect(cell.x + 6.0, pic.bottom() + 6.0, cell.w - 12.0, 16.0);
        if self.pane.rename == Some(i) {
            self.naming(ui, rect(cell.x, under.y - 4.0, cell.w, 26.0));
        } else {
            let (a, b) = self.lines(ui.p.shared(), e.title(set.extensions), under.w);
            let ink = if faded { c.faint } else { c.text };
            ui.center(&a, under, 12.5, 400, ink);
            if let Some(b) = b {
                ui.center(&b, under.offset(0.0, 16.0), 12.5, 400, ink);
            }
        }
        if t.marks.has(i) {
            check(ui, cell.right() - 13.0, cell.y + 13.0, 8.0);
        }
    }
    /// Working out where a name breaks takes longer than drawing it, so it is kept.
    fn lines(&self, sh: &Shared, name: &str, w: f32) -> (String, Option<String>) {
        let mut l = self.hall.lines.borrow_mut();
        if l.0 != w.to_bits() || l.1.len() > 4000 {
            *l = (w.to_bits(), Default::default());
        }
        if let Some(x) = l.1.get(name) {
            return x.clone();
        }
        let x = broken(sh, name, 12.5, w);
        l.1.insert(name.into(), x.clone());
        x
    }
    fn line(&self, ui: &mut Ui, f: &Flow, i: usize, e: &Entry) {
        let (c, set, t) = (ui.c, &self.hall.set, self.pane.now());
        let cell = f.cell(i).inset(0.0, 1.0);
        self.ground(ui, cell, self.q(11.0), i);
        let path = t.real(i);
        let faded = self.faded(e, &path);
        let ink = if faded { c.faint } else { c.text };
        let bin = *t.here() == Place::Bin;
        for (col, r) in self.columns(cell.w) {
            let mut a = rect(cell.x + r.x, cell.y, r.w, cell.h).inset(8.0, 0.0);
            match col {
                Col::Name => {
                    let s = self.small();
                    a.x += 2.0;
                    self.picture(ui, e, &path, a.cut_left(s).center(s, s), faded);
                    a.cut_left(11.0);
                    if self.pane.rename == Some(i) {
                        self.naming(ui, rect(a.x - 8.0, a.cy() - 13.0, a.w.min(420.0), 26.0));
                    } else if let Some(d) = &e.dir {
                        let top = cell.cy() - 17.0;
                        ui.text(e.title(set.extensions), rect(a.x, top, a.w, 18.0), 13.0, 400, ink);
                        let from = t.dir().map_or_else(folder::profile, str::to_string);
                        ui.text(&ending(ui.p.shared(), files::below(d, &from), 11.5, a.w), rect(a.x, top + 18.0, a.w, 16.0), 11.5, 400, c.faint);
                    } else {
                        ui.text(e.title(set.extensions), a, 13.0, 400, ink);
                    }
                }
                Col::Modified => ui.text(&when(ui.st, e.modified), a, 12.5, 400, c.dim),
                Col::Kind if bin => ui.text(&ending(ui.p.shared(), t.thrown.get(i).map_or("", |x| x.from.as_str()), 12.5, a.w), a, 12.5, 400, c.dim),
                Col::Kind => ui.text(&self.kind(e), a, 12.5, 400, c.dim),
                Col::Size if e.folder => {}
                Col::Size => ui.right(&bytes(e.size), a, 12.5, 400, c.dim),
            }
        }
        if t.marks.has(i) {
            check(ui, cell.right() - 16.0, cell.cy(), 8.5);
        }
    }
    /// What Windows calls a file of this kind. Until that is known, its extension.
    fn kind(&self, e: &Entry) -> String {
        if e.folder {
            return tr("Folder").into();
        }
        let ext = e.ext();
        if let Some(k) = self.hall.kinds.borrow().get(&ext) {
            return k.clone();
        }
        let plain = ext.to_uppercase();
        self.hall.kinds.borrow_mut().insert(ext.clone(), plain.clone());
        self.hall.unnamed.borrow_mut().push(ext);
        plain
    }

    // The first page.

    fn home(&self, ui: &mut Ui) -> f32 {
        let (c, h) = (ui.c, self.hall);
        let w = ui.p.size.0;
        let mut a = rect(6.0, 0.0, w - 12.0, 1e5);
        // As many cards of at least this width as fit.
        let cards = |a: &mut Rect, n: usize, least: f32, high: f32| -> Vec<Rect> {
            const GAP: f32 = 9.0;
            let cols = (((a.w + GAP) / (least + GAP)).floor().max(1.0) as usize).min(n.max(2));
            let w = (a.w - GAP * (cols - 1) as f32) / cols as f32;
            let v = (0..n).map(|i| rect(a.x + (i % cols) as f32 * (w + GAP), a.y + (i / cols) as f32 * (high + GAP), w, high)).collect();
            a.cut_top(n.div_ceil(cols) as f32 * (high + GAP));
            v
        };
        let q = self.q(16.0);
        let pins = h.pins();
        self.title(ui, a.cut_top(36.0), tr("Pinned"));
        for (f, r) in pins.iter().zip(cards(&mut a, pins.len(), 168.0, 62.0)) {
            ui.p.fill(r, q, c.card);
            let place = Place::Folder(f.path.clone());
            ui.spot(r, &f.name, q, act(Do::Go(place.clone()))).alt = act(Do::Menu(Bill::Place(place.clone())));
            let mut b = r.inset(13.0, 0.0);
            self.folder(ui, &f.path, f.own, b.cut_left(38.0).center(38.0, 38.0), 1.0);
            b.cut_left(12.0);
            ui.text(&f.name, b, 13.5, 600, c.text);
        }
        if !h.disks.is_empty() {
            self.title(ui, a.cut_top(36.0), tr("Disks"));
            for (d, r) in h.disks.iter().zip(cards(&mut a, h.disks.len(), 236.0, 78.0)) {
                ui.p.fill(r, q, c.card);
                let name = disk_name(d);
                let place = Place::Folder(d.path.clone());
                ui.spot(r, &name, q, act(Do::Go(place.clone()))).alt = act(Do::Menu(Bill::Place(place.clone())));
                let mut b = r.inset(14.0, 0.0);
                let icon = b.cut_left(38.0).center(38.0, 38.0);
                ui.p.fill(icon, self.q(12.0), c.track);
                ui.p.icon(disk_sign(d.kind), icon, 18.0, c.accent);
                b.cut_left(13.0);
                ui.text(&name, rect(b.x, r.y + 12.0, b.w, 18.0), 13.5, 600, c.text);
                if d.total > 0 {
                    let free = tr("{} free of {}").replacen("{}", &bytes(d.free), 1).replacen("{}", &bytes(d.total), 1);
                    ui.text(&free, rect(b.x, r.y + 30.0, b.w, 17.0), 12.0, 400, c.dim);
                    self.gauge(ui, rect(b.x, r.bottom() - 19.0, b.w, 5.0), d);
                }
            }
        }
        if !h.recent.is_empty() {
            self.title(ui, a.cut_top(36.0), tr("Recent"));
            const ROW: f32 = 54.0;
            let card = rect(a.x, a.y, a.w, h.recent.len() as f32 * ROW);
            ui.p.fill(card, q, c.card);
            for (i, e) in h.recent.iter().enumerate() {
                let r = a.cut_top(ROW);
                let dir = e.dir.clone().unwrap_or_default();
                let path = files::join(&dir, &e.name);
                if i > 0 {
                    ui.p.fill(rect(r.x + 58.0, r.y - 0.5, r.w - 72.0, 1.0), 0.0, c.line);
                }
                ui.spot(r.inset(4.0, 3.0), &e.name, self.q(13.0), act(Do::File(path.clone()))).alt = act(Do::Menu(Bill::File(path.clone())));
                let mut b = r.inset(15.0, 0.0);
                self.picture(ui, e, &path, b.cut_left(30.0).center(30.0, 30.0), false);
                b.cut_left(13.0);
                let time = when(ui.st, e.modified);
                let tw = ui.p.measure(&time, 12.0, 400) + 14.0;
                if b.w > tw + 160.0 {
                    ui.right(&time, b.cut_right(tw), 12.0, 400, c.faint);
                }
                ui.text(e.title(h.set.extensions), rect(b.x, r.y + 9.0, b.w, 19.0), 13.5, 400, c.text);
                ui.text(&h.folder_name(&dir), rect(b.x, r.y + 27.0, b.w, 17.0), 12.0, 400, c.faint);
            }
        }
        a.y + 16.0
    }

    // The island at the bottom.

    pub fn talk(&self) -> Option<Talk<'a>> {
        let t = self.pane.now();
        if let Some(j) = self.pane.jobs.iter().find(|j| j.since.elapsed() >= PATIENCE) {
            Some(Talk::Work(j))
        } else if let Some(s) = &self.pane.said {
            Some(Talk::Said(s))
        } else if t.marks.count() > 0 && self.hall.set.actions && self.pane.rename.is_none() {
            Some(Talk::Marks)
        } else if *t.here() == Place::Bin && !t.rows().is_empty() {
            Some(Talk::Bin)
        } else {
            None
        }
    }
    /// What is marked, in words.
    fn marked(&self) -> (String, String) {
        let t = self.pane.now();
        let n = t.marks.count();
        let size: u64 = t.marks.iter().filter_map(|i| t.rows().get(i)).map(|e| e.size).sum();
        let folders = t.marks.iter().any(|i| t.rows().get(i).is_some_and(|e| e.folder));
        let text = plural(n as u64, "selected", "selected", ["zaznaczony", "zaznaczone", "zaznaczonych"], ["selecionado", "selecionados"]);
        (text, if size == 0 && folders { String::new() } else { bytes(size) })
    }
    fn deeds(&self) -> Vec<(char, &'static str, Do, bool)> {
        let t = self.pane.now();
        if *t.here() == Place::Bin {
            return vec![(g::UNDO, tr("Put back"), Do::Restore, false), (g::DELETE, tr("Delete for good"), Do::Erase, true)];
        }
        let mut v = vec![(g::COPY, tr("Copy"), Do::Copy, false), (g::CUT, tr("Cut"), Do::Cut, false)];
        if t.marks.count() == 1 {
            v.push((g::RENAME, tr("Rename"), Do::Rename, false));
        }
        v.extend([(g::DELETE, tr("Delete"), Do::Delete, true), (g::MORE, tr("More"), Do::Menu(Bill::Files), false)]);
        v
    }
    pub fn isle_size(&self, sh: &Shared) -> Option<(f32, f32)> {
        let wide = |s: &str, size: f32, weight: u16| if s.is_empty() { 0.0 } else { sh.measure(s, size, weight, None).0 };
        let w = match self.talk()? {
            Talk::Work(j) => 14.0 + 24.0 + 10.0 + wide(&j.text, 13.0, 600) + 10.0 + 40.0 + 6.0 + 34.0 + 6.0,
            Talk::Said(s) => 16.0 + 18.0 + 10.0 + wide(&s.text, 13.0, 400) + 18.0 + s.act.as_ref().map_or(0.0, |a| wide(&a.0, 13.0, 600) + 28.0),
            Talk::Marks => {
                let (a, b) = self.marked();
                14.0 + 18.0 + 10.0 + wide(&a, 13.0, 600) + if b.is_empty() { 0.0 } else { 8.0 + wide(&b, 13.0, 400) } + 14.0 + 38.0 * self.deeds().len() as f32 + 4.0
            }
            Talk::Bin => 34.0 + 22.0 + wide(tr("Empty the recycle bin"), 13.0, 600),
        };
        Some((w.ceil().min(self.plan.main.w - 16.0), 46.0))
    }
    pub fn isle(&self, ui: &mut Ui) {
        let c = ui.c;
        let whole = ui.p.area();
        let mut a = whole;
        let mark = |ui: &Ui, a: &mut Rect, glyph: char, col: Color| {
            a.cut_left(14.0);
            let r = a.cut_left(18.0);
            ui.p.icon(glyph, r, 15.0, col);
            a.cut_left(10.0);
        };
        match self.talk() {
            Some(Talk::Work(j)) => {
                a.cut_left(14.0);
                let r = a.cut_left(24.0);
                ui.p.ring(r.cx(), r.cy(), 9.0, 3.0, j.done, c.accent, c.track);
                a.cut_left(10.0);
                a.cut_right(6.0);
                let x = a.cut_right(34.0).center(34.0, 34.0);
                ui.p.icon(g::CLOSE, x, 12.0, c.dim);
                ui.spot(x, tr("Cancel"), self.q(17.0), act(Do::Stop)).tip = Some(tr("Cancel").into());
                a.cut_right(6.0);
                ui.right(&format!("{:.0} %", j.done * 100.0), a.cut_right(40.0), 13.0, 400, c.dim);
                a.cut_right(8.0);
                ui.text(&j.text, a, 13.0, 600, c.text);
            }
            Some(Talk::Said(s)) => {
                mark(ui, &mut a, if s.bad { g::WARNING } else { g::CHECK }, if s.bad { c.bad } else { c.accent });
                a.cut_right(6.0);
                if let Some((word, d)) = &s.act {
                    let r = a.cut_right(ui.p.measure(word, 13.0, 600) + 26.0).inset(0.0, 6.0);
                    ui.p.fill(r, self.q(17.0), c.track);
                    ui.center(word, r, 13.0, 600, c.accent);
                    ui.spot(r, word, self.q(17.0), act(d.clone()));
                    a.cut_right(10.0);
                }
                ui.text(&s.text, a, 13.0, 400, c.text);
            }
            Some(Talk::Marks) => {
                a.cut_left(14.0);
                let r = a.cut_left(18.0);
                check(ui, r.cx(), r.cy(), 9.0);
                a.cut_left(10.0);
                a.cut_right(4.0);
                for (glyph, label, d, bad) in self.deeds().into_iter().rev() {
                    let r = a.cut_right(38.0).center(36.0, 36.0);
                    ui.p.icon(glyph, r, 15.0, if bad { c.bad } else { c.text.alpha(0.86) });
                    ui.spot(r, label, self.q(18.0), act(d)).tip = Some(label.into());
                }
                a.cut_right(6.0);
                let (n, size) = self.marked();
                let w = ui.p.measure(&n, 13.0, 600);
                ui.text(&n, a.cut_left((w + 8.0).min(a.w)), 13.0, 600, c.text);
                ui.text(&size, a, 13.0, 400, c.dim);
            }
            Some(Talk::Bin) => {
                let r = whole.inset(5.0, 5.0);
                ui.p.icon(g::DELETE, rect(r.x + 8.0, r.y, 20.0, r.h), 14.0, c.bad);
                ui.text(tr("Empty the recycle bin"), rect(r.x + 36.0, r.y, r.w - 40.0, r.h), 13.0, 600, c.text);
                ui.spot(r, tr("Empty the recycle bin"), self.q(18.0), act(Do::EmptyBin));
            }
            None => {}
        }
    }

    // Questions.

    pub fn ask_size(&self, sh: &Shared, a: &Ask) -> (f32, f32) {
        let w = 392.0f32.min(self.plan.size.0 - 24.0);
        (w, 24.0 + 24.0 + 8.0 + sh.measure(&a.text, 13.0, 400, Some(w - 48.0)).1 + 20.0 + 38.0 + 20.0)
    }
    pub fn ask(&self, ui: &mut Ui, q: &Ask) {
        let c = ui.c;
        let mut a = ui.p.area().inset(24.0, 0.0);
        a.cut_top(22.0);
        ui.text(&q.title, a.cut_top(26.0), 17.0, 600, c.text);
        a.cut_top(8.0);
        ui.para(&q.text, a, 13.0, c.dim);
        a.cut_bottom(20.0);
        let r = a.cut_bottom(38.0);
        let [no, yes] = [0, 1].map(|i| r.columns(2, 10.0)[i]);
        for (r, label, fill, ink, d) in [
            (no, tr("Cancel"), c.track, c.text, Do::No),
            (
                yes,
                q.yes.as_str(),
                if q.bad { c.bad } else { c.accent },
                if q.bad {
                    if c.dark {
                        rgb(0x101014)
                    } else {
                        Color::WHITE
                    }
                } else {
                    c.on_accent
                },
                Do::Yes,
            ),
        ] {
            ui.p.fill(r, self.q(14.0), fill);
            ui.center(label, r.inset(8.0, 0.0), 13.0, 600, ink);
            ui.spot(r, label, self.q(14.0), act(d));
        }
    }

    // Everything that can be changed.

    pub fn tune(&self, ui: &mut Ui) -> f32 {
        let (c, s) = (ui.c, &self.hall.set);
        let mut a = rect(14.0, 12.0, ui.p.size.0 - 28.0, 1e5);
        let mut top = a.cut_top(34.0);
        let x = top.cut_right(32.0);
        ui.icon_button(x, g::CLOSE, tr("Close"), act(Do::Tune));
        ui.text(tr("Customise"), top.inset(2.0, 0.0), 17.0, 600, c.text);
        let head = |ui: &Ui, a: &mut Rect, s: &str| {
            let r = a.cut_top(32.0);
            ui.text(s, rect(r.x + 2.0, r.y + 8.0, r.w, r.h - 8.0), 12.0, 600, ui.c.dim);
        };
        macro_rules! pick {
            ($a:expr, $cur:expr, $f:ident; $($label:expr => $val:expr),+ $(,)?) => {{
                let r = $a.cut_top(36.0);
                ui.segments(r, &[$(($label.to_string(), $cur == $val, set(|s| s.$f = $val))),+]);
                $a.cut_top(8.0);
            }};
        }
        head(ui, &mut a, tr("Window"));
        pick!(a, s.layout, layout; tr("Islands") => Layout::Islands, tr("Panel") => Layout::Panel);
        pick!(a, s.ground, ground; tr("Like the bar") => Ground::Bar, tr("Black") => Ground::Black, tr("Glass") => Ground::Glass);
        if s.ground == Ground::Glass {
            self.slide(ui, &mut a, tr("Transparency"), s.clear / 0.8, Knob::Clear);
        }
        self.slide(ui, &mut a, tr("Corners"), s.round, Knob::Round);
        head(ui, &mut a, tr("Files"));
        pick!(a, s.view, view; tr("Grid") => View::Grid, tr("List") => View::List);
        if s.view == View::Grid {
            self.slide(ui, &mut a, tr("Size"), (s.icon - Settings::ICON.0) / (Settings::ICON.1 - Settings::ICON.0), Knob::Icon);
        }
        pick!(a, s.density, density; tr("Compact") => Density::Compact, tr("Normal") => Density::Normal, tr("Roomy") => Density::Roomy);
        head(ui, &mut a, tr("Colour of the folders"));
        let r = a.cut_top(76.0);
        ui.p.fill(r, self.q(14.0), c.card);
        for (i, col) in COLORS.iter().enumerate() {
            let cell = r.inset(8.0, 6.0);
            let (w, h) = (cell.w / 5.0, cell.h / 2.0);
            let b = rect(cell.x + (i % 5) as f32 * w, cell.y + (i / 5) as f32 * h, w, h);
            swatch(ui, b, col, s.folders == *col, set(move |s| s.folders = col.to_string()));
        }
        a.cut_top(8.0);
        head(ui, &mut a, tr("Shown"));
        type Flip = fn(&mut Settings);
        let flips: [(&str, bool, Flip); 7] = [
            (tr("Places on the side"), s.sidebar, |s| s.sidebar ^= true),
            (tr("Pictures of what is inside"), s.previews, |s| s.previews ^= true),
            (tr("Extensions"), s.extensions, |s| s.extensions ^= true),
            (tr("Hidden files"), s.hidden, |s| s.hidden ^= true),
            (tr("Folders first"), s.folders_first, |s| s.folders_first ^= true),
            (tr("Open with one click"), s.one_click, |s| s.one_click ^= true),
            (tr("Island for marked files"), s.actions, |s| s.actions ^= true),
        ];
        let card = rect(a.x, a.y, a.w, flips.len() as f32 * 44.0);
        ui.p.fill(card, self.q(14.0), c.card);
        for (i, (label, on, f)) in flips.into_iter().enumerate() {
            let r = a.cut_top(44.0);
            if i > 0 {
                ui.p.fill(rect(r.x + 14.0, r.y - 0.5, r.w - 28.0, 1.0), 0.0, c.line);
            }
            ui.text(label, rect(r.x + 14.0, r.y, r.w - 74.0, r.h), 13.0, 400, c.text);
            ui.toggle(r.inset(3.0, 3.0), 9.0, self.q(11.0), on, label, set(f));
        }
        a.cut_top(12.0);
        let r = a.cut_top(36.0);
        ui.p.fill(r, self.q(14.0), c.track);
        ui.center(tr("As it was in the beginning"), r, 13.0, 600, c.text);
        // Where things are, and what was said about single folders, is not a matter of taste.
        ui.spot(
            r,
            tr("As it was in the beginning"),
            self.q(14.0),
            set(|s| *s = Settings { window: s.window, colors: std::mem::take(&mut s.colors), order: s.order, orders: std::mem::take(&mut s.orders), ..Default::default() }),
        );
        a.y + 14.0
    }
    fn slide(&self, ui: &mut Ui, a: &mut Rect, label: &str, v: f32, k: Knob) {
        let r = a.cut_top(38.0);
        let w = 92.0f32.min(r.w * 0.36);
        ui.text(label, rect(r.x + 2.0, r.y, w, r.h), 13.0, 400, ui.c.text);
        ui.slider(rect(r.x + w + 6.0, r.cy() - 11.0, r.w - w - 6.0, 22.0), v, None, label, Slide::Files(k));
        a.cut_top(2.0);
    }
}

/// One colour to choose.
pub fn swatch(ui: &mut Ui, r: Rect, name: &str, on: bool, a: Act) {
    let col = color(ui.c.accent, name);
    ui.p.circle(r.cx(), r.cy(), 10.0, col);
    if on {
        ui.p.arc(r.cx(), r.cy(), 13.0, 2.0, 0.0, 1.0, ui.c.text);
    }
    let label = match name {
        "" => tr("Yellow, as in Windows"),
        "accent" => tr("The accent colour"),
        "#e5534b" => tr("Red"),
        "#f08a3c" => tr("Orange"),
        "#4cc38a" => tr("Green"),
        "#38b6c8" => tr("Turquoise"),
        "#8e7cf0" => tr("Violet"),
        "#e86aa6" => tr("Pink"),
        "#9aa0aa" => tr("Grey"),
        _ => tr("White"),
    };
    let s = ui.spot(r.center(30.0, 30.0), label, 15.0, a);
    s.role = Role::Radio(on);
    s.tip = Some(label.into());
}
/// What a colour from the settings looks like.
pub fn color(accent: Color, name: &str) -> Color {
    match name {
        "" => YELLOW,
        "accent" => accent,
        c => Color::parse(c).unwrap_or(YELLOW),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn long_names_keep_both_ends() {
        let sh = smooth_compose::Gfx::fonts().unwrap();
        let w = 96.0;
        assert_eq!(broken(&sh, "notas.txt", 12.5, w), ("notas.txt".into(), None));
        for name in [
            "Relatório anual de vendas da filial de Curitiba 2026.xlsx",
            "IMG_20261224_183355_0042_burst_cover.jpg",
            "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa.txt",
            "MMMMMMMMMMMMMMMMMMMMMMMMMMMM",
        ] {
            let (a, b) = broken(&sh, name, 12.5, w);
            let b = b.unwrap();
            assert!(name.starts_with(&a) && b.starts_with('…'), "{a} | {b}");
            assert!(name.ends_with(b.trim_start_matches('…')), "{a} | {b}");
            for l in [&a, &b] {
                assert!(sh.measure(l, 12.5, 400, None).0 <= w + 0.5, "{l}");
            }
        }
        // Two lines are enough here, and it breaks between the words.
        assert_eq!(broken(&sh, "Documentos do carro", 12.5, w), ("Documentos do".into(), Some("carro".into())));
    }
    #[test]
    fn pictures_come_in_a_few_sizes() {
        assert_eq!([step(20.0), step(27.0), step(72.0 * 1.25), step(192.0 * 2.0)], [20, 32, 96, 384]);
    }
}
