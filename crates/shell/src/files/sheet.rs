//! A part of a window that is painted: buttons that stay where they are, or a list of any length that scrolls. It is
//! painted in strips, and only the ones near what can be seen exist. Whatever moves belongs to the compositor.
use super::pane::Hall;
use crate::surface::px;
use crate::ui::{Ctx, Out, Spot, Ui};
use smooth_compose::glass::{fade, span, ui_color};
use smooth_compose::parts::{glide, soft_edges, Caret, Frame};
use smooth_compose::{play, Gfx, Layer};
use smooth_core::{rect, Rect};
use smooth_motion::{Motion, Spring};
use std::collections::BTreeMap;
use std::rc::Rc;
use std::time::Duration;
use windows::core::*;
use windows::UI::Composition::*;
use windows_numerics::{Vector2, Vector3};

/// What painting needs to know.
#[derive(Clone, Copy)]
pub struct Cx<'a> {
    pub gfx: &'a Rc<Gfx>,
    pub hall: &'a Hall,
    pub motion: Motion,
    /// Pixels per unit.
    pub k: f32,
}
impl Cx<'_> {
    /// Without a bounce: for what is read while it moves.
    pub fn slide(&self) -> Option<Spring> {
        self.motion.follow().map(|s| Spring::new(s.omega, 1.0))
    }
}

const TILE: f32 = 480.0;
/// How close to the right edge the mark can be taken hold of.
pub const RAIL: f32 = 12.0;

/// Draws what is between two heights and returns how high all of it is.
pub type Draw<'a> = dyn Fn(&mut Ui, Rect) -> f32 + 'a;

pub struct Sheet {
    pub clip: ContainerVisual,
    pub scroller: ContainerVisual,
    strips: BTreeMap<i32, Layer>,
    hover: Option<Frame>,
    caret: Option<Caret>,
    thumb: SpriteVisual,
    pub area: Rect,
    pub total: f32,
    pub scroll: f32,
    pub out: Out,
    /// How far it was last told to scroll.
    placed: f32,
    /// Heights the soft edges were made for.
    soft: (f32, f32),
    /// The mark at the edge stays while the pointer is here.
    held: bool,
}

impl Sheet {
    pub fn new(cx: &Cx, host: &ContainerVisual) -> Result<Sheet> {
        let c = &cx.gfx.compositor;
        let clip = c.CreateContainerVisual()?;
        clip.SetClip(&c.CreateInsetClip()?)?;
        let scroller = c.CreateContainerVisual()?;
        clip.Children()?.InsertAtTop(&scroller)?;
        let thumb = c.CreateSpriteVisual()?;
        thumb.SetBrush(&c.CreateColorBrushWithColor(ui_color(cx.hall.st.pal.faint))?)?;
        thumb.SetOpacity(0.0)?;
        clip.Children()?.InsertAtTop(&thumb)?;
        host.Children()?.InsertAtTop(&clip)?;
        Ok(Sheet {
            clip,
            scroller,
            strips: BTreeMap::new(),
            hover: None,
            caret: None,
            thumb,
            area: Rect::default(),
            total: 0.0,
            scroll: 0.0,
            out: Out::default(),
            placed: 0.0,
            soft: (0.0, 0.0),
            held: false,
        })
    }
    pub fn limit(&self) -> f32 {
        (self.total - self.area.h).max(0.0)
    }
    /// Put it somewhere. Returns whether it has to be painted again.
    fn place(&mut self, cx: &Cx, area: Rect) -> Result<bool> {
        if self.area == area {
            return Ok(false);
        }
        let a = px(area, cx.k);
        glide(&self.clip, a.x, a.y, None)?;
        self.clip.SetSize(Vector2 { X: a.w, Y: a.h })?;
        let wide = self.area.w != area.w;
        self.area = area;
        Ok(wide)
    }
    /// `again`: also what is there already. The mark and the scrolling follow by themselves.
    pub fn paint(&mut self, cx: &Cx, area: Rect, again: bool, draw: &Draw) -> Result<()> {
        let again = self.place(cx, area)? || again || self.strips.values().any(|l| l.stale());
        if again {
            // The strip with the part in view tells how long everything is now, and that decides which strips there are.
            for _ in 0..2 {
                let was = self.total;
                self.strips(cx, true, draw)?;
                if (was - self.total).abs() < 0.5 {
                    break;
                }
            }
            let to = self.scroll.clamp(0.0, self.limit());
            if to != self.scroll {
                self.scroll = to;
                self.strips(cx, false, draw)?;
            }
        } else {
            self.strips(cx, false, draw)?;
        }
        // What is still on its way there may go on.
        if self.placed != self.scroll {
            glide(&self.scroller, 0.0, -(self.scroll * cx.k).round(), None)?;
            self.mark(cx.k, None)?;
            self.placed = self.scroll;
        } else if again {
            self.mark(cx.k, None)?;
        }
        self.edges(cx)?;
        self.write(cx)
    }
    fn strips(&mut self, cx: &Cx, again: bool, draw: &Draw) -> Result<()> {
        let k = cx.k;
        let last = ((self.total / TILE).ceil() as i32 - 1).max(0);
        let from = (((self.scroll - TILE * 0.5) / TILE).floor() as i32).clamp(0, last);
        let to = (((self.scroll + self.area.h + TILE * 0.5) / TILE).floor() as i32).clamp(0, last);
        let kids = self.scroller.Children()?;
        self.strips.retain(|i, l| {
            let keep = (from - !again as i32..=to + !again as i32).contains(i);
            if !keep {
                let _ = kids.Remove(&l.visual);
            }
            keep
        });
        let mut total = self.total;
        for i in from..=to {
            let fresh = !self.strips.contains_key(&i);
            if !fresh && !again {
                continue;
            }
            if fresh {
                self.strips.insert(i, cx.gfx.layer()?);
            }
            let l = &self.strips[&i];
            let y = i as f32 * TILE;
            let h = TILE.min(self.total - y).max(1.0);
            let (w, out) = (self.area.w, &mut self.out);
            l.paint(w, h, k, |p| {
                p.inner(rect(0.0, -y, w, self.total.max(h)), |p| {
                    let mut ui = Ui::new(p, &cx.hall.st, Ctx { apps: 0, monitor: 0, w, h: self.area.h });
                    total = draw(&mut ui, rect(0.0, y, w, h));
                    *out = ui.out;
                })
            })?;
            if fresh {
                l.visual.SetOffset(Vector3 { X: 0.0, Y: (y * k).round(), Z: 0.0 })?;
                kids.InsertAtBottom(&l.visual)?;
                self.soft = (0.0, 0.0);
            }
        }
        self.total = total;
        Ok(())
    }
    /// Lines fade out where they are cut off.
    fn edges(&mut self, cx: &Cx) -> Result<()> {
        let now = (self.area.h, self.total);
        if self.limit() > 0.0 && self.soft != now {
            for (i, l) in &self.strips {
                let y = (*i as f32 * TILE * cx.k).round();
                soft_edges(cx.gfx, l, &self.scroller.cast()?, y, self.area.h * cx.k, self.total * cx.k, 22.0 * cx.k)?;
            }
        } else if self.limit() <= 0.0 && self.soft != (0.0, 0.0) {
            for l in self.strips.values() {
                l.visual.SetBrush(l.brush())?;
            }
        }
        self.soft = if self.limit() > 0.0 { now } else { (0.0, 0.0) };
        Ok(())
    }
    fn write(&mut self, cx: &Cx) -> Result<()> {
        let kids = self.scroller.Children()?;
        match (self.out.caret, &self.caret) {
            (Some(r), Some(c)) => c.place(px(r, cx.k)),
            (Some(r), None) => {
                let c = Caret::new(cx.gfx, cx.hall.st.pal.accent)?;
                kids.InsertAtTop(&c.visual)?;
                c.place(px(r, cx.k))?;
                self.caret = Some(c);
                Ok(())
            }
            (None, _) => {
                if let Some(c) = self.caret.take() {
                    kids.Remove(&c.visual)?;
                }
                Ok(())
            }
        }
    }

    /// The mark on the right edge, in units of the window onto the list: top and height.
    fn thumb(&self) -> (f32, f32) {
        let h = (self.area.h * self.area.h / self.total.max(1.0)).max(28.0).min(self.area.h);
        ((self.area.h - h) * self.scroll / self.limit().max(1.0), h)
    }
    fn mark(&self, k: f32, on: Option<Spring>) -> Result<()> {
        let (y, h) = self.thumb();
        let w = if self.held { 5.0 } else { 3.0 };
        self.thumb.SetSize(Vector2 { X: (w * k).round(), Y: (h * k).round() })?;
        self.thumb.SetIsVisible(self.limit() > 0.0)?;
        glide(&self.thumb, ((self.area.w - w - 1.0) * k).round(), y * k, on)
    }
    /// Keep the mark in sight, because the pointer is near it.
    pub fn hold(&mut self, cx: &Cx, on: bool) -> Result<()> {
        if self.held == on {
            return Ok(());
        }
        self.held = on;
        self.mark(cx.k, None)?;
        fade(&self.thumb, None, if on { 1.0 } else { 0.0 }, Duration::from_millis(if on { 90 } else { 400 }), Duration::ZERO)
    }
    /// How far below the top of the mark a point is; `None` beside it.
    pub fn grip(&self, x: f32, y: f32) -> Option<f32> {
        let (top, h) = self.thumb();
        let (x, y) = (x - self.area.x, y - self.area.y);
        (self.limit() > 0.0 && x >= self.area.w - RAIL && x <= self.area.w && y >= top && y < top + h).then_some(y - top)
    }
    /// How far to scroll for the mark to have its top there.
    pub fn at_mark(&self, y: f32) -> f32 {
        let (_, h) = self.thumb();
        (y - self.area.y) / (self.area.h - h).max(1.0) * self.limit()
    }

    pub fn go(&mut self, cx: &Cx, to: f32, on: Option<Spring>, draw: &Draw) -> Result<bool> {
        let to = to.clamp(0.0, self.limit());
        if to == self.scroll {
            return Ok(false);
        }
        (self.scroll, self.placed) = (to, to);
        self.strips(cx, false, draw)?;
        self.edges(cx)?;
        glide(&self.scroller, 0.0, -(to * cx.k).round(), on)?;
        self.mark(cx.k, on)?;
        if !self.held {
            // Show for a moment where we are.
            let a = cx.gfx.compositor.CreateScalarKeyFrameAnimation()?;
            for (t, v) in [(0.1, 1.0), (0.6, 1.0), (1.0, 0.0)] {
                a.InsertKeyFrame(t, v)?;
            }
            a.SetDuration(span(Duration::from_millis(900)))?;
            self.thumb.StartAnimation(h!("Opacity"), &a)?;
        }
        Ok(true)
    }
    /// Scroll no further than it takes to see all of `r`. `foot`: what is covered at the bottom.
    pub fn show(&mut self, cx: &Cx, r: Rect, foot: f32, on: Option<Spring>, draw: &Draw) -> Result<bool> {
        const EDGE: f32 = 10.0;
        let to = if r.y < 40.0 {
            0.0
        } else if r.y - EDGE < self.scroll {
            r.y - EDGE
        } else {
            self.scroll.max(r.bottom() + EDGE + foot - self.area.h)
        };
        self.go(cx, to, on, draw)
    }

    /// A point of the window as one of the list.
    pub fn local(&self, x: f32, y: f32) -> Option<(f32, f32)> {
        self.area.contains(x, y).then_some((x - self.area.x, y - self.area.y + self.scroll))
    }
    /// The place at a point of the list. Later ones lie on top of earlier ones.
    pub fn hit(&self, x: f32, y: f32) -> Option<usize> {
        self.out.spots.iter().rposition(|s| s.r.contains(x, y))
    }
    pub fn spot(&self, i: usize) -> Option<&Spot> {
        self.out.spots.get(i)
    }
    /// Where something in the list is in the window.
    pub fn outside(&self, r: Rect) -> Rect {
        r.offset(self.area.x, self.area.y - self.scroll)
    }

    pub fn hover(&mut self, cx: &Cx, i: Option<usize>) -> Result<()> {
        let k = cx.k;
        let time = cx.motion.content_in().mul_f32(0.6);
        let Some((r, q)) = i.and_then(|i| self.spot(i)).and_then(|s| Some((px(s.r, k), s.glow? * k))) else {
            return self.hover.as_ref().map_or(Ok(()), |f| f.hide(time));
        };
        let size = (self.area.w * k, self.total.max(self.area.h) * k);
        let fits = |f: &Frame| f.visual.Size().is_ok_and(|s| s.X >= size.0 && s.Y >= size.1);
        if !self.hover.as_ref().is_some_and(fits) {
            if let Some(f) = self.hover.take() {
                self.scroller.Children()?.Remove(&f.visual)?;
            }
            let f = Frame::new(cx.gfx, size, 0.0, cx.hall.st.pal.glow)?;
            self.scroller.Children()?.InsertAtTop(&f.visual)?;
            self.hover = Some(f);
        }
        let f = self.hover.as_ref().unwrap();
        // Along a row or a column the highlight slides, across the page it does not.
        let near = f.at().is_some_and(|a| (a.w - r.w).abs() < 1.0 && (a.cx() - r.cx()).abs().min((a.cy() - r.cy()).abs()) < 1.0 && (a.cx() - r.cx()).hypot(a.cy() - r.cy()) < r.w.max(r.h) * 1.6);
        f.go(r, q, cx.motion.feedback().filter(|_| near), time)
    }
    /// A place gives way under the finger and lights up from there. Returns the light and when it is out.
    pub fn press(&mut self, cx: &Cx, i: usize, at: Option<(f32, f32)>) -> Result<Option<(Visual, Duration)>> {
        let k = cx.k;
        if let Some(f) = &self.hover {
            let (by, on) = if at.is_some() { (2.0 * k, cx.motion.feedback()) } else { (0.0, cx.motion.bounce()) };
            f.squeeze(by, on)?;
        }
        let time = cx.motion.bloom();
        let Some(((x, y), (r, q))) = at.zip(self.spot(i).and_then(|s| Some((s.r, s.glow?)))).filter(|_| !time.is_zero()) else { return Ok(None) };
        let c = cx.hall.st.pal.glow;
        let v = play::bloom(cx.gfx, px(r, k), q * k, (x * k, y * k), c.alpha((c.a * 3.2).min(0.5)), time)?;
        self.scroller.Children()?.InsertAtTop(&v)?;
        Ok(Some((v.cast()?, time)))
    }
    /// The caret in the window, for input methods.
    pub fn caret(&self) -> Option<Rect> {
        self.out.caret.map(|r| self.outside(r))
    }
}
