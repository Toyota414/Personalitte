//! A window of the file manager in a picture, with made-up files in it: `app --render files out.png`.
use super::pane::*;
use super::pics::{Key, Pics};
use super::plan::plan;
use super::view::Scene;
use super::Bill;
use crate::state::{Field, State};
use crate::ui::{Ctx, Ui};
use smooth_compose::{Gfx, Painter};
use smooth_core::color::{rgb, Color};
use smooth_core::edit::TextBox;
use smooth_core::files::{Entry, Ground, Layout, Marks, Place, Settings, View};
use smooth_core::i18n::{plural, tr};
use smooth_core::{rect, Rect};
use smooth_platform::folder::{Disk, DiskKind, Known, Spot};
use smooth_platform::image::Pixels;
use std::rc::Rc;
use std::time::Instant;
use windows::core::Result;

const ME: &str = r"C:\Users\Ada";

/// A landscape nobody has been to.
fn scene(n: u32, w: u32, h: u32) -> Pixels {
    let hue = |a: f32| Color::from_hsl((n as f32 * 67.0 + a).rem_euclid(360.0), 0.55, 0.55);
    let (sky, sun, hill) = (hue(200.0), hue(20.0), hue(140.0));
    let mut bgra = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let (u, v) = (x as f32 / w as f32, y as f32 / h as f32);
            let mut c = sky.mix(sun, v * 1.1).mix(Color::WHITE, 0.12);
            if (u - 0.7).hypot((v - 0.34) * h as f32 / w as f32) < 0.09 {
                c = sun.mix(Color::WHITE, 0.7);
            }
            for (i, at) in [(0u32, 0.56), (1, 0.7), (2, 0.84)] {
                let line = at + 0.07 * ((u * (5.0 + i as f32 * 2.0) + (n + i) as f32).sin());
                if v > line {
                    c = hill.mix(Color::BLACK, 0.25 + 0.2 * i as f32);
                }
            }
            let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0) as u8;
            bgra.extend_from_slice(&[q(c.b), q(c.g), q(c.r), 255]);
        }
    }
    Pixels { w, h, bgra }
}

fn hall(st: State) -> Hall {
    let known = |spot, name: &str| Known { spot, path: format!("{ME}\\{name}"), name: tr_name(spot).into() };
    let mut h = Hall::new(st, Settings::default(), Pics::default());
    h.known = vec![
        known(Spot::Desktop, "Desktop"),
        known(Spot::Downloads, "Downloads"),
        known(Spot::Documents, "Documents"),
        known(Spot::Pictures, "Pictures"),
        known(Spot::Music, "Music"),
        known(Spot::Videos, "Videos"),
    ];
    const GB: u64 = 1 << 30;
    h.disks = vec![
        Disk { path: "C:\\".into(), name: "Windows".into(), kind: DiskKind::Fixed, total: 953 * GB, free: 296 * GB },
        Disk { path: "D:\\".into(), name: "Backup".into(), kind: DiskKind::Removable, total: 119 * GB, free: 6 * GB },
    ];
    h.recent = files(h.st.now)[6..11].iter().map(|e| Entry { dir: Some(format!("{ME}\\Documents")), ..e.clone() }).collect();
    h
}
fn tr_name(s: Spot) -> &'static str {
    match s {
        Spot::Desktop => tr("Desktop"),
        Spot::Downloads => tr("Downloads"),
        Spot::Documents => tr("Documents"),
        Spot::Pictures => tr("Pictures"),
        Spot::Music => tr("Music"),
        Spot::Videos => tr("Videos"),
        Spot::Cloud => "OneDrive",
    }
}
fn files(now: i64) -> Vec<Entry> {
    let mut at = 1200;
    let mut one = |name: &str, folder, size| {
        at = at * 5 / 3 + 900;
        Entry { name: name.into(), folder, size, modified: now - at, ..Default::default() }
    };
    vec![
        one("Garden", true, 0),
        one("Invoices 2026", true, 0),
        one("Recipes", true, 0),
        one("Trip to the lighthouse", true, 0),
        one("Drawings", true, 0),
        one("Old computer", true, 0),
        one("Harbour at dawn.jpg", false, 4_820_113),
        one("Tide table.pdf", false, 311_204),
        one("Letter to the harbour office about the keys.txt", false, 48_211),
        one("Budget.txt", false, 93_004),
        one("Hills.png", false, 2_200_861),
        one("Northern Lights.mp3", false, 8_301_550),
        one("The boat leaves.mp4", false, 184_002_113),
        one("notes.txt", false, 2_113),
        one("Photos from the island.zip", false, 912_004_113),
        one("Second pier.jpg", false, 3_914_022),
        one("boat.rs", false, 14_822),
        one("Slides for Thursday.pdf", false, 5_120_334),
    ]
}

/// What `name` shows: settings, tabs, whatever is going on, and a menu.
fn stage(name: &str, st: State) -> Option<(Hall, Pane, Option<Bill>)> {
    let mut h = hall(st);
    let docs = Place::Folder(format!("{ME}\\Documents"));
    let now = h.st.now;
    let tab = |at: Place| {
        let mut t = Tab::new(1, at);
        t.stage = Stage::Ready;
        t
    };
    let mut t = tab(Place::Home);
    t.trail.go(docs);
    t.all = files(now);
    t.marks = Marks::new(t.all.len());
    for (i, e) in t.all.iter().enumerate().filter(|e| e.1.name.ends_with(".jpg") || e.1.name.ends_with(".png")) {
        let path = t.path(e);
        for px in [32, 40, 48, 64, 80, 96, 128, 160, 192] {
            h.pics.put(Key::Inside(path.clone(), e.modified), px, Some(scene(i as u32, px as u32, px as u32 * 3 / 4)));
        }
    }
    let mut p = Pane::new(t);
    let mut menu = None;
    let mark = |p: &mut Pane, v: &[usize]| v.iter().for_each(|i| p.tabs[0].marks.set(*i, true));
    for word in name.split('-') {
        match word {
            "files" => {}
            "panel" => h.set.layout = Layout::Panel,
            "glass" => h.set.ground = Ground::Glass,
            "list" => h.set.view = View::List,
            "home" => p.tabs = vec![tab(Place::Home)],
            "marked" => mark(&mut p, &[6, 10, 15]),
            "tune" => p.tune = true,
            "blue" => h.set.folders = "accent".into(),
            "tabs" => p.tabs.extend([tab(Place::Folder(format!("{ME}\\Pictures"))), tab(Place::Bin)]),
            "empty" => (p.tabs[0].all, p.tabs[0].marks) = (vec![], Marks::default()),
            "rename" => {
                mark(&mut p, &[13]);
                p.rename = Some(13);
                h.st.field = Some(Field::Rename);
                let mut t = TextBox::new("notes.txt");
                (t.anchor, t.caret) = (0, 5);
                h.st.drafts.insert(Field::Rename, t);
            }
            "work" => {
                p.jobs = vec![Working {
                    id: 1,
                    text: tr("Copying {}").replace("{}", &plural(12, "item", "items", ["element", "elementy", "elementów"], ["item", "itens"])),
                    done: 0.46,
                    since: Instant::now().checked_sub(std::time::Duration::from_secs(9)).unwrap_or_else(Instant::now),
                    stop: Default::default(),
                }];
            }
            "ask" => {
                mark(&mut p, &[6, 10]);
                p.ask = Some(Ask {
                    title: tr("Delete for good?").into(),
                    text: tr("{} will not go to the recycle bin and cannot be brought back.").replace("{}", &plural(2, "item", "items", ["element", "elementy", "elementów"], ["item", "itens"])),
                    yes: tr("Delete").into(),
                    bad: true,
                    then: Then::EmptyBin,
                });
            }
            "said" => p.said = Some(Said { text: tr("Moved to the recycle bin").into(), bad: false, act: Some((tr("Undo").into(), super::Do::Undo)) }),
            "what" => {
                mark(&mut p, &[1]);
                menu = Some(Bill::Files);
            }
            "view" => menu = Some(Bill::View),
            "new" => menu = Some(Bill::New),
            "here" => {
                (h.undo, h.paste) = (1, true);
                menu = Some(Bill::Here);
            }
            _ => return None,
        }
    }
    Some((h, p, menu))
}

pub fn picture(gfx: &Rc<Gfx>, name: &str, st: State, size: (f32, f32), scale: f32) -> Option<Result<(u32, u32, Vec<u8>)>> {
    let (h, p, menu) = stage(name, st)?;
    let edge = 40.0;
    let (w, high) = (size.0 + edge * 2.0, size.1 + edge * 2.0);
    let (pw, ph) = ((w * scale).round() as u32, (high * scale).round() as u32);
    let draw = |c: &mut Painter| all(c, &h, &p, menu.as_ref(), size, edge);
    let mut px = gfx.offscreen(pw, ph, scale, draw);
    // The first time shows which icons are needed.
    if h.pics.wait() {
        px = gfx.offscreen(pw, ph, scale, draw);
    }
    Some(px.map(|px| (pw, ph, px)))
}

fn all(p: &mut Painter, h: &Hall, pane: &Pane, menu: Option<&Bill>, size: (f32, f32), edge: f32) {
    let pal = h.st.pal;
    match &h.st.wallpaper {
        Some(b) => p.image(b, p.area(), 0.0, 1.0),
        None => p.fill_gradient(p.area(), 0.0, &[(0.0, rgb(0x3a4a7a)), (1.0, rgb(0xb0688c))], true),
    }
    let a = plan(&h.set, size, super::shown(h, pane));
    let s = Scene { hall: h, pane, plan: &a };
    let ctx = Ctx { apps: 0, monitor: 0, w: size.0, h: size.1 };
    let at = |r: Rect| r.offset(edge, edge);
    for (r, q) in &a.plates {
        for i in 0..14 {
            let o = (14 - i) as f32 * 1.6;
            p.fill(at(*r).inset(-o, -o).offset(0.0, 5.0), q + o, Color::BLACK.alpha(0.022));
        }
        p.fill(at(*r), *q, pal.solid);
        p.stroke(at(*r), *q, 1.0, pal.rim);
    }
    let part = |p: &mut Painter, r: Rect, draw: &dyn Fn(&mut Ui)| {
        p.clip(at(r));
        p.inner(at(r), |p| {
            let mut ui = Ui::new(p, &h.st, ctx);
            draw(&mut ui);
            let caret = ui.out.caret;
            if let Some(c) = caret {
                p.fill(c, 0.0, pal.accent);
            }
        });
        p.unclip();
    };
    // What scrolls is as long as it wants to be.
    let long = |p: &mut Painter, r: Rect, draw: &dyn Fn(&mut Ui)| {
        p.clip(at(r));
        p.inner(rect(r.x + edge, r.y + edge, r.w, 4000.0), |p| draw(&mut Ui::new(p, &h.st, ctx)));
        p.unclip();
    };
    part(p, a.top(), &|ui| s.top(ui));
    if let Some(r) = a.side {
        if h.set.layout == Layout::Panel {
            p.fill(at(r), a.corner, pal.card);
        }
        long(p, r, &|ui| _ = s.side(ui));
    }
    if h.set.layout == Layout::Panel {
        p.fill(at(a.main), a.corner, pal.card.alpha(pal.card.a * 0.62));
    }
    if let Some(r) = a.head {
        part(p, r, &|ui| s.head(ui));
    }
    long(p, a.body, &|ui| _ = s.body(ui, rect(0.0, 0.0, a.body.w, a.body.h)));
    if let Some(r) = a.tune {
        if h.set.layout == Layout::Panel {
            p.fill(at(r), a.corner, pal.card.alpha(pal.card.a * 0.62));
        }
        long(p, r, &|ui| _ = s.tune(ui));
    }
    if let Some((w, high)) = s.isle_size(p.shared()) {
        let r = rect((a.main.cx() - w / 2.0).round(), a.main.bottom() - high - 12.0, w, high);
        glass(p, at(r), high / 2.0 * h.set.round, &pal);
        part(p, r, &|ui| s.isle(ui));
    }
    if let Some(q) = &pane.ask {
        a.plates.iter().for_each(|(r, q)| p.fill(at(*r), *q, Color::BLACK.alpha(0.5)));
        let (w, high) = s.ask_size(p.shared(), q);
        let r = rect(0.0, 0.0, size.0, size.1).center(w, high);
        glass(p, at(r), 24.0 * h.set.round, &pal);
        part(p, r, &|ui| s.ask(ui, q));
    }
    if let Some(b) = menu {
        let mut ui = Ui::new(p, &h.st, ctx);
        super::pop::paint(&mut ui, h, pane, b, (a.main.x + 190.0, a.body.y + 120.0));
    }
}
/// Something that floats over the rest.
fn glass(p: &Painter, r: Rect, q: f32, pal: &smooth_core::color::Palette) {
    for i in 0..10 {
        let o = (10 - i) as f32 * 1.5;
        p.fill(r.inset(-o, -o).offset(0.0, 4.0), q + o, Color::BLACK.alpha(0.03));
    }
    p.fill(r, q, super::raised(pal));
    p.stroke(r, q, 1.0, pal.line);
}
