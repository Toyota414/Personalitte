//! Menus, and the bubble that says what something is. Each has a window of its own, so that it can reach over the edge
//! of the one it belongs to.
use super::pane::{Hall, Pane};
use super::sheet::{Cx, Sheet};
use super::skin::above;
use super::view::{self, act, swatch, COLORS};
use super::{frame, Bill, Do};
use crate::state::Act;
use crate::ui::{g, Role, Ui};
use crate::win;
use smooth_compose::glass::GlassStyle;
use smooth_compose::painter::Shared;
use smooth_compose::{Backdrop, Bitmap, Glass, Layer, Shape};
use smooth_core::color::Palette;
use smooth_core::files::{self, Ground, Place, SortBy, Sorting, View};
use smooth_core::i18n::tr;
use smooth_core::pack::{self, Job, Packer};
use smooth_core::{rect, Rect};
use smooth_platform::util::hwnd;
use std::rc::Rc;
use std::time::Instant;
use windows::core::*;
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::UI::Composition::ContainerVisual;
use windows::UI::Composition::Desktop::DesktopWindowTarget;

pub struct Item {
    glyph: char,
    /// Instead of the sign: the icon of a program.
    pic: Option<Rc<Bitmap>>,
    label: String,
    /// The keys that do the same.
    key: &'static str,
    act: Do,
    bad: bool,
    /// One of several, and whether it is the one.
    on: Option<bool>,
}
pub enum Row {
    /// What is needed most, as small buttons in a line.
    Quick(Vec<(char, &'static str, Do, bool)>),
    Item(Item),
    /// Colours for these folders, and the one they have.
    Colors(Vec<String>, Option<String>),
    Gap,
}
fn item(glyph: char, label: &str, act: Do) -> Row {
    Row::Item(Item { glyph, pic: None, label: label.into(), key: "", act, bad: false, on: None })
}
impl Row {
    fn key(mut self, k: &'static str) -> Row {
        if let Row::Item(i) = &mut self {
            i.key = k;
        }
        self
    }
    fn pic(mut self, b: &Option<Rc<Bitmap>>) -> Row {
        if let Row::Item(i) = &mut self {
            i.pic = b.clone();
        }
        self
    }
    fn bad(mut self) -> Row {
        if let Row::Item(i) = &mut self {
            i.bad = true;
        }
        self
    }
    fn high(&self) -> f32 {
        match self {
            Row::Quick(_) => 42.0,
            Row::Item(_) => 34.0,
            Row::Colors(..) => 38.0,
            Row::Gap => 9.0,
        }
    }
}
fn choice(label: &str, on: bool, act: Do) -> Row {
    Row::Item(Item { glyph: g::CHECK, pic: None, label: label.into(), key: "", act, bad: false, on: Some(on) })
}
fn set(f: impl Fn(&mut files::Settings) + 'static) -> Do {
    Do::Set(Rc::new(f))
}
fn shades(h: &Hall, paths: Vec<String>) -> Row {
    let own = paths.first().and_then(|p| h.set.colors.get(&p.to_lowercase())).cloned();
    Row::Colors(paths, own)
}

/// A few words about a name, which may be a long one.
fn about(what: &str, name: &str) -> String {
    let short: String = name.chars().take(28).collect();
    format!("{what} \"{short}{}\"", if short.len() < name.len() { "…" } else { "" })
}
/// What an archiver does with these, the most usual first.
fn jobs(by: Packer, paths: &[String]) -> Vec<Row> {
    let row = |glyph, label: &str, job| item(glyph, label, Do::Pack(by, job, paths.to_vec()));
    let title = pack::title(paths);
    if paths.iter().all(|p| pack::is_archive(p)) {
        let mut v = vec![row(g::FOLDER, tr("Extract here"), Job::Here)];
        v.push(match paths {
            [_] => row(g::NEW_FOLDER, &about(tr("Extract to"), &title), Job::Apart),
            _ => row(g::NEW_FOLDER, tr("Extract each to its own folder"), Job::Apart),
        });
        if paths.len() == 1 {
            v.push(row(g::WINDOW, tr("Open the archive"), Job::Open));
        }
        return v;
    }
    let mut v: Vec<Row> = [("zip", Job::Zip), (by.own(), Job::Own)].map(|(end, job)| row(g::ZIP, &about(tr("Compress to"), &format!("{title}.{end}")), job)).into();
    if by == Packer::SevenZip {
        v.push(row(g::SETTINGS, tr("Compress…"), Job::Ask));
    }
    v
}

/// What is in a menu. Empty: there is nothing to choose.
pub fn rows(h: &Hall, pane: &Pane, b: &Bill) -> Vec<Row> {
    let t = pane.now();
    let set_now = &h.set;
    let dir = t.dir().map(str::to_string);
    let pin = |p: &str| {
        if h.pin(p).is_some() {
            item(g::UNPIN, tr("Take off the side"), Do::Unpin(p.into()))
        } else {
            item(g::PIN, tr("Pin to the side"), Do::Pin(p.into()))
        }
    };
    let mut v = match b {
        Bill::View => {
            let mut v: Vec<Row> = vec![];
            if *t.here() != Place::Home {
                v.extend([(tr("Grid"), View::Grid), (tr("List"), View::List)].map(|(l, w)| choice(l, set_now.view == w, Do::View(w))));
                v.push(Row::Gap);
                // Of this folder; the others keep theirs.
                let now = set_now.sorting(t.here());
                v.extend([SortBy::Name, SortBy::Modified, SortBy::Kind, SortBy::Size].map(|s| choice(view::sort_name(s), now.by == s, Do::Sort(if now.by == s { now } else { now.click(s) }))));
                v.push(Row::Gap);
                v.extend([(tr("Ascending"), false), (tr("Descending"), true)].map(|(l, d)| choice(l, now.descending == d, Do::Sort(Sorting { descending: d, ..now }))));
                if !set_now.orders.is_empty() {
                    v.push(item(g::SORT, tr("Use this order in all folders"), Do::SortAll));
                }
                v.push(Row::Gap);
                v.push(choice(tr("Hidden files"), set_now.hidden, set(|x| x.hidden ^= true)));
            }
            v.push(item(g::REFRESH, tr("Refresh"), Do::Refresh).key("F5"));
            v.push(item(g::BRUSH, tr("Customise"), Do::Tune));
            v
        }
        Bill::New => {
            let mut v: Vec<Row> = vec![];
            if let Some(d) = &dir {
                v.push(item(g::NEW_FOLDER, tr("Folder"), Do::NewFolder).key("Ctrl+Shift+N"));
                v.push(item(g::FILE, tr("Text file"), Do::NewFile));
                v.push(Row::Gap);
                v.push(item(g::TERMINAL, tr("Terminal here"), Do::Terminal(d.clone())));
            }
            v.push(item(g::ADD, tr("New tab"), Do::InTab(Place::Home)).key("Ctrl+T"));
            v.push(item(g::NEW_WINDOW, tr("New window"), Do::InWindow(t.here().clone())).key("Ctrl+N"));
            v
        }
        Bill::Files if *t.here() == Place::Bin => {
            vec![item(g::UNDO, tr("Put back"), Do::Restore), Row::Gap, item(g::DELETE, tr("Delete for good"), Do::Erase).key("Del").bad()]
        }
        Bill::Files => {
            let paths = t.marked();
            let one = t.one().map(|(_, e)| e);
            let mut q = vec![(g::CUT, tr("Cut"), Do::Cut, false), (g::COPY, tr("Copy"), Do::Copy, false)];
            if let (Some(p), true) = (paths.first().filter(|_| one.is_some_and(|e| e.folder)), h.paste) {
                q.push((g::PASTE, tr("Paste into it"), Do::PasteInto(p.clone()), false));
            }
            if one.is_some() {
                q.push((g::RENAME, tr("Rename"), Do::Rename, false));
            }
            q.push((g::DELETE, tr("Delete"), Do::Delete, true));
            let mut v = vec![Row::Quick(q), Row::Gap, item(g::WINDOW, tr("Open"), Do::Open).key("Enter")];
            let folders = t.marks.iter().all(|i| t.rows().get(i).is_some_and(|e| e.folder));
            if let Some(e) = one {
                let p = paths.first().cloned().unwrap_or_default();
                if e.folder {
                    let place = Place::Folder(p.clone());
                    v.push(item(g::ADD, tr("Open in a new tab"), Do::InTab(place.clone())));
                    v.push(item(g::NEW_WINDOW, tr("Open in a new window"), Do::InWindow(place)));
                    v.push(Row::Gap);
                    v.push(pin(&p));
                    v.push(item(g::TERMINAL, tr("Terminal here"), Do::Terminal(p)));
                } else {
                    v.push(item(g::OPEN_WITH, tr("Open with…"), Do::OpenWith));
                    if t.hits.is_some() {
                        v.push(item(g::FOLDER, tr("Show in folder"), Do::Reveal(p)));
                    }
                }
            }
            let archive = v.len();
            v.push(item(g::LINK, if paths.len() > 1 { tr("Copy the paths") } else { tr("Copy the path") }, Do::CopyPath(paths.clone())).key("Ctrl+Shift+C"));
            if folders {
                v.extend([Row::Gap, shades(h, paths.clone())]);
            }
            v.push(Row::Gap);
            v.push(item(g::INFO, tr("Properties"), Do::Properties(paths.clone())).key("Alt+Enter"));
            // What was searched for may lie in many places; Windows has a menu only for those in one.
            let home = paths.first().and_then(|p| files::parent(p)).or(dir);
            let home = home.filter(|d| paths.iter().all(|p| files::parent(p).is_none_or(|x| files::same(&x, d))));
            if let (Some(_), Some(first)) = (&home, h.tools.first()) {
                // The two most usual things at once, the rest with the program that does it.
                let mut add = vec![Row::Gap];
                add.extend(jobs(first.0.packer, &paths).into_iter().take(if paths.iter().all(|p| pack::is_archive(p)) { 2 } else { 1 }));
                add.extend(h.tools.iter().map(|(t, pic)| item(g::ZIP, t.packer.name(), Do::Menu(Bill::Pack(t.packer, paths.clone()))).pic(pic).key("›")));
                add.push(Row::Gap);
                v.splice(archive..archive, add);
            }
            if let Some(d) = home {
                v.push(item(g::MORE, tr("More options"), Do::More(d, paths)).key("Shift+F10"));
            }
            v
        }
        Bill::Here => match (t.here(), dir) {
            (Place::Folder(_), Some(d)) => {
                let mut v = vec![];
                if h.paste {
                    v.extend([item(g::PASTE, tr("Paste"), Do::Paste).key("Ctrl+V"), Row::Gap]);
                }
                v.push(item(g::NEW_FOLDER, tr("New folder"), Do::NewFolder).key("Ctrl+Shift+N"));
                v.push(item(g::FILE, tr("New text file"), Do::NewFile));
                v.push(item(g::TERMINAL, tr("Terminal here"), Do::Terminal(d.clone())));
                v.push(Row::Gap);
                v.push(item(g::SORT, tr("View and order"), Do::Menu(Bill::View)));
                v.push(item(g::REFRESH, tr("Refresh"), Do::Refresh).key("F5"));
                if h.undo > 0 {
                    v.push(item(g::UNDO, tr("Undo"), Do::Undo).key("Ctrl+Z"));
                }
                if h.redo > 0 {
                    v.push(item(g::REDO, tr("Redo"), Do::Redo).key("Ctrl+Y"));
                }
                v.push(Row::Gap);
                v.push(item(g::INFO, tr("Properties"), Do::Properties(vec![d.clone()])));
                v.push(item(g::NEW_WINDOW, tr("Open in Windows Explorer"), Do::Explorer(d.clone())));
                v.push(item(g::MORE, tr("More options"), Do::More(d, vec![])).key("Shift+F10"));
                v
            }
            (Place::Bin, _) if !t.all.is_empty() => vec![item(g::REFRESH, tr("Refresh"), Do::Refresh).key("F5"), item(g::DELETE, tr("Empty the recycle bin"), Do::EmptyBin).bad()],
            _ => vec![item(g::REFRESH, tr("Refresh"), Do::Refresh).key("F5"), item(g::BRUSH, tr("Customise"), Do::Tune)],
        },
        Bill::Place(p) => {
            let mut v = vec![
                item(g::WINDOW, tr("Open"), Do::Go(p.clone())),
                item(g::ADD, tr("Open in a new tab"), Do::InTab(p.clone())),
                item(g::NEW_WINDOW, tr("Open in a new window"), Do::InWindow(p.clone())),
            ];
            match p {
                Place::Folder(f) => {
                    v.push(Row::Gap);
                    v.push(pin(f));
                    v.push(item(g::LINK, tr("Copy the path"), Do::CopyPath(vec![f.clone()])));
                    if h.disk(f).is_none() {
                        v.extend([Row::Gap, shades(h, vec![f.clone()])]);
                    }
                    v.push(Row::Gap);
                    v.push(item(g::INFO, tr("Properties"), Do::Properties(vec![f.clone()])));
                    v.push(item(g::MORE, tr("More options"), Do::More(files::parent(f).unwrap_or_else(|| f.clone()), vec![f.clone()])));
                }
                Place::Bin => v.extend([Row::Gap, item(g::DELETE, tr("Empty the recycle bin"), Do::EmptyBin).bad()]),
                Place::Home => {}
            }
            v
        }
        Bill::File(f) => vec![
            item(g::WINDOW, tr("Open"), Do::File(f.clone())),
            item(g::FOLDER, tr("Show in folder"), Do::Reveal(f.clone())),
            Row::Gap,
            item(g::LINK, tr("Copy the path"), Do::CopyPath(vec![f.clone()])),
            item(g::INFO, tr("Properties"), Do::Properties(vec![f.clone()])),
        ],
        Bill::Pack(by, paths) => jobs(*by, paths),
        Bill::With(f) => {
            let mut v: Vec<Row> = h.openers.iter().enumerate().map(|(i, (o, pic))| item(g::OPEN_WITH, &o.name, Do::OpenBy(f.clone(), i)).pic(pic)).collect();
            v.extend([Row::Gap, item(g::MORE, tr("Another program…"), Do::OpenAny(f.clone()))]);
            v
        }
        Bill::Tab(i) => {
            let place = pane.tabs.get(*i).map(|t| t.here().clone()).unwrap_or_default();
            let mut v = vec![item(g::ADD, tr("The same in a new tab"), Do::InTab(place.clone())), item(g::NEW_WINDOW, tr("The same in a new window"), Do::InWindow(place)), Row::Gap];
            v.push(item(g::CLOSE, tr("Close the tab"), Do::CloseTab(*i)).key("Ctrl+W"));
            if pane.tabs.len() > 1 {
                v.push(item(g::CLOSE, tr("Close the others"), Do::OnlyTab(*i)));
            }
            v
        }
    };
    while v.last().is_some_and(|r| matches!(r, Row::Gap)) {
        v.pop();
    }
    v
}

const PAD: f32 = 7.0;
/// Room for the shadow around the glass.
const AIR: f32 = 26.0;

fn size(sh: &Shared, rows: &[Row]) -> (f32, f32) {
    let wide = |s: &str, size: f32| if s.is_empty() { 0.0 } else { sh.measure(s, size, 400, None).0 };
    let w = rows.iter().map(|r| match r {
        Row::Quick(b) => b.len() as f32 * 44.0,
        Row::Item(i) => 40.0 + wide(&i.label, 13.0) + 14.0 + if i.key.is_empty() { 0.0 } else { 26.0 + wide(i.key, 11.5) },
        Row::Colors(..) => COLORS.len() as f32 * 27.0,
        Row::Gap => 0.0,
    });
    (w.fold(196.0, f32::max).min(420.0).ceil() + 2.0 * PAD, rows.iter().map(Row::high).sum::<f32>() + 2.0 * PAD)
}
/// `first`: the place the keyboard is at when nothing else says so.
fn draw(ui: &mut Ui, rows: &[Row], round: f32) -> f32 {
    let c = ui.c;
    let mut a = rect(PAD, PAD, ui.p.size.0 - 2.0 * PAD, 1e4);
    for row in rows {
        let r = a.cut_top(row.high());
        match row {
            Row::Gap => ui.p.fill(rect(r.x + 9.0, r.cy() - 0.5, r.w - 18.0, 1.0), 0.0, c.line),
            Row::Quick(b) => {
                for ((glyph, label, d, bad), cell) in b.iter().zip(r.columns(b.len(), 2.0)) {
                    ui.p.icon(*glyph, cell, 16.0, if *bad { c.bad } else { c.text.alpha(0.9) });
                    ui.spot(cell.inset(0.0, 1.0), label, 11.0 * round, act(d.clone())).tip = Some(label.to_string());
                }
            }
            Row::Colors(paths, own) => {
                for (name, cell) in COLORS.iter().zip(r.columns(COLORS.len(), 0.0)) {
                    let on = own.as_deref() == Some(name) || own.is_none() && name.is_empty();
                    // The first one means: like all others.
                    let to = (!name.is_empty()).then(|| name.to_string());
                    swatch(ui, cell, name, on, act(Do::Color(paths.clone(), to)));
                }
            }
            Row::Item(i) => {
                let ink = if i.bad { c.bad } else { c.text };
                let icon = rect(r.x + 10.0, r.y, 18.0, r.h);
                match i.on {
                    _ if i.pic.is_some() => i.pic.iter().for_each(|b| ui.p.image(b, icon.center(17.0, 17.0), 0.0, 1.0)),
                    Some(true) => ui.p.icon(i.glyph, icon, 13.0, c.accent),
                    Some(false) => {}
                    None => ui.p.icon(i.glyph, icon, 14.0, if i.bad { c.bad } else { c.dim }),
                }
                let mut b = rect(r.x + 40.0, r.y, r.w - 52.0, r.h);
                if !i.key.is_empty() {
                    let w = ui.p.measure(i.key, 11.5, 400);
                    ui.right(i.key, b.cut_right(w + 2.0), 11.5, 400, c.faint);
                    b.cut_right(12.0);
                }
                ui.text(&i.label, b, 13.0, 400, ink);
                let s = ui.spot(r, &i.label, 11.0 * round, act(i.act.clone()));
                if let Some(on) = i.on {
                    s.role = Role::Radio(on);
                }
            }
        }
    }
    a.y + PAD
}

/// Where something that belongs to a point or a button goes, in pixels of the desktop.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Anchor {
    Point(f32, f32),
    /// Under a button, or above it.
    Under(Rect),
}
/// Its corner, and the point of it that stays while it grows.
fn place(a: Anchor, (w, h): (f32, f32), room: Rect, gap: f32) -> (Rect, (f32, f32)) {
    let (x, y, left, up) = match a {
        Anchor::Point(x, y) => (x, y, x + w > room.right(), y + h > room.bottom()),
        Anchor::Under(r) => (
            if r.x + w > room.right() { r.right() } else { r.x },
            if r.bottom() + gap + h > room.bottom() { r.y - gap } else { r.bottom() + gap },
            r.x + w > room.right(),
            r.bottom() + gap + h > room.bottom(),
        ),
    };
    let at = rect(if left { x - w } else { x }, if up { y - h } else { y }, w, h);
    let at = rect(at.x.min(room.right() - w).max(room.x), at.y.min(room.bottom() - h).max(room.y), w, h);
    (at, (left as u8 as f32, up as u8 as f32))
}

/// Glass in a window of its own.
struct Bare {
    win: isize,
    _target: DesktopWindowTarget,
    glass: Glass,
    holder: ContainerVisual,
    /// Of the glass in its window, in pixels.
    at: Rect,
}
impl Bare {
    fn new(cx: &Cx, on_screen: Rect, radius: f32, through: bool) -> Result<Bare> {
        let air = (AIR * cx.k).round();
        let whole = on_screen.inset(-air, -air);
        let win = frame::pop(whole.x as i32, whole.y as i32, whole.w as i32, whole.h as i32, through)?;
        let make = || -> Result<Bare> {
            let c = &cx.gfx.compositor;
            let target = unsafe { c.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(hwnd(win), false)? };
            let glass = Glass::new(cx.gfx, (whole.w, whole.h))?;
            let (style, pal) = style(cx)?;
            glass.style(&style, &pal)?;
            target.SetRoot(&glass.root)?;
            let holder = c.CreateContainerVisual()?;
            glass.content.Children()?.InsertAtTop(&holder)?;
            let at = rect(air, air, on_screen.w, on_screen.h);
            glass.pin(&holder, at.w, at.h)?;
            glass.move_to(Shape { rect: at, radius }, None)?;
            Ok(Bare { win, _target: target, glass, holder, at })
        };
        make().inspect_err(|_| win::destroy(win))
    }
    fn show(&self, cx: &Cx, from: (f32, f32)) -> Result<()> {
        win::visible(self.win, true);
        win::raise(self.win);
        self.glass.pop_in((self.at.x + self.at.w * from.0, self.at.y + self.at.h * from.1), cx.motion.popover())
    }
}
impl Drop for Bare {
    fn drop(&mut self) {
        win::destroy(self.win);
    }
}
/// Menus are of glass only if their windows are.
fn style(cx: &Cx) -> Result<(GlassStyle, Palette)> {
    let p = above(&cx.hall.st.pal);
    let clear = cx.hall.set.ground == Ground::Glass && cx.hall.st.look.transparency;
    let thin = p.solid.alpha(1.0 - cx.hall.set.clear * 0.55);
    let pal = if clear { Palette { tint: (thin, thin), ..p } } else { p };
    Ok((GlassStyle::new(cx.gfx, if clear { Backdrop::Live } else { Backdrop::Solid }, cx.k, 0.7)?, pal))
}

pub struct Pop {
    bare: Bare,
    sheet: Sheet,
    /// The window it belongs to.
    pub owner: isize,
    focus: Option<usize>,
    k: f32,
    gone: Option<Instant>,
}
impl Pop {
    pub fn open(cx: &Cx, owner: isize, rows: Vec<Row>, at: Anchor) -> Result<Pop> {
        let (w, h) = size(&cx.gfx.shared, &rows);
        let round = cx.hall.set.round;
        let point = match at {
            Anchor::Point(x, y) => (x, y),
            Anchor::Under(r) => (r.cx(), r.cy()),
        };
        let (room, _) = frame::screen(point.0 as i32, point.1 as i32);
        let (r, from) = place(at, ((w * cx.k).round(), (h * cx.k).round()), room, (6.0 * cx.k).round());
        let bare = Bare::new(cx, rect(r.x.round(), r.y.round(), r.w, r.h), 18.0 * round * cx.k, false)?;
        let mut sheet = Sheet::new(cx, &bare.holder)?;
        sheet.paint(cx, rect(0.0, 0.0, w, h), true, &|ui, _| draw(ui, &rows, round))?;
        bare.show(cx, from)?;
        Ok(Pop { bare, sheet, owner, focus: None, k: cx.k, gone: None })
    }
    pub fn win(&self) -> isize {
        self.bare.win
    }
    /// Whether a point of the window is on the menu, and not in the shadow around it.
    pub fn on_glass(&self, x: i32, y: i32) -> bool {
        self.bare.at.contains(x as f32, y as f32)
    }
    fn at(&self, x: i32, y: i32) -> Option<usize> {
        let (x, y) = ((x as f32 - self.bare.at.x) / self.k, (y as f32 - self.bare.at.y) / self.k);
        let (x, y) = self.sheet.local(x, y)?;
        self.sheet.hit(x, y)
    }
    /// The pointer is here, in pixels of the window.
    pub fn point(&mut self, cx: &Cx, at: Option<(i32, i32)>) -> Result<()> {
        let cx = &Cx { k: self.k, ..*cx };
        let i = at.and_then(|(x, y)| self.at(x, y));
        self.focus = i;
        self.sheet.hover(cx, i)
    }
    /// Up and down with the keyboard.
    pub fn step(&mut self, cx: &Cx, by: isize) -> Result<()> {
        let cx = &Cx { k: self.k, ..*cx };
        let n = self.sheet.out.spots.len() as isize;
        if n > 0 {
            let i = self.focus.map_or(if by > 0 { 0 } else { n - 1 }, |i| (i as isize + by).rem_euclid(n));
            self.focus = Some(i as usize);
        }
        self.sheet.hover(cx, self.focus)
    }
    /// What the place under the pointer or the keyboard does.
    pub fn chosen(&self) -> Option<Do> {
        match &self.sheet.spot(self.focus?)?.act {
            Act::Files(d) => Some(d.clone()),
            _ => None,
        }
    }
    pub fn close(&mut self, cx: &Cx) {
        let time = cx.motion.content_out();
        let _ = self.bare.glass.pop_out(time);
        self.gone = Some(Instant::now() + time);
    }
    /// When it is gone for good.
    pub fn gone(&self) -> Option<Instant> {
        self.gone
    }
}

/// Says what something is. It takes no clicks.
pub struct Bubble {
    bare: Bare,
    _text: Layer,
    gone: Option<Instant>,
}
impl Bubble {
    /// Under or above `at`, in pixels of the desktop.
    pub fn open(cx: &Cx, said: String, at: Rect) -> Result<Bubble> {
        let sh = &cx.gfx.shared;
        let lines: Vec<&str> = said.lines().collect();
        const ROW: f32 = 18.0;
        let wide = |s: &str| sh.measure(s, 12.0, 400, None).0;
        let w = lines.iter().map(|l| wide(l)).fold(0.0, f32::max).min(460.0).ceil() + 24.0;
        let h = lines.len() as f32 * ROW + 14.0;
        let (room, _) = frame::screen(at.cx() as i32, at.cy() as i32);
        let size = ((w * cx.k).round(), (h * cx.k).round());
        let (r, from) = place(Anchor::Under(rect(at.cx() - size.0 / 2.0, at.y, size.0, at.h)), size, room, (7.0 * cx.k).round());
        let bare = Bare::new(cx, rect(r.x.round(), r.y.round(), r.w, r.h), 12.0 * cx.hall.set.round * cx.k, true)?;
        let text = cx.gfx.layer()?;
        let c = cx.hall.st.pal;
        text.paint(w, h, cx.k, |p| {
            for (i, l) in lines.iter().enumerate() {
                let r = rect(12.0, 7.0 + i as f32 * ROW, w - 24.0, ROW);
                let (weight, ink) = if i == 0 && lines.len() > 1 { (600, c.text) } else { (400, if i == 0 { c.text } else { c.dim }) };
                p.text(l, r, Ui::style(12.0, weight, ink, smooth_compose::Align::Left));
            }
        })?;
        bare.holder.Children()?.InsertAtTop(&text.visual)?;
        bare.show(cx, (0.5, from.1))?;
        Ok(Bubble { bare, _text: text, gone: None })
    }
    pub fn close(&mut self, cx: &Cx) {
        let time = cx.motion.content_out();
        let _ = self.bare.glass.pop_out(time);
        self.gone = Some(Instant::now() + time);
    }
    pub fn gone(&self) -> Option<Instant> {
        self.gone
    }
}

/// The menu as a picture, for looking at it without a window.
pub fn paint(ui: &mut Ui, h: &Hall, pane: &Pane, b: &Bill, at: (f32, f32)) {
    let rows = rows(h, pane, b);
    let (w, high) = size(ui.p.shared(), &rows);
    let r = rect(at.0, at.1, w, high);
    let p = above(&h.st.pal);
    ui.p.fill(r, 18.0 * h.set.round, p.solid);
    ui.p.stroke(r, 18.0 * h.set.round, 1.0, p.rim);
    let (st, ctx) = (ui.st, ui.ctx);
    ui.p.inner(r, |q| {
        let mut ui = Ui::new(q, st, ctx);
        draw(&mut ui, &rows, h.set.round);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stays_on_the_screen() {
        let room = rect(100.0, 0.0, 1000.0, 700.0);
        let at = |a| place(a, (200.0, 300.0), room, 6.0);
        assert_eq!(at(Anchor::Point(300.0, 100.0)), (rect(300.0, 100.0, 200.0, 300.0), (0.0, 0.0)));
        // Near the corner it opens to the other side.
        assert_eq!(at(Anchor::Point(1050.0, 650.0)), (rect(850.0, 350.0, 200.0, 300.0), (1.0, 1.0)));
        // A button on the right: their right edges meet.
        assert_eq!(at(Anchor::Under(rect(1040.0, 10.0, 40.0, 30.0))), (rect(880.0, 46.0, 200.0, 300.0), (1.0, 0.0)));
        assert_eq!(at(Anchor::Under(rect(300.0, 600.0, 40.0, 30.0))).0, rect(300.0, 294.0, 200.0, 300.0));
        // Larger than all the room there is.
        assert_eq!(place(Anchor::Point(500.0, 500.0), (2000.0, 900.0), room, 6.0).0, rect(100.0, 0.0, 2000.0, 900.0));
    }
}
