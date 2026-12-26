//! What a window is made of on the screen: plates of glass, what is painted on them, and what floats above.
use super::frame::Zones;
use super::pane::Pane;
use super::plan::{plan, Plan, LEAST};
use super::sheet::{Cx, Draw, Sheet};
use super::view::Scene;
use super::{raised, shown};
use crate::surface::px;
use crate::ui::{Spot, Ui};
use smooth_compose::glass::{fade, shade};
use smooth_compose::parts::{glide, Patch};
use smooth_compose::{Backdrop, Glass, GlassStyle, Shape};
use smooth_core::color::{Color, Palette};
use smooth_core::files::{Flow, Layout};
use smooth_core::{rect, Rect};
use smooth_motion::Spring;
use smooth_platform::util::hwnd;
use std::collections::BTreeMap;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::*;
use windows_numerics::Vector2;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Part {
    Top,
    Side,
    Head,
    Body,
    Tune,
    /// The island at the bottom.
    Isle,
    /// A question.
    Ask,
}
impl Part {
    pub const ALL: u32 = 0x7f;
    /// As a mark of what has to be painted again.
    pub const fn bit(self) -> u32 {
        1 << self as u32
    }
}

/// Something in a window at a point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    pub part: Part,
    pub spot: Option<usize>,
    /// The point as the part sees it, scrolling included.
    pub x: f32,
    pub y: f32,
}

/// Glass that floats above the rest, with something on it.
struct Float {
    glass: Glass,
    holder: ContainerVisual,
    sheet: Sheet,
    at: Rect,
}
impl Float {
    /// `anchor`: the point that stays while it grows.
    fn new(cx: &Cx, host: &ContainerVisual, style: &GlassStyle, size: (f32, f32), anchor: (f32, f32)) -> Result<Float> {
        let glass = Glass::new(cx.gfx, size)?;
        glass.style(style, &above(&cx.hall.st.pal))?;
        glass.set_anchor(anchor.0, anchor.1)?;
        let holder = cx.gfx.compositor.CreateContainerVisual()?;
        glass.content.Children()?.InsertAtTop(&holder)?;
        host.Children()?.InsertAtTop(&glass.root)?;
        let sheet = Sheet::new(cx, &holder)?;
        Ok(Float { glass, holder, sheet, at: Rect::default() })
    }
    fn paint(&mut self, cx: &Cx, at: Rect, radius: f32, again: bool, on: Option<Spring>, draw: &Draw) -> Result<()> {
        let p = px(at, cx.k);
        if self.at != at {
            self.glass.pin(&self.holder, p.w, p.h)?;
        }
        self.at = at;
        self.sheet.paint(cx, rect(0.0, 0.0, at.w, at.h), again, draw)?;
        self.glass.move_to(Shape { rect: p, radius: radius * cx.k }, on)
    }
}
/// The colours of what floats.
pub fn above(p: &Palette) -> Palette {
    let c = raised(p);
    Palette { solid: c, tint: (c, c), rim: p.line, ..*p }
}

pub struct Skin {
    /// Windows takes everything down when these go.
    _targets: [DesktopWindowTarget; 2],
    pub k: f32,
    /// In pixels.
    pub size: (i32, i32),
    pub plan: Plan,
    under: ContainerVisual,
    ground: ContainerVisual,
    page: ContainerVisual,
    over: ContainerVisual,
    style: GlassStyle,
    raised: GlassStyle,
    plates: Vec<Glass>,
    shades: Vec<(Rect, f32, SpriteVisual)>,
    cards: [Option<Patch>; 3],
    sheets: BTreeMap<Part, Sheet>,
    isle: Option<Float>,
    ask: Option<Float>,
    /// What darkens every piece of the window behind a question.
    veil: Vec<Patch>,
    /// Under the pointer in a list, and the frame that is drawn around files.
    row: Option<Patch>,
    band: Option<Patch>,
    gone: Vec<(ContainerVisual, Visual, Instant)>,
    active: bool,
}

/// How one part is drawn; returns how high it is.
fn drawn<'a>(s: Scene<'a>, p: Part) -> impl Fn(&mut Ui, Rect) -> f32 + 'a {
    move |ui, seen| {
        match p {
            Part::Top => s.top(ui),
            Part::Side => return s.side(ui),
            Part::Head => s.head(ui),
            Part::Body => return s.body(ui, seen),
            Part::Tune => return s.tune(ui),
            Part::Isle => s.isle(ui),
            Part::Ask => s.pane.ask.iter().for_each(|q| s.ask(ui, q)),
        }
        ui.ctx.h
    }
}

/// How far the shadow of a window reaches.
pub fn reach(k: f32) -> i32 {
    (36.0 * k).round() as i32
}

impl Skin {
    pub fn new(cx: &Cx, win: isize, behind: isize, size: (i32, i32), backdrop: Backdrop) -> Result<Skin> {
        let c = &cx.gfx.compositor;
        let make = |h: isize| -> Result<(DesktopWindowTarget, ContainerVisual)> {
            let t = unsafe { c.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(hwnd(h), false)? };
            let root = c.CreateContainerVisual()?;
            t.SetRoot(&root)?;
            Ok((t, root))
        };
        let ((a, root), (b, under)) = (make(win)?, make(behind)?);
        let [ground, page, over] = [c.CreateContainerVisual()?, c.CreateContainerVisual()?, c.CreateContainerVisual()?];
        for v in [&ground, &page, &over] {
            root.Children()?.InsertAtTop(v)?;
        }
        Ok(Skin {
            _targets: [a, b],
            k: cx.k,
            size,
            plan: Plan::default(),
            under,
            ground,
            page,
            over,
            style: GlassStyle::new(cx.gfx, backdrop, cx.k, 0.0)?,
            raised: GlassStyle::new(cx.gfx, Backdrop::Solid, cx.k, 0.75)?,
            plates: vec![],
            shades: vec![],
            cards: [None, None, None],
            sheets: BTreeMap::new(),
            isle: None,
            ask: None,
            veil: vec![],
            row: None,
            band: None,
            gone: vec![],
            active: true,
        })
    }
    /// Colours, sizes or the scale changed: everything is made anew with the next painting.
    pub fn redo(&mut self, cx: &Cx, backdrop: Backdrop) -> Result<()> {
        for v in [&self.ground, &self.page, &self.over, &self.under] {
            v.Children()?.RemoveAll()?;
        }
        self.k = cx.k;
        self.style = GlassStyle::new(cx.gfx, backdrop, cx.k, 0.0)?;
        self.raised = GlassStyle::new(cx.gfx, Backdrop::Solid, cx.k, 0.75)?;
        (self.plates, self.shades, self.cards) = (vec![], vec![], [None, None, None]);
        (self.isle, self.ask, self.row, self.band) = (None, None, None, None);
        self.veil.clear();
        self.gone.clear();
        // Only how far they were scrolled stays.
        let was: Vec<(Part, f32)> = self.sheets.iter().map(|(p, s)| (*p, s.scroll)).collect();
        self.sheets.clear();
        for (p, y) in was {
            let mut s = Sheet::new(cx, &self.page)?;
            s.scroll = y;
            self.sheets.insert(p, s);
        }
        self.plan = Plan::default();
        Ok(())
    }

    /// `dirty`: which parts changed. `on`: pieces glide to where they belong instead of jumping.
    pub fn paint(&mut self, cx: &Cx, pane: &Pane, dirty: u32, on: Option<Spring>) -> Result<()> {
        let k = cx.k;
        let size = (self.size.0 as f32 / k, self.size.1 as f32 / k);
        let next = plan(&cx.hall.set, size, shown(cx.hall, pane));
        let mut dirty = dirty;
        if next != self.plan {
            if next.body != self.plan.body {
                dirty |= Part::Body.bit();
            }
            dirty |= Part::Top.bit() | Part::Head.bit();
            self.plan = next;
            self.pieces(cx, on)?;
        }
        let a = self.plan.clone();
        let s = Scene { hall: cx.hall, pane, plan: &a };
        for (p, area) in [(Part::Top, Some(a.top())), (Part::Side, a.side), (Part::Head, a.head), (Part::Body, Some(a.body)), (Part::Tune, a.tune)] {
            self.part(cx, p, area, dirty, &drawn(s, p))?;
        }
        self.float(cx, &s, dirty)
    }
    fn part(&mut self, cx: &Cx, p: Part, area: Option<Rect>, dirty: u32, draw: &Draw) -> Result<()> {
        match area {
            Some(a) => {
                if !self.sheets.contains_key(&p) {
                    let s = Sheet::new(cx, &self.page)?;
                    if p == Part::Tune {
                        fade(&s.clip, Some(0.0), 1.0, cx.motion.content_in(), Duration::ZERO)?;
                    }
                    self.sheets.insert(p, s);
                }
                let s = self.sheets.get_mut(&p).unwrap();
                if dirty & p.bit() != 0 || s.area != a {
                    s.paint(cx, a, dirty & p.bit() != 0, draw)?;
                }
                Ok(())
            }
            None => self.retire(cx, p),
        }
    }
    /// A part fades out where it is.
    fn retire(&mut self, cx: &Cx, p: Part) -> Result<()> {
        let Some(s) = self.sheets.remove(&p) else { return Ok(()) };
        if p == Part::Body {
            (self.row, self.band) = (None, None);
        }
        let out = cx.motion.content_out();
        fade(&s.clip, None, 0.0, out, Duration::ZERO)?;
        self.gone.push((self.page.clone(), s.clip.cast()?, Instant::now() + out));
        Ok(())
    }

    /// Plates, their shadows and the cards on them.
    fn pieces(&mut self, cx: &Cx, on: Option<Spring>) -> Result<()> {
        let (k, pal) = (cx.k, &cx.hall.st.pal);
        let full = (self.size.0 as f32, self.size.1 as f32);
        let n = self.plan.plates.len();
        // Another number of them: which one became which cannot be told.
        let on = on.filter(|_| n == self.plates.len());
        for g in self.plates.drain(n.min(self.plates.len())..) {
            self.ground.Children()?.Remove(&g.root)?;
        }
        while self.plates.len() < n {
            let g = Glass::new(cx.gfx, full)?;
            g.style(&self.style, pal)?;
            g.show()?;
            self.ground.Children()?.InsertAtBottom(&g.root)?;
            self.plates.push(g);
        }
        for (g, (r, q)) in self.plates.iter().zip(&self.plan.plates) {
            g.resize_overlay(full.0, full.1)?;
            g.move_to(Shape { rect: px(*r, k), radius: q * k }, on)?;
        }
        self.shadows(cx)?;
        let panel = cx.hall.set.layout == Layout::Panel;
        let q = self.plan.corner * k;
        for (i, r) in [self.plan.side, Some(self.plan.main), self.plan.tune].into_iter().enumerate() {
            match r.filter(|_| panel) {
                Some(r) => {
                    let glides = self.cards[i].is_some();
                    if !glides {
                        // What the files lie on is a little darker than the rest.
                        let p = Patch::new(cx.gfx, q, if i == 0 { pal.card } else { pal.card.alpha(pal.card.a * 0.62) }, 0.0, Color::BLACK)?;
                        self.page.Children()?.InsertAtBottom(&p.visual)?;
                        self.cards[i] = Some(p);
                    }
                    let time = if glides { Duration::ZERO } else { cx.motion.content_in() };
                    self.cards[i].as_ref().unwrap().go(px(r, k), on.filter(|_| glides), time)?;
                }
                None => {
                    if let Some(c) = self.cards[i].take() {
                        self.page.Children()?.Remove(&c.visual)?;
                    }
                }
            }
        }
        Ok(())
    }
    fn shadows(&mut self, cx: &Cx) -> Result<()> {
        let k = cx.k;
        let far = reach(k) as f32;
        let mut old = std::mem::take(&mut self.shades);
        for (r, q) in &self.plan.plates {
            let (r, q) = (px(*r, k), (q * k).round());
            // One of the same kind may stay: how long a side is does not matter as long as it is not short.
            let long = |v: f32| v > 2.0 * (q + far);
            let same = |o: &(Rect, f32, SpriteVisual)| o.1 == q && (o.0.w == r.w || long(o.0.w) && long(r.w)) && (o.0.h == r.h || long(o.0.h) && long(r.h));
            let v = match old.iter().position(same) {
                Some(i) => old.swap_remove(i).2,
                None => {
                    let v = cx.gfx.compositor.CreateSpriteVisual()?;
                    v.SetBrush(&shade(cx.gfx, (r.w, r.h), far, q, 0.8)?)?;
                    self.under.Children()?.InsertAtTop(&v)?;
                    v
                }
            };
            // The window of the shadows begins that much further up and to the left.
            glide(&v, r.x, r.y, None)?;
            v.SetSize(Vector2 { X: r.w + far * 2.0, Y: r.h + far * 2.0 })?;
            self.shades.push((r, q, v));
        }
        for o in old {
            self.under.Children()?.Remove(&o.2)?;
        }
        Ok(())
    }
    /// The window came to the front, or something else did.
    pub fn active(&mut self, on: bool, time: Duration) -> Result<()> {
        if std::mem::replace(&mut self.active, on) == on {
            return Ok(());
        }
        fade(&self.under, None, if on { 1.0 } else { 0.62 }, time, Duration::ZERO)
    }
    /// Windows brings the window in with a movement of its own, that the shadow knows nothing about.
    pub fn dawn(&self) -> Result<()> {
        fade(&self.under, Some(0.0), if self.active { 1.0 } else { 0.62 }, Duration::from_millis(180), Duration::from_millis(140))
    }

    fn float(&mut self, cx: &Cx, s: &Scene, dirty: u32) -> Result<()> {
        let full = (self.size.0 as f32, self.size.1 as f32);
        let round = cx.hall.set.round;
        let time = cx.motion.popover();
        let sh = &cx.gfx.shared;
        match s.isle_size(sh) {
            Some((w, h)) => {
                let m = self.plan.main;
                let at = rect((m.cx() - w / 2.0).round(), (m.bottom() - h - 12.0).round(), w, h);
                let fresh = !self.isle.as_ref().is_some_and(|f| f.glass.visible());
                if fresh {
                    if let Some(f) = self.isle.take() {
                        self.over.Children()?.Remove(&f.glass.root)?;
                    }
                    let f = Float::new(cx, &self.over, &self.raised, full, (0.5, 1.0))?;
                    // Never above a question.
                    if let Some(v) = self.veil.first() {
                        self.over.Children()?.Remove(&f.glass.root)?;
                        self.over.Children()?.InsertBelow(&f.glass.root, &v.visual)?;
                    }
                    self.isle = Some(f);
                }
                let f = self.isle.as_mut().unwrap();
                f.glass.resize_overlay(full.0, full.1)?;
                f.paint(cx, at, h / 2.0 * round, fresh || dirty & Part::Isle.bit() != 0, if fresh { None } else { cx.motion.follow() }, &drawn(*s, Part::Isle))?;
                if fresh {
                    let p = px(at, cx.k);
                    f.glass.pop_in((p.cx(), p.bottom()), time)?;
                }
            }
            None => {
                if let Some(f) = self.isle.as_ref().filter(|f| f.glass.visible()) {
                    f.glass.pop_out(time)?;
                }
            }
        }
        match &s.pane.ask {
            Some(q) => {
                let whole = rect(0.0, 0.0, self.plan.size.0, self.plan.size.1);
                let (w, h) = s.ask_size(sh, q);
                let at = whole.center(w, h);
                let fresh = !self.ask.as_ref().is_some_and(|f| f.glass.visible());
                if fresh {
                    if let Some(f) = self.ask.take() {
                        self.over.Children()?.Remove(&f.glass.root)?;
                    }
                }
                // Every piece of the window gets darker, what lies between islands does not.
                if self.veil.len() != self.plan.plates.len() {
                    for v in self.veil.drain(..) {
                        self.over.Children()?.Remove(&v.visual)?;
                    }
                    for (_, corner) in &self.plan.plates {
                        let v = Patch::new(cx.gfx, corner * cx.k, Color::BLACK.alpha(0.5), 0.0, Color::BLACK)?;
                        match &self.ask {
                            Some(f) => self.over.Children()?.InsertBelow(&v.visual, &f.glass.root)?,
                            None => self.over.Children()?.InsertAtTop(&v.visual)?,
                        }
                        self.veil.push(v);
                    }
                }
                for (v, (r, _)) in self.veil.iter().zip(&self.plan.plates) {
                    v.go(px(*r, cx.k), None, time)?;
                }
                if fresh {
                    self.ask = Some(Float::new(cx, &self.over, &self.raised, full, (0.5, 0.5))?);
                }
                let f = self.ask.as_mut().unwrap();
                f.glass.resize_overlay(full.0, full.1)?;
                f.paint(cx, at, 24.0 * round, fresh || dirty & Part::Ask.bit() != 0, None, &drawn(*s, Part::Ask))?;
                if fresh {
                    let p = px(at, cx.k);
                    f.glass.pop_in((p.cx(), p.cy()), time)?;
                }
            }
            None => {
                if let Some(f) = self.ask.as_ref().filter(|f| f.glass.visible()) {
                    f.glass.pop_out(time)?;
                }
                for v in self.veil.drain(..) {
                    v.hide(time)?;
                    self.gone.push((self.over.clone(), v.visual.cast()?, Instant::now() + time));
                }
            }
        }
        Ok(())
    }

    // Movements.

    /// Scroll a part to a height. Returns whether that is another one than before.
    pub fn scroll(&mut self, cx: &Cx, pane: &Pane, p: Part, to: f32, on: Option<Spring>) -> Result<bool> {
        let a = self.plan.clone();
        let Some(s) = self.sheets.get_mut(&p) else { return Ok(false) };
        let draw = drawn(Scene { hall: cx.hall, pane, plan: &a }, p);
        s.go(cx, to, on, &draw)
    }
    /// Bring something in the list into view.
    pub fn show(&mut self, cx: &Cx, pane: &Pane, r: Rect, on: Option<Spring>) -> Result<bool> {
        // The island at the bottom may lie over it.
        const FOOT: f32 = 58.0;
        let a = self.plan.clone();
        let Some(s) = self.sheets.get_mut(&Part::Body) else { return Ok(false) };
        let draw = drawn(Scene { hall: cx.hall, pane, plan: &a }, Part::Body);
        s.show(cx, r, FOOT, on, &draw)
    }
    /// Another folder takes the place of this one.
    pub fn turn(&mut self, cx: &Cx) -> Result<()> {
        self.retire(cx, Part::Body)?;
        self.retire(cx, Part::Head)
    }
    /// What is in a folder has arrived.
    pub fn appear(&self, cx: &Cx) -> Result<()> {
        for p in [Part::Body, Part::Head] {
            if let Some(s) = self.sheets.get(&p) {
                fade(&s.clip, Some(0.0), 1.0, cx.motion.content_in(), Duration::ZERO)?;
            }
        }
        Ok(())
    }
    /// The file under the pointer.
    pub fn row(&mut self, cx: &Cx, r: Option<Rect>, radius: f32) -> Result<()> {
        let Some(s) = self.sheets.get(&Part::Body) else { return Ok(()) };
        let time = cx.motion.content_in().mul_f32(0.6);
        match r {
            Some(r) => {
                if self.row.is_none() {
                    let p = Patch::new(cx.gfx, radius * cx.k, cx.hall.st.pal.glow, 0.0, Color::BLACK)?;
                    s.scroller.Children()?.InsertAtTop(&p.visual)?;
                    self.row = Some(p);
                }
                let (r, p) = (px(r, cx.k), self.row.as_ref().unwrap());
                let near = p.at().is_some_and(|a| (a.cx() - r.cx()).hypot(a.cy() - r.cy()) < r.w.min(r.h) * 1.6 + 12.0 && (a.w - r.w).abs() < 1.0);
                p.go(r, cx.motion.feedback().filter(|_| near), time)
            }
            None => self.row.as_ref().map_or(Ok(()), |p| p.hide(time)),
        }
    }
    /// The frame drawn around files, in the measures of the list.
    pub fn band(&mut self, cx: &Cx, r: Option<Rect>) -> Result<()> {
        let Some(s) = self.sheets.get(&Part::Body) else { return Ok(()) };
        // Smaller than its own corners it cannot be.
        match r.map(|r| px(r, cx.k)).filter(|r| r.w > 8.0 * cx.k && r.h > 8.0 * cx.k) {
            Some(r) => {
                if self.band.is_none() {
                    let c = cx.hall.st.pal.accent;
                    let p = Patch::new(cx.gfx, 4.0 * cx.k, c.alpha(0.14), cx.k.round().max(1.0), c.alpha(0.8))?;
                    s.scroller.Children()?.InsertAtTop(&p.visual)?;
                    self.band = Some(p);
                }
                self.band.as_ref().unwrap().go(r, None, Duration::ZERO)
            }
            None => self.band.as_ref().map_or(Ok(()), |p| p.hide(cx.motion.content_out())),
        }
    }
    /// A place gives way under the finger; `None` when it is let go.
    pub fn press(&mut self, cx: &Cx, h: Hit, down: bool) -> Result<()> {
        let Some(i) = h.spot else { return Ok(()) };
        let Some(s) = self.sheet_mut(h.part) else { return Ok(()) };
        let host = s.scroller.clone();
        if let Some((v, time)) = s.press(cx, i, down.then_some((h.x, h.y)))? {
            self.gone.push((host, v, Instant::now() + time));
        }
        Ok(())
    }
    pub fn hover(&mut self, cx: &Cx, h: Option<Hit>) -> Result<()> {
        for p in [Part::Top, Part::Side, Part::Head, Part::Body, Part::Tune, Part::Isle, Part::Ask] {
            if let Some(s) = self.sheet_mut(p) {
                s.hover(cx, h.filter(|h| h.part == p).and_then(|h| h.spot))?;
            }
        }
        Ok(())
    }

    // Finding things.

    pub fn sheet(&self, p: Part) -> Option<&Sheet> {
        match p {
            Part::Isle => self.isle.as_ref().map(|f| &f.sheet),
            Part::Ask => self.ask.as_ref().map(|f| &f.sheet),
            p => self.sheets.get(&p),
        }
    }
    pub fn sheet_mut(&mut self, p: Part) -> Option<&mut Sheet> {
        match p {
            Part::Isle => self.isle.as_mut().map(|f| &mut f.sheet),
            Part::Ask => self.ask.as_mut().map(|f| &mut f.sheet),
            p => self.sheets.get_mut(&p),
        }
    }
    /// Where a part begins that is not where the window begins.
    fn origin(&self, p: Part) -> (f32, f32) {
        let f = match p {
            Part::Isle => &self.isle,
            Part::Ask => &self.ask,
            _ => &None,
        };
        f.as_ref().map_or((0.0, 0.0), |f| (f.at.x, f.at.y))
    }
    pub fn at(&self, x: f32, y: f32) -> Option<Hit> {
        let (x, y) = self.plan.controls().iter().find(|(r, reach)| reach.contains(x, y) && !r.contains(x, y)).map_or((x, y), |(r, _)| (r.cx(), r.cy()));
        let find = |p: Part| {
            let (ox, oy) = self.origin(p);
            let s = self.sheet(p)?;
            let (x, y) = s.local(x - ox, y - oy)?;
            Some(Hit { part: p, spot: s.hit(x, y), x, y })
        };
        if self.ask.as_ref().is_some_and(|f| f.glass.visible()) {
            // Nothing else can be reached until it has been answered.
            return find(Part::Ask);
        }
        let isle = self.isle.as_ref().is_some_and(|f| f.glass.visible()).then(|| find(Part::Isle)).flatten();
        isle.or_else(|| [Part::Top, Part::Side, Part::Tune, Part::Head, Part::Body].into_iter().find_map(find))
    }
    pub fn spot(&self, h: Hit) -> Option<&Spot> {
        self.sheet(h.part)?.spot(h.spot?)
    }
    /// Where something of a part is in the window.
    pub fn outside(&self, p: Part, r: Rect) -> Rect {
        let (x, y) = self.origin(p);
        self.sheet(p).map_or(r, |s| s.outside(r).offset(x, y))
    }
    /// The place of a field's text in the window, and the size of its letters.
    pub fn edit(&self, f: crate::state::Field) -> Option<(Rect, f32)> {
        self.sheets.iter().find_map(|(p, s)| s.out.edits.iter().find(|e| e.0 == f).map(|e| (self.outside(*p, e.1), e.2)))
    }
    pub fn caret(&self) -> Option<Rect> {
        self.sheets.values().find_map(|s| s.caret())
    }
    /// Which line of the list is at a point of it. In a grid the gaps belong to nobody.
    pub fn index(&self, f: &Flow, x: f32, y: f32) -> Option<usize> {
        let i = f.index(x, y)?;
        let inset = if f.cols > 1 { 3.0 } else { 0.0 };
        f.cell(i).inset(inset, inset).contains(x, y).then_some(i)
    }

    /// What the frame of the window has to know.
    pub fn zones(&self, asking: bool) -> Zones {
        let (k, a) = (self.k, &self.plan);
        let mut keep: Vec<Rect> = [a.side, Some(a.main), a.tune].into_iter().flatten().collect();
        keep.extend(self.sheets.get(&Part::Top).iter().flat_map(|s| s.out.spots.iter().map(|s| s.r)));
        let controls = a.controls();
        keep.extend(controls.map(|c| c.1));
        let mut max = controls[1].1;
        if asking {
            (keep, max) = (vec![rect(0.0, 0.0, a.size.0, a.size.1)], Rect::default());
        }
        Zones { keep: keep.into_iter().map(|r| px(r, k)).collect(), max: px(max, k), edge: (6.0 * k).round(), least: (LEAST.0 * k, LEAST.1 * k) }
    }

    /// Clear away what has faded. Returns when there is more to do.
    pub fn tick(&mut self, now: Instant) -> Option<Instant> {
        // Touching the compositor without need would wake this thread again, forever.
        self.gone.retain(|(host, v, t)| {
            if now >= *t {
                let _ = host.Children().and_then(|c| c.Remove(v));
            }
            now < *t
        });
        let mut next = self.gone.iter().map(|g| g.2).min();
        for f in [&mut self.isle, &mut self.ask] {
            let Some(x) = f else { continue };
            let due = x.glass.tick(now).ok().flatten();
            if !x.glass.visible() && due.is_none() {
                let _ = self.over.Children().and_then(|c| c.Remove(&x.glass.root));
                *f = None;
            }
            next = next.into_iter().chain(due).min();
        }
        next
    }
}
