//! Claude Code, and with it the Code tab of the Claude app. It loads small extensions from a folder of its own, and
//! tells them after every answer how much of the plan is used. That is the documented way to know. Ours writes the
//! two numbers into one file here. Nobody's account, login or messages are touched, and nothing goes online.
use serde_json::to_string;
use smooth_core::store::{read, write_atomic};
use smooth_core::usage::{claude_app, claude_kept, claude_told, Plan};
use smooth_core::APP;
use std::path::{Path, PathBuf};

/// Whether its limits can be known.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Claude {
    /// It is not on this computer.
    #[default]
    Missing,
    /// It is, and nobody has connected it yet.
    Found,
    /// Connected, but no conversation has said anything yet.
    Waiting,
    Connected,
}
impl Claude {
    pub fn on(self) -> bool {
        matches!(self, Claude::Waiting | Claude::Connected)
    }
}

/// Also the name in Claude's own list. It stays the same when the program gets another one.
const ID: &str = "bar-limits";
const FILES: [(&str, &str); 3] = [
    (".claude-plugin/plugin.json", include_str!("../bar-limits/plugin.json")),
    ("hooks/hooks.json", include_str!("../bar-limits/hooks.json")),
    ("hooks/register.ts", include_str!("../bar-limits/register.ts")),
];

fn moved() -> Option<PathBuf> {
    std::env::var_os("CLAUDE_CONFIG_DIR").filter(|v| !v.is_empty()).map(PathBuf::from)
}
fn user() -> PathBuf {
    std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_default()
}
fn home() -> PathBuf {
    moved().unwrap_or_else(|| user().join(".claude"))
}
fn extension(home: &Path) -> PathBuf {
    home.join("skills").join(ID)
}
/// Where the extension leaves the numbers. Not in our own folder: the Claude app is a packaged one, and Windows
/// quietly puts what such an app writes under AppData somewhere else.
fn told(home: &Path) -> PathBuf {
    home.join(format!("{ID}.json"))
}
/// The files as this version writes them.
fn files(home: &Path) -> Vec<(PathBuf, String)> {
    let path = to_string(&told(home).to_string_lossy().replace('\\', "/")).unwrap_or_default();
    FILES.iter().map(|(f, text)| (extension(home).join(f), text.replace("'{file}'", &path).replace("{app}", APP))).collect()
}

fn state_in(home: &Path) -> Claude {
    if extension(home).join(FILES[0].0).is_file() {
        if told(home).is_file() {
            Claude::Connected
        } else {
            Claude::Waiting
        }
    } else if home.is_dir() {
        Claude::Found
    } else {
        Claude::Missing
    }
}
fn connect_in(home: &Path) -> std::io::Result<()> {
    for (f, text) in files(home) {
        std::fs::create_dir_all(f.parent().unwrap_or(&f))?;
        write_atomic(&f, text.as_bytes())?;
    }
    Ok(())
}
/// Only what we put there, and the folders if nothing else is in them.
fn disconnect_in(home: &Path) {
    for (f, _) in files(home) {
        let _ = std::fs::remove_file(&f);
        let _ = f.parent().map(std::fs::remove_dir);
    }
    let _ = std::fs::remove_dir(extension(home));
    let _ = std::fs::remove_file(told(home));
}

pub fn state() -> Claude {
    state_in(&home())
}
/// Called only when the user asks for it.
pub fn connect() -> std::io::Result<()> {
    connect_in(&home())
}
pub fn disconnect() {
    disconnect_in(&home());
}
/// Another version of this program may write it differently.
pub fn keep() {
    let home = home();
    if state_in(&home).on() && files(&home).iter().any(|(f, text)| read(f).as_ref() != Some(text)) {
        let _ = connect_in(&home);
    }
}

/// Where the Claude app keeps a history of percentages, the newest there is. Each edition of it has a folder of its own.
fn history() -> Option<PathBuf> {
    let dir = |v: &str| std::env::var_os(v).map(PathBuf::from);
    let editions = std::fs::read_dir(dir("LOCALAPPDATA")?.join("Claude-Data")).into_iter().flatten().flatten().map(|e| e.path());
    let files = editions.chain(dir("APPDATA").map(|d| d.join("Claude"))).map(|d| d.join("plan-usage-history.json"));
    Some(files.filter_map(|f| Some((f.metadata().ok()?.modified().ok()?, f))).max_by_key(|f| f.0)?.1)
}
/// Does the Claude app write its limits down here?
pub fn app() -> bool {
    history().is_some()
}
/// What is known without asking anybody: from the extension, from what Claude Code itself remembers, and from the
/// Claude app.
pub fn plans(now: i64) -> impl Iterator<Item = Plan> {
    let kept = moved().unwrap_or_else(user).join(".claude.json");
    read(&told(&home())).and_then(|t| claude_told(&t)).into_iter().chain(read(&kept).and_then(|t| claude_kept(&t, now))).chain(history().and_then(|f| claude_app(&read(&f)?, now)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comes_and_goes_without_a_trace() {
        let home = std::env::temp_dir().join(format!("islands-claude-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        assert_eq!(state_in(&home), Claude::Missing);
        // Somebody already has an extension of their own.
        let other = home.join("skills").join("other").join("SKILL.md");
        std::fs::create_dir_all(other.parent().unwrap()).unwrap();
        std::fs::write(&other, "mine").unwrap();
        assert_eq!(state_in(&home), Claude::Found);
        connect_in(&home).unwrap();
        assert_eq!(state_in(&home), Claude::Waiting);
        let all = files(&home);
        for (f, text) in &all {
            assert_eq!(read(f).as_ref(), Some(text));
            assert!(!text.contains("{app}") && !text.contains("{file}"), "{text}");
        }
        for f in &all[..2] {
            assert!(serde_json::from_str::<serde_json::Value>(&f.1).is_ok(), "{}", f.1);
        }
        let said = format!("const FILE = \"{}\"", told(&home).to_string_lossy().replace('\\', "/"));
        assert!(all[2].1.contains(&said), "{}", all[2].1);
        std::fs::write(told(&home), "{}").unwrap();
        assert_eq!(state_in(&home), Claude::Connected);
        disconnect_in(&home);
        assert_eq!(state_in(&home), Claude::Found);
        assert!(!extension(&home).exists() && !told(&home).exists());
        assert_eq!(read(&other).as_deref(), Some("mine"));
        let _ = std::fs::remove_dir_all(&home);
    }
}
