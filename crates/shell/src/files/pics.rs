//! Pictures of files: what is in them, or the icon of their kind. Only what can be seen is loaded, and what has not
//! been seen for a while goes when room is needed.
use crate::files::News;
use crate::jobs::{Link, Msg};
use smooth_compose::Bitmap;
use smooth_core::files::Entry;
use smooth_platform::image::Pixels;
use smooth_platform::util::thread;
use smooth_platform::{apps, folder};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::{Arc, Condvar, Mutex};

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Key {
    /// All files with this extension.
    Kind(String),
    /// The icon of one file.
    Own(String),
    /// What is in a file that was changed then.
    Inside(String, i64),
}
type Want = (Key, i32);

struct Slot {
    pic: Option<Rc<Bitmap>>,
    /// It has been asked for and did not come yet.
    due: bool,
    used: Cell<u64>,
}

/// Bytes of pictures to keep that cannot be seen.
const ROOM: usize = 10 << 20;
/// These have icons of their own.
const OWN: [&str; 11] = ["exe", "lnk", "ico", "url", "cur", "ani", "scr", "cpl", "msc", "appref-ms", "library-ms"];
/// Nothing in these can be made a picture of.
const PLAIN: [&str; 30] = [
    "dll", "sys", "txt", "log", "ini", "cfg", "json", "xml", "yml", "yaml", "toml", "md", "zip", "rar", "7z", "gz", "tar", "iso", "bat", "cmd", "ps1", "sh", "js", "ts", "rs", "py", "c", "cpp", "h",
    "css",
];

#[derive(Default)]
struct Queue {
    want: Vec<Want>,
    /// Being worked on.
    busy: HashSet<Want>,
    end: bool,
}
pub struct Pics {
    have: RefCell<HashMap<Want, Slot>>,
    want: RefCell<Vec<Want>>,
    queue: Arc<(Mutex<Queue>, Condvar)>,
    turn: Cell<u64>,
    /// Extensions of which nothing ever gave a picture, and how often that was tried.
    dull: RefCell<HashMap<String, u32>>,
}
impl Default for Pics {
    /// Loads nothing by itself.
    fn default() -> Self {
        Pics { have: Default::default(), want: Default::default(), queue: Default::default(), turn: Cell::new(0), dull: Default::default() }
    }
}
impl Drop for Pics {
    fn drop(&mut self) {
        self.queue.0.lock().unwrap().end = true;
        self.queue.1.notify_all();
    }
}

fn load(key: &Key, px: i32) -> Option<Pixels> {
    match key {
        Key::Kind(ext) => folder::kind_icon(ext, px),
        Key::Own(path) => apps::icon(path, px),
        Key::Inside(path, _) => folder::picture(path, px),
    }
}

impl Pics {
    pub fn start(link: &Link) -> Pics {
        let me = Pics::default();
        for _ in 0..3 {
            let (link, q) = (link.clone(), me.queue.clone());
            thread("pictures", move || loop {
                let next = {
                    let mut l = q.0.lock().unwrap();
                    loop {
                        if l.end {
                            return;
                        }
                        // The last one asked for is the one that is looked at.
                        if let Some(w) = l.want.pop() {
                            l.busy.insert(w.clone());
                            break w;
                        }
                        l = q.1.wait(l).unwrap();
                    }
                };
                let p = load(&next.0, next.1);
                q.0.lock().unwrap().busy.remove(&next);
                link.send(Msg::News(News::Pic(next.0, next.1, p)));
            });
        }
        me
    }
    /// The picture for a file, the best there is so far. The flag: it shows what is in the file.
    pub fn of(&self, e: &Entry, path: &str, px: i32, previews: bool) -> Option<(Rc<Bitmap>, bool)> {
        let ext = e.ext();
        let own = OWN.contains(&ext.as_str());
        let inside = previews && !own && !e.cloud && e.size > 0 && !PLAIN.contains(&ext.as_str()) && self.dull.borrow().get(&ext).is_none_or(|n| *n < 4);
        if inside {
            if let Some(b) = self.get(Key::Inside(path.into(), e.modified), px) {
                return Some((b, true));
            }
        }
        let kind = self.get(if own { Key::Own(path.into()) } else { Key::Kind(ext) }, px);
        // The shield and the arrow of a program take a while longer than what all of them look like.
        kind.or_else(|| if own { self.get(Key::Kind(e.ext()), px) } else { None }).map(|b| (b, false))
    }
    /// The icon of one file or folder.
    pub fn own(&self, path: &str, px: i32) -> Option<Rc<Bitmap>> {
        self.get(Key::Own(path.into()), px)
    }
    fn get(&self, key: Key, px: i32) -> Option<Rc<Bitmap>> {
        let w = (key, px);
        let have = self.have.borrow();
        match have.get(&w) {
            Some(s) => {
                s.used.set(self.turn.get());
                if s.due {
                    self.want.borrow_mut().push(w);
                }
                s.pic.clone()
            }
            None => {
                self.want.borrow_mut().push(w);
                None
            }
        }
    }
    /// After painting: load what was missed, and nothing else that still waits.
    pub fn ask(&self) {
        let mut want: Vec<Want> = self.want.take();
        if want.is_empty() {
            return;
        }
        let mut seen = HashSet::new();
        want.retain(|w| seen.insert(w.clone()));
        let mut have = self.have.borrow_mut();
        for w in &want {
            have.entry(w.clone()).or_insert(Slot { pic: None, due: true, used: Cell::new(self.turn.get()) });
        }
        // From top to bottom, as it is read; the threads take from the end.
        want.reverse();
        let mut q = self.queue.0.lock().unwrap();
        want.retain(|w| !q.busy.contains(w));
        q.want = want;
        drop(q);
        self.queue.1.notify_all();
    }
    /// A new round of painting begins.
    pub fn next(&self) {
        self.turn.set(self.turn.get() + 1);
    }
    pub fn put(&self, key: Key, px: i32, p: Option<Pixels>) {
        if let Key::Inside(path, _) = &key {
            let ext = smooth_core::files::ext(path).to_lowercase();
            let mut dull = self.dull.borrow_mut();
            match p {
                Some(_) => drop(dull.insert(ext, 0)),
                None => *dull.entry(ext).or_default() += 1,
            }
        }
        let mut have = self.have.borrow_mut();
        let pic = p.map(|p| Bitmap::new(p.w, p.h, p.bgra));
        have.insert((key, px), Slot { pic, due: false, used: Cell::new(self.turn.get()) });
        let size = |s: &Slot| s.pic.as_ref().map_or(0, |b| b.bgra.len());
        let mut total: usize = have.values().map(size).sum();
        if total > ROOM {
            // What was seen last stays, however much it is.
            let now = self.turn.get();
            let mut old: Vec<_> = have.iter().filter(|s| s.1.used.get() + 2 < now && !s.1.due).map(|s| (s.1.used.get(), s.0.clone(), size(s.1))).collect();
            old.sort_by_key(|o| o.0);
            for (_, k, n) in old {
                if total <= ROOM / 2 {
                    break;
                }
                have.remove(&k);
                total -= n;
            }
        }
    }
    /// Load what is wanted here and now; for pictures of the interface.
    pub fn wait(&self) -> bool {
        let want: HashSet<Want> = self.want.take().into_iter().collect();
        for (k, px) in &want {
            self.put(k.clone(), *px, load(k, *px));
        }
        !want.is_empty()
    }
}
