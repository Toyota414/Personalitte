//! What hands do: the mouse and the keyboard.
use super::frame::{self, Cursor};
use super::house::{House, Tick};
use super::pop::Anchor;
use super::sheet::RAIL;
use super::skin::{Hit, Part};
use super::view::{Col, Scene};
use super::{drag, Bill, Do, Knob};
use crate::state::{Act, Field, Slide};
use crate::win::{self, Button};
use smooth_core::edit::{Move, TextBox};
use smooth_core::files::{self, Deed, Marks, Place, Settings, Step, View};
use smooth_core::{rect, Rect};
use smooth_platform::clipboard;
use std::time::{Duration, Instant};
use windows::Win32::UI::Input::KeyboardAndMouse::*;

/// What is under the pointer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Over {
    pub win: isize,
    pub hit: Hit,
    /// The file there.
    pub row: Option<usize>,
}

/// What a button that is down is about.
pub enum Grab {
    None,
    /// What a place does happens when the button is let go there.
    Spot {
        win: isize,
        hit: Hit,
        button: Button,
        at: (f32, f32),
    },
    Slide {
        win: isize,
        part: Part,
        spot: usize,
        knob: Knob,
    },
    /// The mark at the edge of a list, held this far below its top.
    Thumb {
        win: isize,
        part: Part,
        dy: f32,
    },
    Text {
        win: isize,
        field: Field,
    },
    File {
        win: isize,
        i: usize,
        at: (f32, f32),
        late: Late,
    },
    /// A frame around files, from this point of the list to the pointer. What was marked before stays so.
    Band {
        win: isize,
        from: (f32, f32),
        at: (f32, f32),
        base: Marks,
    },
    /// The edge of the side.
    Side {
        win: isize,
        dx: f32,
    },
    /// The left edge of a column.
    Column {
        win: isize,
        i: usize,
        x: f32,
        w: f32,
    },
    /// The right or middle button, on a file or on nothing.
    Ground {
        button: Button,
        row: Option<usize>,
    },
    /// Files are on their way to somewhere else.
    Out,
}
impl Grab {
    pub fn free(&self) -> bool {
        matches!(self, Grab::None)
    }
}
/// What a click on a file still does when nothing was dragged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Late {
    Nothing,
    /// It becomes the only one that is marked.
    Only,
    /// It is not marked any more.
    Off,
    Open,
}

/// Where something that is dragged would go.
#[derive(Clone, Debug, PartialEq)]
enum Landing {
    Nowhere,
    /// Into the folder that is shown.
    Here(Place),
    /// Into a folder in the list.
    Row(usize, String),
    Spot(Hit, Place),
    Tab(Hit, usize),
    /// Folders that are put on the side.
    Side,
}

/// The pointer has to move this far before something is dragged.
const SLACK: f32 = 4.0;
/// How far one step of the wheel goes.
const NOTCH: f32 = 96.0;
/// How long something has to be held over a folder for it to open.
const SPRING: u64 = 900;

fn far(a: (f32, f32), b: (f32, f32)) -> bool {
    (a.0 - b.0).abs().max((a.1 - b.1).abs()) > SLACK
}
fn between(a: (f32, f32), b: (f32, f32)) -> Rect {
    rect(a.0.min(b.0), a.1.min(b.1), (a.0 - b.0).abs(), (a.1 - b.1).abs())
}

impl House {
    fn unit(&self, n: usize, x: i32, y: i32) -> (f32, f32) {
        let k = self.rooms[n].skin.k;
        (x as f32 / k, y as f32 / k)
    }
    pub fn scene(&self, n: usize) -> Scene<'_> {
        let r = &self.rooms[n];
        Scene { hall: &self.hall, pane: &r.pane, plan: &r.skin.plan }
    }
    /// A place of a window in pixels of the desktop.
    pub fn on_desktop(&self, n: usize, r: Rect) -> Rect {
        let k = self.rooms[n].skin.k;
        let (x, y) = frame::on_desktop(self.rooms[n].win, (r.x * k).round() as i32, (r.y * k).round() as i32);
        rect(x as f32, y as f32, r.w * k, r.h * k)
    }

    // The pointer.

    pub fn moved(&mut self, w: isize, x: i32, y: i32) {
        if self.pop.as_ref().is_some_and(|p| p.win() == w) {
            let cx = super::sheet::Cx { gfx: &self.gfx, hall: &self.hall, motion: self.motion, k: 1.0 };
            let _ = self.pop.as_mut().unwrap().point(&cx, Some((x, y)));
            return;
        }
        let Some(n) = self.room(w) else { return };
        let (x, y) = self.unit(n, x, y);
        self.pointer = Some((w, x, y));
        if self.grab.free() {
            self.point(n, x, y);
        } else {
            self.pull(n, x, y);
        }
    }
    pub fn left(&mut self, w: isize) {
        if self.pop.as_ref().is_some_and(|p| p.win() == w) {
            let cx = super::sheet::Cx { gfx: &self.gfx, hall: &self.hall, motion: self.motion, k: 1.0 };
            let _ = self.pop.as_mut().unwrap().point(&cx, None);
            return;
        }
        if self.pointer.is_some_and(|p| p.0 == w) && self.grab.free() {
            self.pointer = None;
            self.hush();
            if let Some(n) = self.room(w) {
                self.rest(n);
            }
        }
    }
    /// Nothing in a window is under the pointer.
    fn rest(&mut self, n: usize) {
        self.over = None;
        let (cx, r) = self.stage(n);
        let _ = r.skin.hover(&cx, None);
        let _ = r.skin.row(&cx, None, 0.0);
        for p in [Part::Side, Part::Body, Part::Tune] {
            if let Some(s) = r.skin.sheet_mut(p) {
                let _ = s.hold(&cx, false);
            }
        }
    }
    /// The edge between the side and the files, or that of a column, if the pointer is on one.
    fn edge(&self, n: usize, x: f32, y: f32) -> Option<(Option<usize>, f32)> {
        let r = &self.rooms[n];
        if r.pane.ask.is_some() {
            return None;
        }
        let p = &r.skin.plan;
        if let Some(s) = p.side.filter(|s| x >= s.right() + 1.0 && x <= p.main.x - 1.0 && y >= s.y && y <= s.bottom()) {
            return Some((None, x - s.right()));
        }
        let h = p.head.filter(|h| h.contains(x, y))?;
        let v = self.scene(n).columns(h.w - 4.0);
        let (c, _) = v.iter().skip(1).find(|(_, c)| (h.x + 2.0 + c.x - x).abs() <= 4.0)?;
        let i = [Col::Modified, Col::Kind, Col::Size].iter().position(|x| x == c)?;
        Some((Some(i), self.hall.set.columns[i]))
    }
    /// Show what is under the pointer.
    pub fn point(&mut self, n: usize, x: f32, y: f32) {
        let win = self.rooms[n].win;
        if self.pop.is_some() {
            return;
        }
        let hit = self.rooms[n].skin.at(x, y);
        let edge = self.edge(n, x, y).is_some();
        let s = self.scene(n);
        let r = &self.rooms[n];
        let flow = s.flow();
        let row = hit.filter(|h| h.part == Part::Body && h.spot.is_none() && !edge).and_then(|h| r.skin.index(&flow, h.x, h.y));
        let field = hit.and_then(|h| r.skin.spot(h)).is_some_and(|s| matches!(s.act, Act::Field(_)));
        frame::cursor(if edge {
            Cursor::Sides
        } else if field {
            Cursor::Text
        } else {
            Cursor::Arrow
        });
        let place = row.map(|i| s.under(&flow, i));
        let now = hit.map(|hit| Over { win, hit, row });
        let id = |o: &Over| (o.win, o.hit.part, o.hit.spot, o.row);
        let same = self.over.as_ref().map(id) == now.as_ref().map(id) && now.is_some();
        self.over = now;
        // The mark at the edge shows itself while the pointer is near.
        let (cx, r) = self.stage(n);
        for p in [Part::Side, Part::Body, Part::Tune] {
            if let Some(s) = r.skin.sheet_mut(p) {
                let near = s.area.contains(x, y) && x >= s.area.right() - RAIL && s.limit() > 0.0;
                let _ = s.hold(&cx, near);
            }
        }
        if same {
            return;
        }
        let _ = r.skin.hover(&cx, hit);
        let _ = r.skin.row(&cx, place.map(|p| p.0), place.map_or(0.0, |p| p.1));
        self.hush();
        self.later(Tick::Tip, 700);
    }
    /// The pointer has rested: say what it is on.
    pub fn tip(&mut self) {
        let Some(o) = self.over.filter(|_| self.grab.free() && self.pop.is_none()) else { return };
        let Some(n) = self.room(o.win) else { return };
        let r = &self.rooms[n];
        let (text, at) = match (r.skin.spot(o.hit), o.row) {
            (Some(s), _) => (s.tip.clone(), s.r),
            (_, Some(i)) => {
                let s = self.scene(n);
                (s.about(i), s.under(&s.flow(), i).0)
            }
            _ => return,
        };
        let Some(text) = text else { return };
        let at = self.on_desktop(n, r.skin.outside(o.hit.part, at));
        let (cx, _) = self.stage(n);
        self.bubble = super::pop::Bubble::open(&cx, text, at).ok();
    }

    // Buttons.

    pub fn pressed(&mut self, w: isize, b: Button, x: i32, y: i32, twice: bool) {
        self.hush();
        if let Some(p) = &self.pop {
            if p.win() == w {
                if p.chosen().is_none() && !p.on_glass(x, y) {
                    self.close_pop();
                }
                return;
            }
            self.close_pop();
            // The click that puts a menu away does nothing else.
            if b == Button::Left {
                return;
            }
        }
        let Some(n) = self.room(w) else { return };
        if !self.grab.free() {
            return;
        }
        self.enter(w);
        let (x, y) = self.unit(n, x, y);
        self.pointer = Some((w, x, y));
        win::capture(Some(w));
        let field = |h: &House| match h.rooms[n].skin.at(x, y).and_then(|p| h.rooms[n].skin.spot(p)).map(|s| s.act.clone()) {
            Some(Act::Field(f)) => Some(f),
            _ => None,
        };
        if self.field().is_some() && field(self) != self.field() {
            self.end_writing();
            self.settle();
        }
        self.point(n, x, y);
        let hit = self.rooms[n].skin.at(x, y);
        if b != Button::Left {
            let row = self.over.and_then(|o| o.row);
            self.grab = match hit.filter(|h| h.spot.is_some()) {
                Some(hit) => Grab::Spot { win: w, hit, button: b, at: (x, y) },
                None => Grab::Ground { button: b, row },
            };
            if let (Some(i), Button::Right) = (row, b) {
                let t = self.rooms[n].pane.now_mut();
                if !t.marks.has(i) {
                    t.marks.only(i);
                    self.marked(n);
                }
            }
            return;
        }
        // The mark at the edge of a list.
        for part in [Part::Side, Part::Body, Part::Tune] {
            let Some(s) = self.rooms[n].skin.sheet(part) else { continue };
            if let Some(dy) = s.grip(x, y) {
                self.grab = Grab::Thumb { win: w, part, dy };
                return;
            }
        }
        match self.edge(n, x, y) {
            Some((None, dx)) => return self.grab = Grab::Side { win: w, dx },
            Some((Some(i), width)) => return self.grab = Grab::Column { win: w, i, x, w: width },
            None => {}
        }
        let Some(hit) = hit else { return };
        if let Some(i) = hit.spot {
            match self.rooms[n].skin.spot(hit).map(|s| s.act.clone()) {
                Some(Act::Field(f)) => {
                    self.write(n, f);
                    self.settle();
                    if twice {
                        if let Some(t) = self.hall.st.drafts.get_mut(&f) {
                            t.select_all();
                        }
                        self.dirty(n, Part::Top.bit() | Part::Body.bit());
                    } else {
                        self.place_caret(n, f, x, win::held(VK_SHIFT));
                    }
                    self.grab = Grab::Text { win: w, field: f };
                }
                Some(Act::Slide(Slide::Files(knob))) => {
                    self.grab = Grab::Slide { win: w, part: hit.part, spot: i, knob };
                    self.pull(n, x, y);
                }
                _ => {
                    let (cx, r) = self.stage(n);
                    let _ = r.skin.press(&cx, hit, true);
                    self.grab = Grab::Spot { win: w, hit, button: b, at: (x, y) };
                }
            }
            return;
        }
        if hit.part == Part::Body {
            self.press_file(n, hit, (x, y), twice);
        }
    }
    fn press_file(&mut self, n: usize, hit: Hit, at: (f32, f32), twice: bool) {
        let win = self.rooms[n].win;
        let (ctrl, shift) = (win::held(VK_CONTROL), win::held(VK_SHIFT));
        let one = self.hall.set.one_click;
        let row = self.over.and_then(|o| o.row);
        let t = self.rooms[n].pane.now_mut();
        let Some(i) = row else {
            let base = if ctrl || shift { t.marks.clone() } else { Marks::new(t.rows().len()) };
            if !(ctrl || shift) && t.marks.count() > 0 {
                t.marks.none();
                self.marked(n);
            }
            self.grab = Grab::Band { win, from: (hit.x, hit.y), at, base };
            return;
        };
        if twice && !ctrl && !shift {
            self.grab = Grab::None;
            win::capture(None);
            return self.act(n, Do::Open);
        }
        let was = t.marks.has(i);
        let late = match (shift, ctrl) {
            (true, _) => {
                t.marks.stretch(i, ctrl);
                Late::Nothing
            }
            (_, true) if was => Late::Off,
            (_, true) => {
                t.marks.toggle(i);
                Late::Nothing
            }
            _ if was && t.marks.count() > 1 => Late::Only,
            _ => {
                t.marks.only(i);
                if one {
                    Late::Open
                } else {
                    Late::Nothing
                }
            }
        };
        self.marked(n);
        self.grab = Grab::File { win, i, at, late };
    }
    /// The pointer moves while a button is down.
    fn pull(&mut self, n: usize, x: f32, y: f32) {
        let me = self.rooms[n].win;
        match &mut self.grab {
            Grab::Spot { win, hit, button: Button::Left, at } if *win == me && far(*at, (x, y)) => {
                let hit = *hit;
                // The address is as good a place to move a window by as the free room next to it.
                if matches!(self.rooms[n].skin.spot(hit).map(|s| &s.act), Some(Act::Files(Do::Address))) {
                    self.grab = Grab::None;
                    let (cx, r) = self.stage(n);
                    let _ = r.skin.press(&cx, hit, false);
                    self.rest(n);
                    frame::carry(me);
                }
            }
            Grab::Slide { win, part, spot, knob } if *win == me => {
                let (part, spot, knob) = (*part, *spot, *knob);
                let Some(r) = self.rooms[n].skin.sheet(part).and_then(|s| s.spot(spot)).map(|s| self.rooms[n].skin.outside(part, s.r)) else { return };
                // The end of the bar is round, and its middle is what follows the pointer.
                let v = ((x - r.x - r.h / 2.0) / (r.w - r.h).max(1.0)).clamp(0.0, 1.0);
                self.change(move |s| match knob {
                    Knob::Icon => s.icon = (Settings::ICON.0 + v * (Settings::ICON.1 - Settings::ICON.0)).round(),
                    Knob::Round => s.round = (v * 20.0).round() / 20.0,
                    Knob::Clear => s.clear = (v * 16.0).round() / 20.0,
                });
            }
            Grab::Thumb { win, part, dy } if *win == me => {
                let (part, dy) = (*part, *dy);
                let (cx, r) = self.stage(n);
                let Some(to) = r.skin.sheet(part).map(|s| s.at_mark(y - dy)) else { return };
                let _ = r.skin.scroll(&cx, &r.pane, part, to, None);
            }
            Grab::Text { win, field } if *win == me => {
                let f = *field;
                self.place_caret(n, f, x, true);
            }
            Grab::File { win, at, .. } if *win == me && far(*at, (x, y)) => self.take_out(n),
            Grab::Band { win, at, .. } if *win == me => {
                *at = (x, y);
                self.band(n);
                self.near_edge(n, y);
            }
            Grab::Side { win, dx } if *win == me => {
                let dx = *dx;
                let Some(s) = self.rooms[n].skin.plan.side else { return };
                let w = x - dx - s.x;
                self.change(move |c| c.side_width = w.clamp(Settings::SIDE.0, Settings::SIDE.1));
            }
            Grab::Column { win, i, x: from, w } if *win == me => {
                let (i, w) = (*i, *w + *from - x);
                self.change(move |c| c.columns[i] = w.clamp(60.0, 400.0));
            }
            _ => {}
        }
    }
    /// Mark what is in the frame.
    fn band(&mut self, n: usize) {
        let Grab::Band { from, at, base, .. } = &self.grab else { return };
        let Some(s) = self.rooms[n].skin.sheet(Part::Body) else { return };
        let a = s.area;
        let end = (at.0.clamp(a.x, a.right()) - a.x, at.1.clamp(a.y, a.bottom()) - a.y + s.scroll);
        let r = between(*from, end);
        let mut m = base.clone();
        let scene = self.scene(n);
        let flow = scene.flow();
        let inset = if flow.cols > 1 { (10.0, 10.0) } else { (0.0, 3.0) };
        let v = flow.touched(r, inset);
        for i in &v {
            // With Ctrl what was marked is so no more.
            m.set(*i, !base.has(*i));
        }
        m.lead = v.last().copied().or(m.lead);
        let changed = m != self.rooms[n].pane.now().marks;
        let (cx, room) = self.stage(n);
        let _ = room.skin.band(&cx, Some(r));
        if changed {
            room.pane.now_mut().marks = m;
            self.dirty(n, Part::Body.bit() | Part::Isle.bit());
        }
    }
    /// Scroll on while something is held near the end of the list.
    fn near_edge(&mut self, n: usize, y: f32) {
        if self.pace(n, y) != 0.0 {
            self.after(Tick::Roll, 16);
        } else {
            self.cancel(Tick::Roll);
        }
    }
    fn pace(&self, n: usize, y: f32) -> f32 {
        const NEAR: f32 = 34.0;
        let Some(s) = self.rooms[n].skin.sheet(Part::Body).filter(|s| s.limit() > 0.0) else { return 0.0 };
        let a = s.area;
        let v = if y < a.y + NEAR { y - a.y - NEAR } else { (y - a.bottom() + NEAR).max(0.0) };
        let end = if v < 0.0 { s.scroll <= 0.0 } else { s.scroll >= s.limit() };
        if end {
            0.0
        } else {
            (v * 0.42).clamp(-26.0, 26.0)
        }
    }
    pub fn roll(&mut self) {
        let Some((w, _, y)) = self.pointer else { return };
        let Some(n) = self.room(w).filter(|_| matches!(self.grab, Grab::Band { .. }) || self.held.is_some()) else { return };
        let by = self.pace(n, y);
        if by != 0.0 {
            let (cx, r) = self.stage(n);
            let to = r.skin.sheet(Part::Body).map_or(0.0, |s| s.scroll) + by;
            let _ = r.skin.scroll(&cx, &r.pane, Part::Body, to, None);
            self.band(n);
            self.later(Tick::Roll, 16);
        }
    }

    pub fn released(&mut self, w: isize, b: Button, x: i32, y: i32) {
        if let Some(p) = self.pop.as_ref().filter(|p| p.win() == w) {
            let (d, owner) = (p.chosen(), p.owner);
            if let Some(d) = d.filter(|_| b != Button::Middle) {
                self.close_pop();
                if let Some(n) = self.room(owner) {
                    self.act(n, d);
                }
            }
            return;
        }
        let Some(n) = self.room(w) else { return };
        let mine = match &self.grab {
            Grab::None | Grab::Out => return,
            Grab::Spot { button, .. } | Grab::Ground { button, .. } => *button == b,
            _ => b == Button::Left,
        };
        if !mine {
            return;
        }
        let grab = std::mem::replace(&mut self.grab, Grab::None);
        win::capture(None);
        self.enter(w);
        let (x, y) = self.unit(n, x, y);
        self.pointer = Some((w, x, y));
        match grab {
            Grab::Spot { hit, button, .. } => {
                let (cx, r) = self.stage(n);
                let _ = r.skin.press(&cx, hit, false);
                let still = r.skin.at(x, y).is_some_and(|h| (h.part, h.spot) == (hit.part, hit.spot));
                let Some(s) = r.skin.spot(hit).filter(|_| still).cloned() else { return self.point(n, x, y) };
                match button {
                    Button::Left => match s.act {
                        Act::Files(Do::Menu(b)) => {
                            let at = self.on_desktop(n, self.rooms[n].skin.outside(hit.part, s.r));
                            self.menu(n, b, Anchor::Under(at));
                        }
                        Act::Files(d) => self.act(n, d),
                        _ => {}
                    },
                    Button::Right => {
                        if let Act::Files(Do::Menu(b)) = s.alt {
                            self.menu_here(n, b);
                        }
                    }
                    Button::Middle => match s.act {
                        Act::Files(Do::Go(p)) => self.act(n, Do::InTab(p)),
                        Act::Files(Do::Tab(i)) => self.act(n, Do::CloseTab(i)),
                        _ => {}
                    },
                }
            }
            Grab::Ground { button, row } => {
                let same = self.rooms[n].skin.at(x, y).is_some_and(|h| h.part == Part::Body);
                match (button, row) {
                    (Button::Right, Some(_)) => self.menu_here(n, Bill::Files),
                    (Button::Right, None) if same => {
                        self.rooms[n].pane.now_mut().marks.none();
                        self.marked(n);
                        self.menu_here(n, Bill::Here);
                    }
                    (Button::Middle, Some(i)) => {
                        let t = self.rooms[n].pane.now();
                        if t.rows().get(i).is_some_and(|e| e.folder) && *t.here() != Place::Bin {
                            let p = Place::Folder(t.real(i));
                            self.act(n, Do::InTab(p));
                        }
                    }
                    _ => {}
                }
            }
            Grab::File { i, late, .. } => {
                let t = self.rooms[n].pane.now_mut();
                match late {
                    Late::Nothing => {}
                    Late::Only => t.marks.only(i),
                    Late::Off => t.marks.toggle(i),
                    Late::Open => return self.act(n, Do::Open),
                }
                if late != Late::Nothing {
                    self.marked(n);
                }
            }
            Grab::Band { .. } => {
                let (cx, r) = self.stage(n);
                let _ = r.skin.band(&cx, None);
                self.cancel(Tick::Roll);
            }
            _ => {}
        }
        if let Some(n) = self.room(w).filter(|_| self.pop.is_none()) {
            if self.rooms[n].dirty == 0 {
                self.point(n, x, y);
            }
        }
    }
    /// The mouse was taken away.
    pub fn lost(&mut self) {
        // It is also said when we let go of it ourselves, and by then something else may have begun.
        if win::captured() || matches!(self.grab, Grab::Out) {
            return;
        }
        self.cancel(Tick::Roll);
        let win = match std::mem::replace(&mut self.grab, Grab::None) {
            Grab::Spot { win, .. } | Grab::Band { win, .. } => win,
            _ => return,
        };
        if let Some(n) = self.room(win) {
            let (cx, r) = self.stage(n);
            let _ = r.skin.band(&cx, None);
            self.rest(n);
        }
    }
    pub fn wheel(&mut self, w: isize, by: i32, x: i32, y: i32) {
        let Some(n) = self.room(w).filter(|_| self.pop.is_none()) else { return };
        self.hush();
        let (x, y) = self.unit(n, x, y);
        if win::held(VK_CONTROL) {
            self.turned += by;
            let steps = self.turned / 60;
            self.turned -= steps * 60;
            return self.larger(steps);
        }
        let Some(part) = self.rooms[n].skin.at(x, y).map(|h| match h.part {
            Part::Side | Part::Tune | Part::Ask => h.part,
            // On top of the list and on the island over it, too.
            _ => Part::Body,
        }) else {
            return;
        };
        let (cx, r) = self.stage(n);
        let Some(from) = r.skin.sheet(part).map(|s| s.scroll) else { return };
        let _ = r.skin.scroll(&cx, &r.pane, part, from - by as f32 / 120.0 * NOTCH, cx.slide());
        if self.grab.free() {
            // What is under the pointer now is not known before it stops; the light would lag behind.
            let (cx, r) = self.stage(n);
            let _ = r.skin.row(&cx, None, 0.0);
            self.over = None;
            self.point(n, x, y);
        } else {
            self.band(n);
        }
    }
    /// Larger or smaller pictures; the smallest are those of the list.
    pub fn larger(&mut self, steps: i32) {
        if steps == 0 {
            return;
        }
        let (view, icon) = (self.hall.set.view, self.hall.set.icon);
        self.change(move |s| match (view, steps > 0) {
            (View::List, true) => (s.view, s.icon) = (View::Grid, Settings::ICON.0),
            (View::List, false) => {}
            (View::Grid, false) if icon <= Settings::ICON.0 => s.view = View::List,
            _ => s.icon = icon + steps as f32 * 8.0,
        });
    }

    // Marks.

    /// Something else is marked now.
    pub fn marked(&mut self, n: usize) {
        self.dirty(n, Part::Body.bit() | Part::Isle.bit());
    }
    /// Bring a file into view.
    pub fn reveal(&mut self, n: usize, i: usize) {
        let s = self.scene(n);
        let r = s.flow().cell(i);
        let (cx, room) = self.stage(n);
        let _ = room.skin.show(&cx, &room.pane, r, cx.slide());
    }
    fn walk(&mut self, n: usize, s: Step, ctrl: bool, shift: bool) {
        let flow = self.scene(n).flow();
        let page = self.rooms[n].skin.plan.body.h;
        let t = self.rooms[n].pane.now_mut();
        if flow.n == 0 {
            return;
        }
        let to = match t.marks.lead {
            Some(i) => flow.step(i.min(flow.n - 1), s, page),
            // The first key only shows where the keyboard is.
            None => {
                if s == Step::Last {
                    flow.n - 1
                } else {
                    0
                }
            }
        };
        match (ctrl, shift) {
            (_, true) => t.marks.stretch(to, ctrl),
            (true, _) => t.marks.lead = Some(to),
            _ => t.marks.only(to),
        }
        self.marked(n);
        self.settle();
        self.reveal(n, to);
    }

    // Texts.

    /// Begin to write in a field.
    pub fn write(&mut self, n: usize, f: Field) {
        if self.field() == Some(f) {
            return;
        }
        self.end_writing();
        self.hall.st.field = Some(f);
        self.hall.st.drafts.entry(f).or_default();
        self.dirty(n, Part::Top.bit() | Part::Body.bit());
    }
    fn place_caret(&mut self, n: usize, f: Field, x: f32, select: bool) {
        let Some((r, size)) = self.rooms[n].skin.edit(f) else { return };
        let sh = self.gfx.shared.clone();
        let Some(t) = self.hall.st.drafts.get_mut(&f) else { return };
        t.place(sh.char_at(&t.text, size, 400, x - r.x), select);
        self.dirty(n, if f == Field::Rename { Part::Body.bit() } else { Part::Top.bit() });
    }
    /// Something else is clicked: a new name counts, an address does not.
    pub fn end_writing(&mut self) {
        match self.field() {
            Some(Field::Rename) => self.name_it(false),
            Some(Field::Address) => self.drop_field(),
            Some(_) => {
                self.hall.st.field = None;
                if let Some(n) = self.here() {
                    self.dirty(n, Part::Top.bit());
                }
            }
            None => {}
        }
    }
    /// Keys in a field; `true` when the text is different now.
    fn edit(&mut self, f: Field, k: VIRTUAL_KEY, ctrl: bool, shift: bool) -> bool {
        let host = self.host;
        let t = self.hall.st.drafts.entry(f).or_default();
        let before = t.text.clone();
        match k {
            VK_LEFT => t.go(if ctrl { Move::WordLeft } else { Move::Left }, shift),
            VK_RIGHT => t.go(if ctrl { Move::WordRight } else { Move::Right }, shift),
            VK_HOME => t.go(Move::Start, shift),
            VK_END => t.go(Move::End, shift),
            VK_BACK => t.delete(if ctrl { Move::WordLeft } else { Move::Left }),
            VK_DELETE => t.delete(if ctrl { Move::WordRight } else { Move::Right }),
            VK_A if ctrl => t.select_all(),
            VK_C | VK_X | VK_INSERT if ctrl => {
                let s = t.selected();
                if !s.is_empty() {
                    clipboard::write(host, &clipboard::Clip::Text(s));
                    if k == VK_X {
                        t.insert("");
                    }
                }
            }
            VK_V if ctrl => {
                if let Some(clipboard::Clip::Text(s)) = clipboard::read(host) {
                    t.insert(&s);
                }
            }
            _ => return false,
        }
        self.hall.st.drafts[&f].text != before
    }
    fn edited(&mut self, n: usize, f: Field) {
        if f == Field::Find {
            let w = self.rooms[n].win;
            self.later(Tick::Seek(w), 180);
        }
        self.dirty(n, if f == Field::Rename { Part::Body.bit() } else { Part::Top.bit() });
    }

    // The keyboard.

    pub fn key(&mut self, w: isize, k: u16) {
        let Some(n) = self.room(w) else { return };
        self.enter(w);
        let k = VIRTUAL_KEY(k);
        let (ctrl, shift, alt) = (win::held(VK_CONTROL), win::held(VK_SHIFT), win::held(VK_MENU));
        if !matches!(k, VK_CONTROL | VK_SHIFT | VK_MENU) {
            self.hush();
        }
        if self.pop.is_some() {
            return self.menu_key(n, k);
        }
        if self.rooms[n].pane.ask.is_some() {
            match k {
                VK_RETURN => self.act(n, Do::Yes),
                VK_ESCAPE => self.act(n, Do::No),
                _ => {}
            }
            return;
        }
        // Letters typed with Ctrl and Alt together are letters.
        let ctrl = ctrl && !alt;
        if self.shortcut(n, k, ctrl, shift, alt) {
            return;
        }
        if let Some(f) = self.field() {
            return self.field_key(n, f, k, ctrl, shift);
        }
        let step = match k {
            VK_LEFT => Some(Step::Left),
            VK_RIGHT => Some(Step::Right),
            VK_UP => Some(Step::Up),
            VK_DOWN => Some(Step::Down),
            VK_PRIOR => Some(Step::PageUp),
            VK_NEXT => Some(Step::PageDown),
            VK_HOME => Some(Step::First),
            VK_END => Some(Step::Last),
            _ => None,
        };
        if let Some(s) = step.filter(|_| !alt) {
            return self.walk(n, s, ctrl, shift);
        }
        let some = self.rooms[n].pane.now().marks.count() > 0;
        let d = match k {
            VK_RETURN if alt => {
                let t = self.rooms[n].pane.now();
                Do::Properties(if some { t.marked() } else { t.dir().into_iter().map(str::to_string).collect() })
            }
            VK_RETURN if some => Do::Open,
            VK_BACK => Do::Turn(-1),
            VK_DELETE if some => {
                if shift {
                    Do::Erase
                } else {
                    Do::Delete
                }
            }
            VK_F2 if some => Do::Rename,
            VK_SPACE if ctrl => {
                let t = self.rooms[n].pane.now_mut();
                if let Some(i) = t.marks.lead {
                    t.marks.toggle(i);
                    self.marked(n);
                }
                return;
            }
            VK_ESCAPE => {
                let t = self.rooms[n].pane.now_mut();
                if t.marks.count() > 0 {
                    t.marks.none();
                    return self.marked(n);
                }
                if t.hits.is_some() {
                    Do::Forget
                } else if self.rooms[n].pane.tune {
                    Do::Tune
                } else {
                    return;
                }
            }
            VK_A if ctrl => Do::All,
            VK_C if ctrl && !shift && some => Do::Copy,
            VK_C if ctrl && shift => {
                let t = self.rooms[n].pane.now();
                Do::CopyPath(if some { t.marked() } else { t.dir().into_iter().map(str::to_string).collect() })
            }
            VK_INSERT if ctrl && some => Do::Copy,
            VK_X if ctrl && some => Do::Cut,
            VK_V if ctrl => Do::Paste,
            VK_INSERT if shift => Do::Paste,
            VK_Z if ctrl => Do::Undo,
            VK_Y if ctrl => Do::Redo,
            VK_OEM_PLUS | VK_ADD if ctrl => return self.larger(1),
            VK_OEM_MINUS | VK_SUBTRACT if ctrl => return self.larger(-1),
            VK_APPS => return self.menu_at_marks(n, some),
            VK_F10 if shift => {
                let t = self.rooms[n].pane.now();
                match t.dir().map(str::to_string) {
                    Some(d) => Do::More(d, if some { t.marked() } else { vec![] }),
                    None => return,
                }
            }
            _ => return,
        };
        self.act(n, d);
    }
    /// What works wherever the caret is.
    fn shortcut(&mut self, n: usize, k: VIRTUAL_KEY, ctrl: bool, shift: bool, alt: bool) -> bool {
        let tabs = self.rooms[n].pane.tabs.len();
        let tab = self.rooms[n].pane.tab;
        let here = self.rooms[n].pane.now().here().clone();
        let d = match k {
            VK_LEFT if alt => Do::Turn(-1),
            VK_RIGHT if alt => Do::Turn(1),
            VK_UP if alt => Do::Up,
            VK_BROWSER_BACK => Do::Turn(-1),
            VK_BROWSER_FORWARD => Do::Turn(1),
            VK_F5 => Do::Refresh,
            VK_R if ctrl => Do::Refresh,
            VK_T if ctrl => Do::InTab(Place::Home),
            VK_W if ctrl => Do::CloseTab(tab),
            VK_N if ctrl && shift => Do::NewFolder,
            VK_N if ctrl => Do::InWindow(here),
            VK_TAB if ctrl => Do::Tab((tab + if shift { tabs - 1 } else { 1 }) % tabs),
            VK_L if ctrl => Do::Address,
            VK_D if alt => Do::Address,
            VK_F4 if !alt => Do::Address,
            VK_F | VK_E if ctrl => return self.look_for(n),
            VK_F3 => return self.look_for(n),
            VK_F11 => Do::Maximize,
            k if ctrl && (VK_1.0..=VK_9.0).contains(&k.0) => {
                let i = (k.0 - VK_1.0) as usize;
                if i >= tabs {
                    return true;
                }
                Do::Tab(i)
            }
            _ => return false,
        };
        self.end_writing();
        self.act(n, d);
        true
    }
    fn look_for(&mut self, n: usize) -> bool {
        self.write(n, Field::Find);
        if let Some(t) = self.hall.st.drafts.get_mut(&Field::Find) {
            t.select_all();
        }
        true
    }
    fn field_key(&mut self, n: usize, f: Field, k: VIRTUAL_KEY, ctrl: bool, shift: bool) {
        match (k, f) {
            (VK_ESCAPE, Field::Find) if !self.hall.st.draft(f).is_empty() => self.act(n, Do::Forget),
            (VK_ESCAPE, _) => self.drop_field(),
            (VK_RETURN, Field::Rename) => self.name_it(true),
            (VK_RETURN, Field::Address) => self.lead_to(n),
            // Down into what was found.
            (VK_RETURN | VK_DOWN, _) if f == Field::Find => {
                self.end_writing();
                self.walk(n, Step::First, false, false);
            }
            (VK_TAB, Field::Rename) => {
                // On to the name of the next one.
                let t = self.rooms[n].pane.now();
                let len = t.rows().len();
                let next = self.rooms[n].pane.rename.map(|i| if shift { (i + len - 1) % len } else { (i + 1) % len });
                self.name_it(true);
                if let Some(i) = next.filter(|_| self.field().is_none()) {
                    self.rename(n, i);
                }
            }
            _ => {
                if self.edit(f, k, ctrl, shift) {
                    self.edited(n, f);
                } else {
                    self.dirty(n, if f == Field::Rename { Part::Body.bit() } else { Part::Top.bit() });
                }
            }
        }
    }
    pub fn letter(&mut self, w: isize, c: char) {
        let Some(n) = self.room(w) else { return };
        self.enter(w);
        if c.is_control() || self.pop.is_some() || self.rooms[n].pane.ask.is_some() || win::held(VK_CONTROL) && !win::held(VK_MENU) {
            return;
        }
        let mut b = [0; 4];
        if let Some(f) = self.field() {
            self.hall.st.drafts.entry(f).or_default().insert(c.encode_utf8(&mut b));
            return self.edited(n, f);
        }
        let t = self.rooms[n].pane.now();
        if *t.here() == Place::Home && t.hits.is_none() {
            // There is no list to jump in, so it must be a search.
            self.write(n, Field::Find);
            self.hall.st.drafts.insert(Field::Find, TextBox::new(c.encode_utf8(&mut b)));
            return self.edited(n, Field::Find);
        }
        let now = Instant::now();
        if self.typed.1.is_none_or(|t| now - t > Duration::from_millis(1000)) {
            self.typed.0.clear();
            if c == ' ' {
                return;
            }
        }
        self.typed.0.push(c);
        self.typed.1 = Some(now);
        if let Some(i) = files::jump(t.rows().iter().map(|e| e.name.as_str()), &self.typed.0, t.marks.lead) {
            self.rooms[n].pane.now_mut().marks.only(i);
            self.marked(n);
            self.settle();
            self.reveal(n, i);
        }
    }

    // Menus.

    pub fn menu(&mut self, n: usize, b: Bill, at: Anchor) {
        self.hush();
        self.close_pop();
        // What is marked has to be known, and seen, before it is asked what to do with it.
        self.settle();
        let rows = super::pop::rows(&self.hall, &self.rooms[n].pane, &b);
        if rows.is_empty() {
            return;
        }
        self.rest(n);
        let win = self.rooms[n].win;
        let (cx, _) = self.stage(n);
        self.pop = super::pop::Pop::open(&cx, win, rows, at).ok();
    }
    /// At the pointer.
    pub fn menu_here(&mut self, n: usize, b: Bill) {
        let r = match self.pointer.filter(|p| p.0 == self.rooms[n].win) {
            Some((_, x, y)) => self.on_desktop(n, rect(x, y, 0.0, 0.0)),
            None => {
                let (x, y) = smooth_platform::util::cursor();
                rect(x as f32, y as f32, 0.0, 0.0)
            }
        };
        self.menu(n, b, Anchor::Point(r.x, r.y));
    }
    /// At what is marked: it was asked for with the keyboard.
    fn menu_at_marks(&mut self, n: usize, some: bool) {
        let r = &self.rooms[n];
        let area = r.skin.plan.body;
        let i = r.pane.now().marks.lead.filter(|_| some);
        let at = match i {
            Some(i) => {
                self.reveal(n, i);
                let s = self.scene(n);
                let c = self.rooms[n].skin.outside(Part::Body, s.under(&s.flow(), i).0);
                (c.cx(), c.cy())
            }
            None => (area.x + 20.0, area.y + 20.0),
        };
        let p = self.on_desktop(n, rect(at.0, at.1, 0.0, 0.0));
        self.menu(n, if some { Bill::Files } else { Bill::Here }, Anchor::Point(p.x, p.y));
        self.menu_step(1);
    }
    fn menu_step(&mut self, by: isize) {
        let cx = super::sheet::Cx { gfx: &self.gfx, hall: &self.hall, motion: self.motion, k: 1.0 };
        if let Some(p) = &mut self.pop {
            let _ = p.step(&cx, by);
        }
    }
    fn menu_key(&mut self, n: usize, k: VIRTUAL_KEY) {
        match k {
            VK_UP | VK_LEFT => self.menu_step(-1),
            VK_DOWN | VK_RIGHT => self.menu_step(1),
            VK_TAB => self.menu_step(if win::held(VK_SHIFT) { -1 } else { 1 }),
            VK_RETURN | VK_SPACE => {
                if let Some(d) = self.pop.as_ref().and_then(|p| p.chosen()) {
                    self.close_pop();
                    self.act(n, d);
                }
            }
            VK_ESCAPE | VK_APPS | VK_MENU | VK_F10 => self.close_pop(),
            _ => {}
        }
    }

    // Things dragged.

    fn take_out(&mut self, n: usize) {
        let t = self.rooms[n].pane.now();
        let v = t.marked();
        if v.is_empty() || *t.here() == Place::Bin {
            return self.grab = Grab::None;
        }
        let win = self.rooms[n].win;
        self.rest(n);
        win::capture(None);
        self.grab = if drag::start(&self.link, win, v) { Grab::Out } else { Grab::None };
    }
    fn landing(&self, n: usize, x: f32, y: f32, v: &[String]) -> Landing {
        let r = &self.rooms[n];
        let t = r.pane.now();
        let Some(h) = r.skin.at(x, y).filter(|_| r.pane.ask.is_none()) else { return Landing::Nowhere };
        match r.skin.spot(h).map(|s| (&s.act, &s.alt)) {
            Some((Act::Files(Do::Go(p)), _)) => return Landing::Spot(h, p.clone()),
            Some((Act::Files(Do::Tab(i)), _)) => return Landing::Tab(h, *i),
            // The last step of the address leads nowhere, but it is a folder.
            Some((_, Act::Files(Do::Menu(Bill::Place(p))))) => return Landing::Spot(h, p.clone()),
            _ => {}
        }
        match h.part {
            Part::Side if !v.is_empty() && v.iter().all(|f| smooth_platform::folder::is_dir(f)) => Landing::Side,
            Part::Body | Part::Isle | Part::Head => {
                let s = self.scene(n);
                let row = Some(h).filter(|h| h.part == Part::Body).and_then(|h| r.skin.index(&s.flow(), h.x, h.y));
                match row.filter(|i| *t.here() != Place::Bin && t.rows().get(*i).is_some_and(|e| e.folder)) {
                    // Not into one of those that are being dragged.
                    Some(i) if !v.iter().any(|f| files::same(f, &t.real(i))) => Landing::Row(i, t.real(i)),
                    _ if t.hits.is_some() => Landing::Nowhere,
                    _ => Landing::Here(t.here().clone()),
                }
            }
            _ => Landing::Nowhere,
        }
    }
    /// Where files would go, and what would happen to them there.
    fn verdict(&self, n: usize, l: &Landing, v: &[String], (ctrl, shift, alt): drag::Keys) -> Option<(Place, Deed)> {
        let place = match l {
            Landing::Nowhere | Landing::Side => return None,
            Landing::Here(p) | Landing::Spot(_, p) => p.clone(),
            Landing::Row(_, f) => Place::Folder(f.clone()),
            Landing::Tab(_, i) => self.rooms[n].pane.tabs.get(*i)?.here().clone(),
        };
        let d = match &place {
            Place::Folder(f) => files::deed(v, f, ctrl, shift, alt)?,
            Place::Bin => Deed::Move,
            Place::Home => return None,
        };
        Some((place, d))
    }
    /// Nothing is held over a window any more.
    pub fn unhold(&mut self) {
        let Some(n) = self.held.take().and_then(|h| self.room(h.0)) else { return };
        self.cancel(Tick::Spring);
        self.cancel(Tick::Roll);
        if self.rooms[n].pane.over.take().is_some() {
            self.dirty(n, Part::Body.bit());
        }
        self.rest(n);
    }
    pub fn held_over(&mut self, win: isize, at: Option<(i32, i32)>, v: &[String], keys: drag::Keys) -> Option<Deed> {
        let n = self.room(win)?;
        let Some((x, y)) = at else {
            self.unhold();
            return None;
        };
        let (x, y) = self.unit(n, x, y);
        self.pointer = Some((win, x, y));
        let l = self.landing(n, x, y, v);
        let r = if l == Landing::Side { Some(Deed::Link) } else { self.verdict(n, &l, v, keys).map(|r| r.1) };
        if self.held.as_ref().is_none_or(|h| h.0 != win || h.1 != l) {
            let row = if let (Landing::Row(i, _), true) = (&l, r.is_some()) { Some(*i) } else { None };
            if std::mem::replace(&mut self.rooms[n].pane.over, row) != row {
                self.dirty(n, Part::Body.bit());
            }
            let hit = match &l {
                Landing::Spot(h, _) | Landing::Tab(h, _) => Some(*h),
                _ => None,
            };
            let (cx, room) = self.stage(n);
            let _ = room.skin.hover(&cx, hit);
            if matches!(l, Landing::Row(..) | Landing::Spot(..) | Landing::Tab(..)) {
                self.later(Tick::Spring, SPRING);
            } else {
                self.cancel(Tick::Spring);
            }
            self.held = Some(Held(win, l));
        }
        self.near_edge(n, y);
        r
    }
    /// Files have been held over a folder for a while: go there.
    pub fn spring(&mut self) {
        let Some(Held(win, l)) = self.held.clone() else { return };
        let Some(n) = self.room(win) else { return };
        match l {
            Landing::Row(_, f) => self.go(n, Place::Folder(f)),
            Landing::Spot(_, p) if p != *self.rooms[n].pane.now().here() => self.go(n, p),
            Landing::Tab(_, i) => self.show_tab(n, i),
            _ => return,
        }
        self.rooms[n].pane.over = None;
        self.held = Some(Held(win, Landing::Nowhere));
    }
    pub fn folder_at(&self, win: isize, (x, y): (i32, i32)) -> Option<String> {
        let n = self.room(win)?;
        let (x, y) = self.unit(n, x, y);
        match self.landing(n, x, y, &[]) {
            Landing::Row(_, f) => Some(f),
            Landing::Here(p) | Landing::Spot(_, p) => p.path().map(str::to_string),
            _ => None,
        }
    }
    pub fn dropped(&mut self, win: isize, at: (i32, i32), v: &[String], d: Deed) -> u64 {
        let Some(n) = self.room(win) else { return 0 };
        let (x, y) = self.unit(n, at.0, at.1);
        let l = self.landing(n, x, y, v);
        self.unhold();
        self.enter(win);
        if l == Landing::Side {
            v.iter().for_each(|f| self.pin(n, f, true));
            return 0;
        }
        match self.verdict(n, &l, v, Default::default()).map(|r| r.0).or(match l {
            // With Ctrl a copy can be put next to the original.
            Landing::Here(p) | Landing::Spot(_, p) => Some(p),
            _ => None,
        }) {
            Some(Place::Folder(to)) => self.put(n, v.to_vec(), to, d, false),
            Some(Place::Bin) => self.throw(n, v.to_vec()),
            _ => 0,
        }
    }
}

/// Files are being held over this window, there.
#[derive(Clone)]
pub struct Held(isize, Landing);
