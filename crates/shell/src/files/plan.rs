//! Where everything is in a window of the file manager.
use smooth_core::files::{Layout, Settings};
use smooth_core::{rect, Rect};

/// Between islands, and between parts of the panel.
pub const GAP: f32 = 10.0;
/// Around everything in the panel.
const PAD: f32 = 12.0;
/// Height of the islands on top, the same as the bar.
pub const TOP: f32 = 42.0;
const TABS: f32 = 34.0;
/// Width of the panel with everything that can be changed.
const TUNE: f32 = 296.0;
/// What the files need at least before something else has to go.
const ROOM: f32 = 330.0;
/// Smaller than this the window does not get.
pub const LEAST: (f32, f32) = (440.0, 330.0);

/// What decides where things are, besides the settings.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Shown {
    pub tabs: usize,
    /// There are titles above the files.
    pub head: bool,
    /// Something is being searched for.
    pub seeking: bool,
    pub tune: bool,
    /// The window fills the screen.
    pub full: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plan {
    pub size: (f32, f32),
    /// There is no room for every button.
    pub tight: bool,
    /// The window fills the screen.
    pub full: bool,
    /// What the window is made of, with the corners of each piece.
    pub plates: Vec<(Rect, f32)>,
    pub tabs: Option<Rect>,
    /// Back, forward, up.
    pub nav: Rect,
    /// In a narrow window the search takes its place.
    pub crumbs: Option<Rect>,
    pub seek: Rect,
    pub tools: Rect,
    /// Minimise, maximise, close.
    pub control: Rect,
    pub side: Option<Rect>,
    /// The card or island the files lie on, and its corners.
    pub main: Rect,
    pub corner: f32,
    /// What is above the files and does not scroll with them.
    pub head: Option<Rect>,
    pub body: Rect,
    pub tune: Option<Rect>,
}

pub fn plan(set: &Settings, size: (f32, f32), on: Shown) -> Plan {
    let round = set.round;
    let islands = set.layout == Layout::Islands;
    let edge = match (islands, on.full) {
        (false, _) => PAD,
        // Up against the edges of the screen they would look cut off.
        (true, true) => GAP,
        (true, false) => 0.0,
    };
    let whole = rect(0.0, 0.0, size.0, size.1);
    let mut a = whole.inset(edge, edge);
    let mut p = Plan { size, tight: size.0 < 620.0, full: on.full, ..Default::default() };
    if !islands {
        p.plates.push((whole, if on.full { 0.0 } else { 26.0 * round }));
    }
    if on.tabs > 1 {
        p.tabs = Some(a.cut_top(TABS));
        a.cut_top(8.0);
    }
    let mut row = a.cut_top(TOP);
    a.cut_top(GAP);
    let pill = |buttons: usize| (TOP - 6.0) * buttons as f32 + 6.0;
    p.nav = row.cut_left(pill(if p.tight { 2 } else { 3 }));
    row.cut_left(GAP);
    p.control = row.cut_right(pill(3));
    row.cut_right(GAP);
    p.tools = row.cut_right(pill(if p.tight { 2 } else { 4 }));
    row.cut_right(GAP);
    // The address needs its room more than the search does.
    let wide = row.w > 480.0;
    if on.seeking && !wide {
        p.seek = row;
    } else {
        p.seek = row.cut_right(if wide { (row.w * 0.32).clamp(180.0, 260.0) } else { TOP });
        row.cut_right(GAP);
        p.crumbs = Some(row).filter(|r| r.w > 40.0);
    }
    if on.tune {
        p.tune = Some(a.cut_right(TUNE.min(a.w)));
        a.cut_right(GAP);
    }
    if set.sidebar && a.w - set.side_width > ROOM {
        p.side = Some(a.cut_left(set.side_width));
        a.cut_left(GAP);
    }
    p.main = a;
    p.corner = if islands { 24.0 } else { 20.0 } * round;
    if islands {
        let pill = |r: Rect| (r, r.h / 2.0 * round);
        p.plates.extend(p.tabs.map(pill));
        p.plates.extend([p.nav, p.seek, p.tools, p.control].map(pill));
        p.plates.extend(p.crumbs.map(pill));
        p.plates.extend([p.side, Some(p.main), p.tune].into_iter().flatten().map(|r| (r, p.corner)));
    }
    let mut inner = p.main.inset(6.0, 6.0);
    if on.head {
        p.head = Some(inner.cut_top(30.0));
        inner.cut_top(2.0);
    }
    p.body = inner;
    p
}
impl Plan {
    /// Minimise, maximise, close: each of them, and what belongs to it. When the window fills the screen that goes up to the edge,
    /// because the corner of a screen is the easiest place to hit of all.
    pub fn controls(&self) -> [(Rect, Rect); 3] {
        let cells = self.control.inset(3.0, 3.0).columns(3, 0.0);
        std::array::from_fn(|i| {
            let r = cells[i];
            // With tabs above them there are those in between.
            let top = if self.full && self.tabs.is_none_or(|t| t.y > r.y || t.right() <= r.x) { 0.0 } else { r.y };
            let right = if self.full && i == 2 { self.size.0 } else { r.right() };
            (r, rect(r.x, top, right - r.x, r.bottom() - top))
        })
    }
    /// The strip with the buttons, for whatever is painted on top.
    pub fn top(&self) -> Rect {
        rect(0.0, 0.0, self.size.0, self.nav.bottom() + 2.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nothing_lies_on_anything_else() {
        for layout in [Layout::Panel, Layout::Islands] {
            for size in [LEAST, (620.0, 400.0), (1080.0, 680.0), (3000.0, 1600.0)] {
                for (tabs, head, full, tune, seeking) in [(1, false, false, false, false), (5, true, false, true, false), (2, true, true, false, true)] {
                    let set = Settings { layout, ..Default::default() };
                    let p = plan(&set, size, Shown { tabs, head, full, tune, seeking });
                    let mut all = vec![p.nav, p.seek, p.tools, p.control];
                    all.extend([p.tabs, p.crumbs, p.side, p.tune].into_iter().flatten());
                    // In the smallest window the settings are all there is room for.
                    let hidden = p.main.w < 100.0;
                    assert!(!hidden || p.tune.is_some());
                    if !hidden {
                        all.push(p.main);
                        assert!(p.body.h > 100.0 && p.body.y >= p.head.map_or(p.main.y, |h| h.bottom()) && p.body.bottom() <= p.main.bottom());
                    }
                    for (i, a) in all.iter().enumerate() {
                        assert!(a.x >= 0.0 && a.y >= 0.0 && a.right() <= size.0 + 0.01 && a.bottom() <= size.1 + 0.01, "{layout:?} {size:?} {a:?}");
                        assert!(a.w >= 30.0 && a.h >= 30.0, "{layout:?} {size:?} {i} {a:?}");
                        for b in &all[i + 1..] {
                            assert!(a.right() <= b.x || b.right() <= a.x || a.bottom() <= b.y || b.bottom() <= a.y, "{layout:?} {size:?} {a:?} {b:?}");
                        }
                    }
                }
            }
        }
    }
    #[test]
    fn the_corner_of_the_screen_closes() {
        for layout in [Layout::Panel, Layout::Islands] {
            let of = |full, tabs| plan(&Settings { layout, ..Default::default() }, (1920.0, 1000.0), Shown { full, tabs, ..Default::default() }).controls();
            assert!(of(false, 1).iter().all(|(r, reach)| r == reach));
            let [small, large, close] = of(true, 1);
            assert!(close.1.contains(1919.5, 0.5) && large.1.contains(large.0.cx(), 0.5) && small.1.contains(small.0.cx(), 0.5));
            assert!(large.1.right() <= close.1.x && small.1.right() <= large.1.x);
        }
    }
    #[test]
    fn a_narrow_window_has_no_side() {
        let set = Settings::default();
        let one = |w| plan(&set, (w, 400.0), Shown { tabs: 1, ..Default::default() });
        assert!(one(500.0).side.is_none());
        assert!(one(900.0).side.is_some());
        // The search takes the place of the address there, and only there.
        let seek = |w| plan(&set, (w, 400.0), Shown { tabs: 1, seeking: true, ..Default::default() });
        assert!(seek(500.0).crumbs.is_none() && seek(1100.0).crumbs.is_some());
    }
}
