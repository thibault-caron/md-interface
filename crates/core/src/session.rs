//! What a folder had open: its tabs and panels, in one small file per
//! folder, `sessions/` next to `state.json`. Not found, unreadable or
//! read-only: nothing is restored.

use std::{
    io,
    ops::Range,
    path::{Path, PathBuf},
};

use gpui_kit::App;
use serde_json::{Value, json};

use crate::{UiState, ViewMode, stored_path::StoredPaths};

/// Sessions kept: those of the folders used last.
const MAX_SESSIONS: usize = 100;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Session {
    pub tabs: Vec<TabState>,
    /// The tab shown, by index in `tabs`.
    pub active: usize,
    /// The left, right and bottom docks.
    pub docks: [DockState; 3],
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TabState {
    pub path: PathBuf,
    /// `None`: the default for the file.
    pub mode: Option<ViewMode>,
    /// Visual mode takes no edit.
    pub locked: bool,
    /// In bytes. The file may have changed since: not always in it.
    pub selection: Range<usize>,
    /// The line at the top of the view, from 0.
    pub top: usize,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DockState {
    pub open: bool,
    /// The id of the panel shown, or to show when it opens.
    pub panel: Option<String>,
}

impl Session {
    /// The same tabs, modes and docks: only places in the files differ.
    pub fn same_layout(&self, other: &Self) -> bool {
        let tab = |t: &TabState| (t.path.clone(), t.mode, t.locked);
        self.active == other.active
            && self.docks == other.docks
            && self.tabs.iter().map(tab).eq(other.tabs.iter().map(tab))
    }

    /// The session of this folder, as last saved.
    pub fn load(folder: &Path, cx: &App) -> Option<Self> {
        let state = cx.try_global::<UiState>()?;
        let folder = state.paths.store(folder)?;
        read(
            &file_of(&folder, &state.sessions_dir()),
            &folder,
            &state.paths,
        )
    }

    /// What saves it as the session of this folder. Writes to the disk: to
    /// call off the UI thread, or when quitting.
    pub fn save(self, folder: &Path, cx: &App) -> impl FnOnce() + Send + use<> {
        let state = cx.try_global::<UiState>();
        let state = state.map(|s| (s.sessions_dir(), s.paths.clone()));
        let folder = folder.to_path_buf();
        move || {
            let Some((dir, paths)) = state else { return };
            let Some(folder) = paths.store(&folder) else {
                return;
            };
            let path = file_of(&folder, &dir);
            if let Err(err) = write(&path, &folder, &self, &paths) {
                eprintln!("{}: {err}", path.display());
            }
        }
    }
}

/// Where this folder's session is kept: named after the folder, for the
/// user, and its whole path, hashed (FNV-1a, the same in every version).
fn file_of(folder: &str, sessions: &Path) -> PathBuf {
    let hash = folder
        .bytes()
        .fold(0xcbf2_9ce4_8422_2325, |hash: u64, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
        });
    let name = Path::new(folder).file_name().unwrap_or_default();
    // Some systems allow 255 bytes.
    let name: String = name.to_string_lossy().chars().take(40).collect();
    sessions.join(format!("{name}-{hash:016x}.json"))
}

fn write(path: &Path, folder: &str, session: &Session, paths: &StoredPaths) -> io::Result<()> {
    let dir = path.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(dir)?;
    let new = !path.exists();
    let text = format!("{:#}\n", to_json(folder, session, paths));
    crate::write_atomic(path, text.as_bytes())?;
    if new {
        drop_oldest(dir, MAX_SESSIONS)?;
    }
    Ok(())
}

/// Leaves the `keep` sessions saved last. Touches no file but sessions.
fn drop_oldest(dir: &Path, keep: usize) -> io::Result<()> {
    let mut sessions = Vec::new();
    for entry in std::fs::read_dir(dir)?.flatten() {
        if let Ok(meta) = entry.metadata()
            && meta.is_file()
            && is_session(&entry.file_name().to_string_lossy())
        {
            sessions.push((meta.modified()?, entry.path()));
        }
    }
    sessions.sort_unstable_by(|a, b| b.cmp(a));
    for (_, path) in sessions.iter().skip(keep) {
        std::fs::remove_file(path)?;
    }
    Ok(())
}

/// Whether a file has a name that [`file_of`] gives.
fn is_session(name: &str) -> bool {
    let hash = name
        .strip_suffix(".json")
        .and_then(|name| name.rsplit_once('-'));
    hash.is_some_and(|(_, hash)| hash.len() == 16 && hash.bytes().all(|b| b.is_ascii_hexdigit()))
}

fn read(path: &Path, folder: &str, paths: &StoredPaths) -> Option<Session> {
    let text = std::fs::read_to_string(path).ok()?;
    from_json(&serde_json::from_str(&text).ok()?, folder, paths)
}

fn to_json(folder: &str, session: &Session, paths: &StoredPaths) -> Value {
    let mut active = session.active;
    let mut tabs = Vec::new();
    for (ix, tab) in session.tabs.iter().enumerate() {
        // JSON holds only Unicode: another path would come back wrong.
        let Some(path) = paths.store(&tab.path) else {
            active -= usize::from(ix < session.active);
            continue;
        };
        tabs.push(json!({
            "path": path,
            "mode": tab.mode.map(ViewMode::label),
            "locked": tab.locked,
            "selection": [tab.selection.start, tab.selection.end],
            "top": tab.top,
        }));
    }
    let docks = session.docks.iter();
    let docks: Vec<_> = docks
        .map(|dock| json!({ "open": dock.open, "panel": dock.panel }))
        .collect();
    json!({
        "folder": folder,
        "tabs": tabs,
        "active": active,
        "docks": docks,
    })
}

/// `None` if it is not a session of `folder`. A tab that makes no sense is
/// left out; any other value, as if not given.
fn from_json(value: &Value, folder: &str, paths: &StoredPaths) -> Option<Session> {
    if value.get("folder")?.as_str()? != folder {
        return None;
    }
    let number = |value: &Value| value.as_u64().unwrap_or(0) as usize;
    let tab = |tab: &Value| {
        // "Preview" and "Live": the names before there was one Visual mode.
        let name = tab["mode"].as_str();
        let mode = match name {
            Some("Visual" | "Live" | "Preview") => Some(ViewMode::Visual),
            Some("Source") => Some(ViewMode::Source),
            _ => None,
        };
        let locked = tab["locked"].as_bool().unwrap_or(true) || name == Some("Preview");
        let (start, end) = (number(&tab["selection"][0]), number(&tab["selection"][1]));
        Some(TabState {
            path: paths.read(tab["path"].as_str()?),
            mode,
            locked,
            selection: start..end.max(start),
            top: number(&tab["top"]),
        })
    };
    let dock = |ix: usize| {
        let dock = &value["docks"][ix];
        DockState {
            open: dock["open"].as_bool().unwrap_or(false),
            panel: dock["panel"].as_str().map(Into::into),
        }
    };
    Some(Session {
        tabs: value["tabs"].as_array()?.iter().filter_map(tab).collect(),
        active: number(&value["active"]),
        docks: [dock(0), dock(1), dock(2)],
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session() -> Session {
        Session {
            tabs: vec![
                TabState {
                    path: "/notes/é \"a\".md".into(),
                    mode: Some(ViewMode::Visual),
                    locked: true,
                    selection: 3..7,
                    top: 12,
                },
                TabState {
                    path: "/notes/b.txt".into(),
                    mode: None,
                    locked: false,
                    selection: 0..0,
                    top: 0,
                },
            ],
            active: 1,
            docks: [
                DockState {
                    open: true,
                    panel: Some("search".into()),
                },
                DockState::default(),
                DockState::default(),
            ],
        }
    }

    #[test]
    fn comes_back_the_same() {
        let dir = std::env::temp_dir().join(format!("mdi-session-{}", std::process::id()));
        let path = dir.join("sessions").join("notes.json");
        let (folder, paths) = ("/notes", &StoredPaths::default());
        assert_eq!(read(&path, folder, paths), None);
        write(&path, folder, &session(), paths).unwrap();
        assert_eq!(read(&path, folder, paths), Some(session()));
        assert_eq!(read(&path, "/other", paths), None, "same hash");
        std::fs::write(&path, "[ not ours").unwrap();
        assert_eq!(read(&path, folder, paths), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn only_the_last_sessions_are_kept() {
        let dir = std::env::temp_dir().join(format!("mdi-sessions-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let old = std::time::SystemTime::now() - std::time::Duration::from_secs(1000);
        // The higher the number, the older.
        let name = |n: u64| format!("a-b-{n:016x}.json");
        let make = |name: &str, age: u64| {
            let file = std::fs::File::create(dir.join(name)).unwrap();
            let time = old - std::time::Duration::from_secs(age);
            file.set_modified(time).unwrap();
        };
        for n in 0..MAX_SESSIONS as u64 {
            make(&name(n), n);
        }
        make("notes.json", 5000);
        let paths = StoredPaths::default();
        write(&dir.join(name(500)), "/notes", &session(), &paths).unwrap();
        let left = |name: &str| dir.join(name).exists();
        assert!(left(&name(500)) && left(&name(0)) && left(&name(98)));
        assert!(!left(&name(99)), "the oldest");
        assert!(left("notes.json"), "not ours");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn odd_values_are_left_out() {
        let value = json!({
            "folder": "/notes",
            "tabs": [
                { "mode": "Live" },
                { "path": "/notes/a.md", "mode": "?", "selection": [9, -1], "top": "x" },
            ],
        });
        let read = from_json(&value, "/notes", &StoredPaths::default()).unwrap();
        assert_eq!(read.tabs.len(), 1);
        assert_eq!((read.tabs[0].mode, read.tabs[0].top), (None, 0));
        assert_eq!(read.tabs[0].selection, 9..9);
    }

    #[test]
    fn reads_the_old_mode_names() {
        let value = json!({
            "folder": "/notes",
            "tabs": [
                { "path": "a.md", "mode": "Preview", "locked": false },
                { "path": "b.md", "mode": "Live", "locked": false },
                { "path": "c.md", "mode": "Live", "locked": true },
            ],
        });
        let read = from_json(&value, "/notes", &StoredPaths::default()).unwrap();
        let modes = read.tabs.iter().map(|t| (t.mode.unwrap(), t.locked));
        let visual = [true, false, true].map(|locked| (ViewMode::Visual, locked));
        assert!(modes.eq(visual));
    }

    #[test]
    fn a_place_is_not_the_layout() {
        let mut moved = session();
        moved.tabs[0].top = 0;
        assert!(session().same_layout(&moved));
        moved.tabs.pop();
        assert!(!session().same_layout(&moved));
    }
}
