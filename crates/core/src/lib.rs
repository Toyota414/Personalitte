//! Everything the shell decides without asking Windows. All of it is unit-tested.
pub mod agents;
pub mod bubble;
pub mod calc;
pub mod codes;
pub mod config;
pub mod date;
pub mod edit;
pub mod feeds;
pub mod files;
pub mod i18n;
pub mod ics;
pub mod layout;
pub mod looks;
pub mod pack;
pub mod quickadd;
pub mod release;
pub mod removal;
pub mod search;
pub mod stash;
pub mod store;
pub mod tasks;
pub mod toast;
pub mod tray_menu;
pub mod usage;

pub use smooth_shapes::{color, geom, rect, Rect};

/// The product name. It lives in `brand.toml`, together with where new versions come from.
pub const APP: &str = env!("BRAND_NAME");
/// How Windows, and the bar, tell the windows of the file manager from others.
pub const FILES: &str = "Islands.Files";
/// What the program is called as a file.
pub const EXE: &str = env!("BRAND_FILE");
/// What it was called before; empty when it never had another name.
pub const FORMERLY: &str = env!("BRAND_FORMERLY");
