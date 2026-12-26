//! The file manager, without Windows: its settings, the order of a folder, what is marked, where things lie, names.
use crate::color::Color;
use crate::config::{choice, section};
use crate::search::fold;
use crate::{rect, Rect};
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::path::Path;

choice!(
    /// Islands with nothing between them, like the bar, or one panel.
    Layout { Islands, Panel }
);
choice!(View { Grid, List });
choice!(
    /// What the window is made of: the same as the bar, or something of its own.
    Ground { Bar, Black, Glass }
);
choice!(Density { Normal, Compact, Roomy });
choice!(SortBy { Name, Modified, Kind, Size });

/// What a folder is sorted by, and which way round. In the file it is one word: `name`, or `-modified` for the newest first.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "String", into = "String")]
pub struct Sorting {
    pub by: SortBy,
    pub descending: bool,
}
impl Sorting {
    const WORDS: [(SortBy, &str); 4] = [(SortBy::Name, "name"), (SortBy::Modified, "modified"), (SortBy::Kind, "kind"), (SortBy::Size, "size")];
    /// What a click on the title of a column makes of it: the other way round, or by something else. The newest and the
    /// largest are what one looks for.
    pub fn click(self, by: SortBy) -> Sorting {
        Sorting { by, descending: if self.by == by { !self.descending } else { matches!(by, SortBy::Modified | SortBy::Size) } }
    }
}
impl From<String> for Sorting {
    /// What nobody can read is sorted by name.
    fn from(s: String) -> Self {
        let word = s.strip_prefix('-').unwrap_or(&s);
        Self::WORDS.iter().find(|w| w.1 == word).map(|w| Sorting { by: w.0, descending: s.starts_with('-') }).unwrap_or_default()
    }
}
impl From<Sorting> for String {
    fn from(s: Sorting) -> Self {
        let word = Sorting::WORDS.iter().find(|w| w.0 == s.by).map_or("name", |w| w.1);
        format!("{}{word}", if s.descending { "-" } else { "" })
    }
}

/// `files.toml`. Only the file manager writes it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub layout: Layout,
    pub ground: Ground,
    /// How much shows through glass, 0–0.8.
    pub clear: f32,
    /// How round the window and everything in it is, 0–1.
    pub round: f32,
    pub view: View,
    /// Size of the pictures in the grid.
    pub icon: f32,
    pub density: Density,
    /// Of the folders that have none of their own in `orders`.
    pub order: Sorting,
    pub folders_first: bool,
    pub sidebar: bool,
    pub side_width: f32,
    /// Pictures of what is in a file instead of the icon of its kind.
    pub previews: bool,
    pub hidden: bool,
    pub extensions: bool,
    pub one_click: bool,
    /// The island with what can be done with the marked files.
    pub actions: bool,
    /// `""`: as in Windows, `accent`, or `#rrggbb`.
    pub folders: String,
    /// Width of date, kind and size in the list.
    pub columns: [f32; 3],
    pub window: Frame,
    /// Folders with a colour of their own, by path in small letters.
    pub colors: BTreeMap<String, String>,
    /// Folders with an order of their own, by `Place::key`.
    pub orders: BTreeMap<String, Sorting>,
}
/// Where the window was, in pixels of the desktop.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Frame {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub full: bool,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            layout: Layout::Islands,
            ground: Ground::Bar,
            clear: 0.35,
            round: 1.0,
            view: View::Grid,
            icon: 72.0,
            density: Density::Normal,
            order: Sorting::default(),
            folders_first: true,
            sidebar: true,
            side_width: 212.0,
            previews: true,
            hidden: false,
            extensions: true,
            one_click: false,
            actions: true,
            folders: String::new(),
            columns: [150.0, 150.0, 86.0],
            window: Frame::default(),
            colors: BTreeMap::new(),
            orders: BTreeMap::new(),
        }
    }
}
impl Settings {
    pub const ICON: (f32, f32) = (40.0, 192.0);
    pub const SIDE: (f32, f32) = (150.0, 340.0);
    pub fn parse(text: &str) -> Settings {
        let Ok(t) = text.parse::<toml::Table>() else { return Settings::default() };
        let mut all = toml::Table::new();
        all.insert("files".into(), toml::Value::Table(t));
        let mut s: Settings = section(&all, "files");
        s.repair();
        s
    }
    pub fn repair(&mut self) {
        let fallback = Settings::default();
        let within = |v: f32, (a, b): (f32, f32), or: f32| if v.is_finite() { v.clamp(a, b) } else { or };
        self.clear = within(self.clear, (0.0, 0.8), fallback.clear);
        self.round = within(self.round, (0.0, 1.0), 1.0);
        self.icon = within(self.icon, Self::ICON, fallback.icon).round();
        self.side_width = within(self.side_width, Self::SIDE, fallback.side_width).round();
        for (w, or) in self.columns.iter_mut().zip(fallback.columns) {
            *w = within(*w, (60.0, 400.0), or).round();
        }
        let good = |c: &str| c == "accent" || Color::parse(c).is_some();
        if !self.folders.is_empty() && !good(&self.folders) {
            self.folders.clear();
        }
        self.colors.retain(|_, c| good(c));
    }
    /// Height of a line of the list.
    pub fn row(&self) -> f32 {
        match self.density {
            Density::Compact => 30.0,
            Density::Normal => 38.0,
            Density::Roomy => 48.0,
        }
    }
    /// What a place is sorted by: its own choice, or that of all others.
    pub fn sorting(&self, p: &Place) -> Sorting {
        self.orders.get(&p.key()).copied().unwrap_or(self.order)
    }
    pub fn order(&self, p: &Place) -> Order {
        let s = self.sorting(p);
        Order { by: s.by, descending: s.descending, folders_first: self.folders_first }
    }
    /// Sort one place, and no other.
    pub fn arrange(&mut self, p: &Place, s: Sorting) {
        if s == self.order {
            self.orders.remove(&p.key());
        } else {
            self.orders.insert(p.key(), s);
        }
    }
    /// Sort all of them like this one.
    pub fn arrange_all(&mut self, p: &Place) {
        self.order = self.sorting(p);
        self.orders.clear();
    }
    /// The colour of one folder: its own, or that of all; empty for the one Windows uses.
    pub fn color_of(&self, path: &str) -> &str {
        self.colors.get(&path.to_lowercase()).unwrap_or(&self.folders)
    }
    pub fn load(path: &Path) -> Settings {
        crate::store::read(path).map(|t| Settings::parse(&t)).unwrap_or_default()
    }
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        let text = toml::to_string_pretty(self).map_err(std::io::Error::other)?;
        crate::store::write_atomic(path, text.as_bytes())
    }
}

/// One thing in a folder.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Entry {
    pub name: String,
    /// The folder it is in, when that is not the one being shown: something that was searched for.
    pub dir: Option<String>,
    /// What Windows calls it when that is something else: `Documentos` for `Documents`.
    pub label: Option<String>,
    pub folder: bool,
    /// A folder with an icon of its own.
    pub own: bool,
    pub hidden: bool,
    /// It is elsewhere, and only comes here when it is opened.
    pub cloud: bool,
    pub size: u64,
    /// Seconds since 1970, in UTC.
    pub modified: i64,
}
impl Entry {
    pub fn ext(&self) -> String {
        if self.folder {
            String::new()
        } else {
            ext(&self.name).to_lowercase()
        }
    }
    /// The name the way it is shown.
    pub fn title(&self, extensions: bool) -> &str {
        if let Some(l) = &self.label {
            l
        } else if extensions || self.folder {
            &self.name
        } else {
            &self.name[..stem(&self.name)]
        }
    }
}
/// What follows the last dot; nothing for `.gitignore` and for names without one.
pub fn ext(name: &str) -> &str {
    name.get(stem(name) + 1..).unwrap_or("")
}
/// Length in bytes of a name without its extension.
pub fn stem(name: &str) -> usize {
    match name.rfind('.') {
        Some(i) if i > 0 && i + 1 < name.len() && !name[i + 1..].contains(' ') => i,
        _ => name.len(),
    }
}

/// The way people sort: `2` before `10`, capitals and accents next to the plain letters.
pub fn natural(a: &str, b: &str) -> Ordering {
    let (mut x, mut y) = (a.chars().peekable(), b.chars().peekable());
    /// Reads a number: how many digits it has without zeros in front, and what they are.
    fn number(c: &mut std::iter::Peekable<std::str::Chars>) -> String {
        let mut s = String::new();
        while let Some(d) = c.next_if(char::is_ascii_digit) {
            if d != '0' || !s.is_empty() {
                s.push(d);
            }
        }
        s
    }
    loop {
        let o = match (x.peek().copied(), y.peek().copied()) {
            (None, None) => break,
            (None, _) => Ordering::Less,
            (_, None) => Ordering::Greater,
            (Some(c), Some(d)) if c.is_ascii_digit() && d.is_ascii_digit() => {
                let (n, m) = (number(&mut x), number(&mut y));
                n.len().cmp(&m.len()).then(n.cmp(&m))
            }
            (Some(c), Some(d)) => {
                x.next();
                y.next();
                // Signs come first, then figures, then letters.
                let rank = |c: char| (c.is_ascii_digit() as u8 + c.is_alphabetic() as u8 * 2, fold(c));
                rank(c).cmp(&rank(d))
            }
        };
        if o != Ordering::Equal {
            return o;
        }
    }
    a.cmp(b)
}

/// Which of two comes first.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Order {
    pub by: SortBy,
    pub descending: bool,
    pub folders_first: bool,
}
impl Order {
    pub fn compare(&self, a: &Entry, b: &Entry) -> Ordering {
        let o = match self.by {
            SortBy::Name => natural(a.title(true), b.title(true)),
            SortBy::Modified => a.modified.cmp(&b.modified),
            SortBy::Kind => a.folder.cmp(&b.folder).reverse().then_with(|| a.ext().cmp(&b.ext())),
            SortBy::Size => a.size.cmp(&b.size),
        };
        let first = if self.folders_first { b.folder.cmp(&a.folder) } else { Ordering::Equal };
        // What is equal is in the order of the names, whichever way round the rest is.
        first.then(if self.descending { o.reverse() } else { o }).then_with(|| natural(a.title(true), b.title(true)))
    }
    pub fn sort(&self, v: &mut [Entry]) {
        v.sort_by(|a, b| self.compare(a, b));
    }
}

/// The words of a search, ready to be compared.
pub fn words(query: &str) -> Vec<String> {
    query.split_whitespace().map(|w| w.chars().map(fold).collect()).collect()
}
/// Whether every word is somewhere in the name. `*.png` means what everybody thinks it means.
pub fn fits(name: &str, words: &[String]) -> bool {
    let name: String = name.chars().map(fold).collect();
    words.iter().all(|w| match w.strip_prefix('*') {
        Some(end) if !end.is_empty() && !end.contains('*') => name.ends_with(end),
        _ => w.split('*').all(|p| name.contains(p)),
    })
}

/// Which of a number of things are marked.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Marks {
    on: Vec<bool>,
    count: usize,
    /// The one the keyboard is at.
    pub lead: Option<usize>,
    /// Where a stretch of them began.
    anchor: Option<usize>,
}
impl Marks {
    pub fn new(n: usize) -> Marks {
        Marks { on: vec![false; n], ..Default::default() }
    }
    pub fn has(&self, i: usize) -> bool {
        self.on.get(i).copied().unwrap_or(false)
    }
    pub fn count(&self) -> usize {
        self.count
    }
    pub fn iter(&self) -> impl Iterator<Item = usize> + '_ {
        self.on.iter().enumerate().filter(|x| *x.1).map(|x| x.0)
    }
    pub fn first(&self) -> Option<usize> {
        self.iter().next()
    }
    pub fn set(&mut self, i: usize, on: bool) {
        if let Some(x) = self.on.get_mut(i).filter(|x| **x != on) {
            *x = on;
            self.count = if on { self.count + 1 } else { self.count - 1 };
        }
    }
    pub fn none(&mut self) {
        self.on.fill(false);
        self.count = 0;
    }
    pub fn all(&mut self) {
        self.on.fill(true);
        self.count = self.on.len();
    }
    /// A plain click.
    pub fn only(&mut self, i: usize) {
        self.none();
        self.set(i, true);
        (self.lead, self.anchor) = (Some(i), Some(i));
    }
    /// With Ctrl.
    pub fn toggle(&mut self, i: usize) {
        self.set(i, !self.has(i));
        (self.lead, self.anchor) = (Some(i), Some(i));
    }
    /// With Shift: everything from where it began. `keep`: what was marked before as well.
    pub fn stretch(&mut self, to: usize, keep: bool) {
        let from = self.anchor.unwrap_or(0).min(self.on.len().saturating_sub(1));
        if !keep {
            self.none();
        }
        for i in from.min(to)..=from.max(to) {
            self.set(i, true);
        }
        (self.lead, self.anchor) = (Some(to), Some(from));
    }
    /// The same things in another list of `n`. `to`: where each of them is there.
    pub fn moved(&self, n: usize, to: impl Fn(usize) -> Option<usize>) -> Marks {
        let mut m = Marks::new(n);
        for i in self.iter().filter_map(&to) {
            m.set(i, true);
        }
        let there = |i: Option<usize>| i.and_then(&to).filter(|i| *i < n);
        (m.lead, m.anchor) = (there(self.lead), there(self.anchor));
        m
    }
    /// More things came at the end of the list.
    pub fn grow(&mut self, n: usize) {
        self.on.resize(n.max(self.on.len()), false);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Left,
    Right,
    Up,
    Down,
    PageUp,
    PageDown,
    First,
    Last,
}

/// Where a number of equal cells lie.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Flow {
    pub n: usize,
    pub cols: usize,
    pub cell: (f32, f32),
    /// The corner of the first one.
    pub at: (f32, f32),
    /// Room under the last one.
    pub foot: f32,
}
impl Flow {
    /// As many columns as fit; what is left over goes between them.
    pub fn grid(n: usize, area: f32, cell: (f32, f32), edge: f32, foot: f32) -> Flow {
        let room = (area - 2.0 * edge).max(cell.0);
        let cols = (room / cell.0).floor().max(1.0) as usize;
        // A few files in a wide window stay together.
        let w = if n < cols { cell.0.max((room / cols as f32).min(cell.0 * 1.12)) } else { room / cols as f32 };
        Flow { n, cols, cell: (w, cell.1), at: (edge, edge), foot }
    }
    pub fn list(n: usize, area: f32, row: f32, edge: f32, top: f32, foot: f32) -> Flow {
        Flow { n, cols: 1, cell: ((area - 2.0 * edge).max(1.0), row), at: (edge, top), foot }
    }
    pub fn rows(&self) -> usize {
        self.n.div_ceil(self.cols)
    }
    pub fn height(&self) -> f32 {
        self.at.1 + self.rows() as f32 * self.cell.1 + self.foot
    }
    pub fn cell(&self, i: usize) -> Rect {
        rect(self.at.0 + (i % self.cols) as f32 * self.cell.0, self.at.1 + (i / self.cols) as f32 * self.cell.1, self.cell.0, self.cell.1)
    }
    pub fn index(&self, x: f32, y: f32) -> Option<usize> {
        let (x, y) = (x - self.at.0, y - self.at.1);
        if x < 0.0 || y < 0.0 || x >= self.cell.0 * self.cols as f32 {
            return None;
        }
        Some((y / self.cell.1) as usize * self.cols + ((x / self.cell.0) as usize).min(self.cols - 1)).filter(|i| *i < self.n)
    }
    /// Those with any part between two heights.
    pub fn between(&self, top: f32, bottom: f32) -> std::ops::Range<usize> {
        let row = |y: f32| ((y - self.at.1) / self.cell.1).max(0.0);
        let (a, b) = (row(top).floor() as usize, row(bottom).ceil() as usize);
        (a * self.cols).min(self.n)..(b * self.cols).min(self.n)
    }
    /// Those a frame drawn with the mouse touches. `inset`: how far what is seen of a cell is from its edges.
    pub fn touched(&self, r: Rect, inset: (f32, f32)) -> Vec<usize> {
        let hit = |c: Rect| c.x < r.right() && c.right() > r.x && c.y < r.bottom() && c.bottom() > r.y;
        self.between(r.y, r.bottom()).filter(|i| hit(self.cell(*i).inset(inset.0, inset.1))).collect()
    }
    /// Where a key leads. `page`: the height of the window onto it.
    pub fn step(&self, i: usize, s: Step, page: f32) -> usize {
        let last = self.n.saturating_sub(1);
        let rows = ((page / self.cell.1) as usize).saturating_sub(1).max(1) * self.cols;
        match s {
            Step::Left => i.saturating_sub(1),
            Step::Right => (i + 1).min(last),
            Step::Up => i.checked_sub(self.cols).unwrap_or(i),
            // From the row above a shorter last one, down to its end.
            Step::Down if i + self.cols > last => {
                if i / self.cols < last / self.cols {
                    last
                } else {
                    i
                }
            }
            Step::Down => i + self.cols,
            Step::PageUp => i.checked_sub(rows).unwrap_or(i % self.cols),
            Step::PageDown => (i + rows).min(last),
            Step::First => 0,
            Step::Last => last,
        }
    }
}

/// A place that can be shown.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Place {
    #[default]
    Home,
    Folder(String),
    Bin,
}
impl Place {
    pub fn path(&self) -> Option<&str> {
        match self {
            Place::Folder(p) => Some(p),
            _ => None,
        }
    }
    /// Under which name something about it is kept.
    pub fn key(&self) -> String {
        match self {
            Place::Home => String::new(),
            Place::Bin => "bin".into(),
            Place::Folder(f) => f.trim_end_matches('\\').to_lowercase(),
        }
    }
}
/// Where somebody has been.
#[derive(Clone, Debug, PartialEq)]
pub struct Trail {
    list: Vec<Place>,
    at: usize,
}
impl Trail {
    pub fn new(p: Place) -> Trail {
        Trail { list: vec![p], at: 0 }
    }
    pub fn here(&self) -> &Place {
        &self.list[self.at]
    }
    pub fn go(&mut self, p: Place) {
        if *self.here() != p {
            self.list.truncate(self.at + 1);
            self.list.push(p);
            // Nobody goes back further than that.
            if self.list.len() > 100 {
                self.list.remove(0);
            }
            self.at = self.list.len() - 1;
        }
    }
    pub fn can(&self, by: isize) -> bool {
        self.at.checked_add_signed(by).is_some_and(|i| i < self.list.len())
    }
    pub fn turn(&mut self, by: isize) -> bool {
        let ok = self.can(by);
        if ok {
            self.at = self.at.saturating_add_signed(by);
        }
        ok
    }
}

/// The folder a path is in. A disk and a network share are in none.
pub fn parent(path: &str) -> Option<String> {
    let p = path.trim_end_matches('\\');
    let i = p.rfind('\\')?;
    if let Some(net) = p.strip_prefix(r"\\") {
        // `\\server\share` is as far up as it goes.
        return (net.matches('\\').count() > 1).then(|| p[..i].to_string());
    }
    Some(if i == 2 { p[..3].to_string() } else { p[..i].to_string() })
}
pub fn join(dir: &str, name: &str) -> String {
    format!("{}\\{name}", dir.trim_end_matches('\\'))
}
pub fn name(path: &str) -> &str {
    let p = path.trim_end_matches('\\');
    match p.rfind('\\') {
        Some(i) if i + 1 < p.len() => &p[i + 1..],
        _ => p,
    }
}
/// The way to a folder: what each step is called, and where it leads.
pub fn crumbs(path: &str) -> Vec<(String, String)> {
    let mut v = vec![];
    let mut at = Some(path.trim_end_matches('\\').to_string());
    while let Some(p) = at {
        let up = parent(&p);
        let title = if up.is_none() { p.trim_end_matches('\\').to_string() } else { name(&p).to_string() };
        let full = if p.len() == 2 && p.ends_with(':') { format!("{p}\\") } else { p.clone() };
        v.push((title, full));
        at = up.filter(|u| u.trim_end_matches('\\') != p.trim_end_matches('\\'));
    }
    v.reverse();
    v
}
/// Where something is, seen from the folder it was searched for in: that one's name and the way down from there.
pub fn below<'a>(dir: &'a str, root: &str) -> &'a str {
    let at = root.trim_end_matches('\\').len() - name(root).len();
    Some(dir).filter(|d| within(d, root)).and_then(|d| d.get(at..)).unwrap_or(dir)
}
/// Whether `inner` is `outer` or somewhere in it. Windows does not tell capitals from small letters.
pub fn within(inner: &str, outer: &str) -> bool {
    let (i, o) = (inner.trim_end_matches('\\').to_lowercase(), outer.trim_end_matches('\\').to_lowercase());
    i == o || i.strip_prefix(&o).is_some_and(|r| r.starts_with('\\'))
}
pub fn same(a: &str, b: &str) -> bool {
    a.trim_end_matches('\\').to_lowercase() == b.trim_end_matches('\\').to_lowercase()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wrong {
    Empty,
    /// One of the signs that mean something in a path.
    Sign(char),
    /// Windows keeps these for devices.
    Reserved,
    /// A dot or a space at the end gets lost.
    End,
    Long,
}
/// What Windows would have against a name.
pub fn wrong(name: &str) -> Option<Wrong> {
    if name.trim().is_empty() || name.chars().all(|c| c == '.') {
        return Some(Wrong::Empty);
    }
    if let Some(c) = name.chars().find(|c| r#"\/:*?"<>|"#.contains(*c) || c.is_control()) {
        return Some(Wrong::Sign(c));
    }
    let first = name.split('.').next().unwrap_or("").trim_end().to_uppercase();
    let device = ["CON", "PRN", "AUX", "NUL"].contains(&first.as_str()) || (["COM", "LPT"].iter().any(|d| first.strip_prefix(d).is_some_and(|n| n.len() == 1 && "123456789".contains(n))));
    if device {
        return Some(Wrong::Reserved);
    }
    if name.ends_with(['.', ' ']) {
        return Some(Wrong::End);
    }
    (name.encode_utf16().count() > 255).then_some(Wrong::Long)
}
/// `New folder`, or `New folder (2)` when that is taken.
pub fn free(name: &str, taken: impl Fn(&str) -> bool) -> String {
    let (stem, rest) = name.split_at(stem(name));
    (1..).map(|n| if n == 1 { name.to_string() } else { format!("{stem} ({n}){rest}") }).find(|n| !taken(n)).unwrap_or_default()
}

/// The next name that begins with what is being typed. The same letter again and again goes through all of them.
pub fn jump<'a>(names: impl Iterator<Item = &'a str> + Clone, typed: &str, from: Option<usize>) -> Option<usize> {
    let mut want: String = typed.chars().map(fold).collect();
    let first = want.chars().next()?;
    let again = want.chars().all(|c| c == first);
    if again {
        want = first.into();
    }
    let hit = |n: &str| {
        let mut n = n.chars().map(fold);
        want.chars().all(|c| n.next() == Some(c))
    };
    // While a word gets longer, the one that is marked may still be the right one.
    let start = from.map_or(0, |f| f + again as usize);
    let after = names.clone().enumerate().skip(start).find(|x| hit(x.1));
    after.or_else(|| names.enumerate().find(|x| hit(x.1))).map(|x| x.0)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Deed {
    Copy,
    Move,
    Link,
}
/// What letting go of files over a folder does: within a disk they move, to another one they are copied. Ctrl, Shift
/// and Alt say otherwise. `None`: nothing to do, because they are there already or would go into themselves.
pub fn deed(files: &[String], to: &str, ctrl: bool, shift: bool, alt: bool) -> Option<Deed> {
    if files.is_empty() || files.iter().any(|f| within(to, f)) {
        return None;
    }
    let disk = |p: &str| p.chars().take(2).collect::<String>().to_lowercase();
    let what = match (ctrl, shift, alt) {
        (true, true, _) | (_, _, true) => Deed::Link,
        (true, ..) => Deed::Copy,
        (_, true, _) => Deed::Move,
        _ if files.iter().all(|f| disk(f) == disk(to)) => Deed::Move,
        _ => Deed::Copy,
    };
    // Moving something to where it is changes nothing.
    let home = files.iter().all(|f| parent(f).is_some_and(|p| same(&p, to)));
    (what != Deed::Move || !home).then_some(what)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(name: &str, folder: bool, size: u64, modified: i64) -> Entry {
        Entry { name: name.into(), folder, size, modified, ..Default::default() }
    }

    #[test]
    fn numbers_and_accents_sort_like_people_do() {
        let mut v = ["b10", "B2", "ábaco", "abacate", "b02", "_x", "10", "9", "c"];
        v.sort_by(|a, b| natural(a, b));
        assert_eq!(v, ["_x", "9", "10", "abacate", "ábaco", "B2", "b02", "b10", "c"]);
        // A total order, or sorting could go wrong.
        for a in v {
            for b in v {
                assert_eq!(natural(a, b), natural(b, a).reverse(), "{a} {b}");
            }
        }
    }
    #[test]
    fn folders_come_first_whichever_way_round() {
        let names = |by, down| {
            let mut v = vec![entry("b.txt", false, 5, 30), entry("z", true, 0, 10), entry("a.zip", false, 9, 20), entry("a", true, 0, 40), entry("c.txt", false, 5, 5)];
            Order { by, descending: down, folders_first: true }.sort(&mut v);
            v.into_iter().map(|e| e.name).collect::<Vec<_>>().join(" ")
        };
        assert_eq!(names(SortBy::Name, false), "a z a.zip b.txt c.txt");
        assert_eq!(names(SortBy::Name, true), "z a c.txt b.txt a.zip");
        assert_eq!(names(SortBy::Modified, true), "a z b.txt a.zip c.txt");
        assert_eq!(names(SortBy::Size, true), "a z a.zip b.txt c.txt");
        assert_eq!(names(SortBy::Kind, false), "a z b.txt c.txt a.zip");
    }
    #[test]
    fn extensions() {
        for (n, e) in [("a.txt", "txt"), ("a.tar.gz", "gz"), (".gitignore", ""), ("none", ""), ("end.", ""), ("Mr. Smith", ""), ("ação.PNG", "PNG")] {
            assert_eq!(ext(n), e, "{n}");
        }
        assert_eq!(entry("Foto.JPG", false, 0, 0).title(false), "Foto");
        assert_eq!(entry("v1.2", true, 0, 0).title(false), "v1.2");
        assert_eq!(entry(".env", false, 0, 0).title(false), ".env");
    }
    #[test]
    fn searching() {
        let w = words("RELATÓRIO 2026");
        assert!(fits("Relatorio-final-2026.docx", &w) && !fits("relatorio.docx", &w));
        assert!(fits("a.PNG", &words("*.png")) && !fits("a.png.txt", &words("*.png")));
        assert!(fits("anything", &words("*")) && fits("anything", &[]));
    }
    #[test]
    fn marking() {
        let mut m = Marks::new(6);
        m.only(1);
        m.stretch(4, false);
        assert_eq!((m.iter().collect::<Vec<_>>(), m.count(), m.lead), (vec![1, 2, 3, 4], 4, Some(4)));
        // The other way from the same place.
        m.stretch(0, false);
        assert_eq!(m.iter().collect::<Vec<_>>(), [0, 1]);
        m.toggle(5);
        m.stretch(4, true);
        assert_eq!(m.iter().collect::<Vec<_>>(), [0, 1, 4, 5]);
        m.toggle(0);
        assert_eq!((m.has(0), m.count()), (false, 3));
        m.all();
        assert_eq!(m.count(), 6);
        // Nothing to mark is nothing to fall over.
        let mut m = Marks::new(0);
        m.only(0);
        m.stretch(3, false);
        m.all();
        assert_eq!((m.count(), m.first()), (0, None));
    }
    #[test]
    fn marks_go_along() {
        let mut m = Marks::new(4);
        m.only(1);
        m.toggle(3);
        // The first one is gone, two new ones stand in front.
        let mut m = m.moved(5, |i| i.checked_sub(1).map(|i| i + 2));
        assert_eq!((m.iter().collect::<Vec<_>>(), m.count(), m.lead), (vec![2, 4], 2, Some(4)));
        m.grow(8);
        m.toggle(7);
        assert_eq!((m.count(), m.has(7)), (3, true));
        // Where something is that is not there any more nobody can tell.
        let m = m.moved(3, |i| (i == 2).then_some(0));
        assert_eq!((m.iter().collect::<Vec<_>>(), m.lead), (vec![0], None));
    }
    #[test]
    fn cells() {
        let f = Flow::grid(11, 420.0, (100.0, 120.0), 10.0, 60.0);
        assert_eq!((f.cols, f.rows(), f.cell.0), (4, 3, 100.0));
        assert_eq!(f.height(), 10.0 + 360.0 + 60.0);
        for i in 0..11 {
            let c = f.cell(i);
            assert_eq!(f.index(c.cx(), c.cy()), Some(i));
        }
        assert_eq!(f.index(f.cell(10).right() + 5.0, f.cell(10).cy()), None);
        assert_eq!(f.index(2.0, 50.0), None);
        assert_eq!(f.between(130.0, 249.0), 4..8);
        assert_eq!(f.between(-50.0, 5000.0), 0..11);
        assert_eq!(f.touched(rect(105.0, 5.0, 10.0, 130.0), (2.0, 2.0)), [0, 1, 4, 5]);
        // Touching the empty edge of a cell is not touching the file.
        assert_eq!(f.touched(rect(108.0, 20.0, 3.0, 10.0), (4.0, 4.0)), Vec::<usize>::new());
    }
    #[test]
    fn a_few_files_stay_together() {
        let f = Flow::grid(2, 1000.0, (100.0, 120.0), 10.0, 0.0);
        assert!(f.cell.0 < 113.0);
        // Whatever the size, there is one column at least.
        let f = Flow::grid(3, 20.0, (100.0, 120.0), 10.0, 0.0);
        assert_eq!((f.cols, f.rows()), (1, 3));
        assert_eq!(Flow::grid(0, 500.0, (100.0, 120.0), 10.0, 0.0).height(), 10.0);
    }
    #[test]
    fn walking_with_the_arrows() {
        let f = Flow::grid(10, 420.0, (100.0, 120.0), 10.0, 0.0);
        let go = |i, s| f.step(i, s, 260.0);
        assert_eq!((go(0, Step::Up), go(5, Step::Up), go(0, Step::Left)), (0, 1, 0));
        assert_eq!((go(1, Step::Down), go(6, Step::Down), go(9, Step::Down)), (5, 9, 9));
        assert_eq!((go(9, Step::Right), go(9, Step::First), go(0, Step::Last)), (9, 0, 9));
        assert_eq!((go(0, Step::PageDown), go(9, Step::PageUp)), (4, 5));
        let none = Flow::list(0, 100.0, 30.0, 4.0, 4.0, 0.0);
        assert_eq!(none.step(0, Step::Down, 100.0), 0);
    }
    #[test]
    fn the_way_down_from_where_was_searched() {
        assert_eq!(below(r"C:\Users\a\Projects\bar", r"C:\Users\a\projects\"), r"Projects\bar");
        assert_eq!(below(r"C:\Users\a", r"C:\Users\a"), "a");
        assert_eq!(below(r"C:\x\y", r"C:\"), r"C:\x\y");
        assert_eq!(below(r"D:\x", r"C:\Users"), r"D:\x");
    }
    #[test]
    fn paths() {
        assert_eq!(parent(r"C:\a\b").as_deref(), Some(r"C:\a"));
        assert_eq!(parent(r"C:\a").as_deref(), Some(r"C:\"));
        assert_eq!(parent(r"C:\"), None);
        assert_eq!(parent(r"\\pc\share\x").as_deref(), Some(r"\\pc\share"));
        assert_eq!(parent(r"\\pc\share"), None);
        assert_eq!(join(r"C:\", "x"), r"C:\x");
        assert_eq!((name(r"C:\a\b.txt"), name(r"C:\")), ("b.txt", "C:"));
        let c = crumbs(r"C:\Users\Ada");
        assert_eq!(c.iter().map(|c| c.0.as_str()).collect::<Vec<_>>(), ["C:", "Users", "Ada"]);
        assert_eq!(c.iter().map(|c| c.1.as_str()).collect::<Vec<_>>(), [r"C:\", r"C:\Users", r"C:\Users\Ada"]);
        assert_eq!(crumbs(r"\\pc\share\x").iter().map(|c| c.0.as_str()).collect::<Vec<_>>(), [r"\\pc\share", "x"]);
        assert!(within(r"c:\A\b", r"C:\a") && !within(r"C:\ab", r"C:\a") && same(r"C:\A\", r"c:\a"));
    }
    #[test]
    fn names() {
        for n in ["a", "a b.txt", ".env", "Ação (2).png", "COM10.txt", "console"] {
            assert_eq!(wrong(n), None, "{n}");
        }
        assert_eq!(wrong(" "), Some(Wrong::Empty));
        assert_eq!(wrong(".."), Some(Wrong::Empty));
        assert_eq!(wrong("a/b"), Some(Wrong::Sign('/')));
        assert_eq!(wrong("nul.txt"), Some(Wrong::Reserved));
        assert_eq!(wrong("a."), Some(Wrong::End));
        assert_eq!(wrong(&"x".repeat(256)), Some(Wrong::Long));
        assert_eq!(free("Nova pasta", |n| n == "Nova pasta"), "Nova pasta (2)");
        assert_eq!(free("a.txt", |n| ["a.txt", "a (2).txt"].contains(&n)), "a (3).txt");
    }
    #[test]
    fn typing_finds() {
        let v = ["Ada", "banana", "Bola", "bolo", "Água"];
        let j = |t, from| jump(v.iter().copied(), t, from);
        assert_eq!((j("b", None), j("b", Some(1)), j("bb", Some(2)), j("b", Some(3))), (Some(1), Some(2), Some(3), Some(1)));
        // A longer word stays where it is as long as it fits.
        assert_eq!((j("bol", Some(2)), j("bolo", Some(2)), j("ag", None), j("x", None)), (Some(2), Some(3), Some(4), None));
    }
    #[test]
    fn dropping() {
        let f = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let d = |v: &[&str], to: &str| deed(&f(v), to, false, false, false);
        assert_eq!(d(&[r"C:\a\x"], r"C:\b"), Some(Deed::Move));
        assert_eq!(d(&[r"C:\a\x"], r"D:\b"), Some(Deed::Copy));
        assert_eq!(d(&[r"C:\a\x"], r"C:\a"), None);
        assert_eq!(d(&[r"C:\a"], r"C:\a\b"), None);
        assert_eq!(deed(&f(&[r"C:\a\x"]), r"C:\a", true, false, false), Some(Deed::Copy));
        assert_eq!(deed(&f(&[r"C:\a\x"]), r"D:\", false, true, false), Some(Deed::Move));
        assert_eq!(deed(&f(&[r"C:\a\x"]), r"C:\b", false, false, true), Some(Deed::Link));
        assert_eq!(d(&[], r"C:\b"), None);
    }
    #[test]
    fn back_and_forth() {
        let f = |s: &str| Place::Folder(s.into());
        let mut t = Trail::new(Place::Home);
        t.go(f("a"));
        t.go(f("a"));
        t.go(f("b"));
        assert!(t.turn(-1) && t.turn(-1) && !t.turn(-1));
        assert_eq!(*t.here(), Place::Home);
        assert!(t.turn(1));
        t.go(f("c"));
        assert!(!t.can(1) && t.can(-2) && !t.can(-3));
    }
    #[test]
    fn every_folder_has_its_own_order() {
        let at = |s: &str| Place::Folder(s.into());
        let (a, b, name, newest) = (at(r"C:\A"), at(r"C:\b"), Sorting::default(), Sorting { by: SortBy::Modified, descending: true });
        // The first click on a title, the second one, and another title.
        assert_eq!((name.click(SortBy::Modified), newest.click(SortBy::Modified).descending, newest.click(SortBy::Name)), (newest, false, name));
        let mut s = Settings::default();
        s.arrange(&a, newest);
        assert_eq!((s.sorting(&at(r"c:\a\")), s.sorting(&b), s.sorting(&Place::Bin)), (newest, name, name));
        assert_eq!((s.order(&a).by, s.order(&b).by), (SortBy::Modified, SortBy::Name));
        s.arrange(&Place::Bin, Sorting { by: SortBy::Size, descending: false });
        s.arrange(&Place::Home, newest);
        assert_eq!(Settings::parse(&toml::to_string_pretty(&s).unwrap()), s);
        // Like all others again: nothing to remember.
        s.arrange(&a, name);
        assert_eq!(s.orders.len(), 2);
        s.arrange(&a, newest);
        s.arrange_all(&a);
        assert_eq!((s.sorting(&b), s.sorting(&Place::Bin), s.orders.len()), (newest, newest, 0));
        // What was there before every folder had its own, and what nobody can read.
        let old = Settings::parse("sort = \"modified\"\ndescending = true\n[orders]\n'c:\\x' = \"-size\"\n'c:\\y' = \"colour\"\n");
        assert_eq!((old.order, old.sorting(&at(r"C:\X")), old.sorting(&at(r"C:\Y"))), (name, Sorting { by: SortBy::Size, descending: true }, name));
    }
    #[test]
    fn settings_survive_mistakes() {
        let s = Settings::parse("layout = \"panel\"\nicon = 9000.0\nview = 7\nfolders = \"pink\"\ncolumns = [1.0, 2.0, 3000.0]\n[colors]\n\"c:\\\\a\" = \"#a78bfa\"\nb = \"nonsense\"\n");
        assert_eq!((s.layout, s.icon, s.view, s.folders.as_str()), (Layout::Panel, 192.0, View::Grid, ""));
        assert_eq!((s.columns, s.color_of(r"C:\A"), s.colors.len()), ([60.0, 60.0, 400.0], "#a78bfa", 1));
        assert_eq!(Settings::parse(&toml::to_string_pretty(&s).unwrap()), s);
        let mut all = Settings::default();
        all.colors.insert("d".into(), "accent".into());
        assert_eq!(Settings::parse(&toml::to_string_pretty(&all).unwrap()), all);
        assert_eq!(Settings::parse("not toml at all = ="), Settings::default());
    }
}
