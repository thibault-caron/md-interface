//! What the app remembers by itself between launches (the dock sizes, the
//! last folders; each folder's tabs are in `session.rs`), in `state.json`
//! next to the settings file, which stays the user's own. Not found, unreadable or read-only: the defaults.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use gpui_kit::{App, Global};
use serde_json::{Map, Value};

use crate::{DockPosition, Settings, stored_path::StoredPaths};

/// Without this global (tests), nothing is remembered.
pub struct UiState {
    path: PathBuf,
    pub(crate) paths: StoredPaths,
}

impl Global for UiState {}

const RECENT_FOLDERS: &str = "recent_folders";
const MAX_RECENT: usize = 20;
const OPEN_FOLDERS: &str = "open_folders";

fn key(dock: DockPosition) -> &'static str {
    match dock {
        DockPosition::Left => "left_dock_size",
        DockPosition::Right => "right_dock_size",
        DockPosition::Bottom => "bottom_dock_size",
    }
}

impl UiState {
    /// `None` without a config folder.
    pub fn new() -> Option<Self> {
        let state = |settings: PathBuf| settings.with_file_name("state.json");
        match Settings::portable() {
            Some(settings) => Some(Self::portable(state(settings))),
            None => Some(Self::at(state(Settings::path()?))),
        }
    }

    /// Kept in the file `path`.
    pub fn at(path: PathBuf) -> Self {
        Self {
            path,
            paths: StoredPaths::default(),
        }
    }

    /// Kept in the file `path`, next to the program: portable mode.
    pub fn portable(path: PathBuf) -> Self {
        Self {
            paths: StoredPaths::portable(path.parent().unwrap_or(Path::new("."))),
            path,
        }
    }

    /// Where the app keeps its own files.
    pub fn dir(&self) -> &Path {
        self.path.parent().unwrap_or(Path::new("."))
    }

    pub(crate) fn sessions_dir(&self) -> PathBuf {
        self.path.with_file_name("sessions")
    }

    /// The folders open at the last quit that still exist, the one used last
    /// at the end.
    pub fn open_folders(&self) -> Vec<PathBuf> {
        let mut folders = self.folders(OPEN_FOLDERS);
        folders.retain(|folder| folder.is_dir());
        folders
    }

    /// What remembers the folders open: to call off the UI thread, or when
    /// quitting.
    pub fn save_open_folders(folders: Vec<PathBuf>, cx: &App) -> impl FnOnce() + Send + use<> {
        let state = cx.try_global::<Self>();
        let state = state.map(|s| (s.path.clone(), s.paths.clone()));
        move || {
            let Some((path, paths)) = state else { return };
            let folders: Vec<_> = folders.iter().filter_map(|f| paths.store(f)).collect();
            let saved = change(&path, |values| {
                values.insert(OPEN_FOLDERS.into(), folders.into());
            });
            if let Err(err) = saved {
                eprintln!("{}: {err}", path.display());
            }
        }
    }

    /// The folders opened, the last one first. Some may not exist any more.
    pub fn recent_folders(cx: &App) -> Vec<PathBuf> {
        let state = cx.try_global::<Self>();
        state.map_or(Vec::new(), |state| state.folders(RECENT_FOLDERS))
    }

    fn folders(&self, key: &str) -> Vec<PathBuf> {
        let folders = folders(&read(&self.path), key).into_iter();
        folders.map(|folder| self.paths.read(&folder)).collect()
    }

    /// What remembers `folder` as the last one opened, or forgets it: to
    /// call off the UI thread.
    pub fn save_recent(folder: &Path, opened: bool, cx: &App) -> impl FnOnce() + Send + use<> {
        let state = cx.try_global::<Self>();
        let state = state.map(|s| (s.path.clone(), s.paths.clone()));
        let folder = folder.to_path_buf();
        move || {
            if let Some((path, paths)) = state
                && let Err(err) = set_recent(&path, &paths, &folder, opened)
            {
                eprintln!("{}: {err}", path.display());
            }
        }
    }

    /// The size the user gave this dock, in px.
    pub(crate) fn dock_size(dock: DockPosition, cx: &App) -> Option<f32> {
        size(&cx.try_global::<Self>()?.path, dock)
    }

    /// What remembers this dock's size (`None`: the default). Takes a few
    /// ms on a slow disk: to call off the UI thread.
    pub(crate) fn save_dock_size(
        dock: DockPosition,
        size: Option<f32>,
        cx: &App,
    ) -> impl FnOnce() + Send + 'static {
        let path = cx.try_global::<Self>().map(|s| s.path.clone());
        move || {
            if let Some(path) = path
                && let Err(err) = set_size(&path, dock, size)
            {
                eprintln!("{}: {err}", path.display());
            }
        }
    }
}

fn read(path: &Path) -> Map<String, Value> {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    serde_json::from_str(&text).unwrap_or_default()
}

fn size(path: &Path, dock: DockPosition) -> Option<f32> {
    Some(read(path).get(key(dock))?.as_f64()? as f32)
}

fn set_size(path: &Path, dock: DockPosition, size: Option<f32>) -> std::io::Result<()> {
    change(path, |values| match size {
        Some(size) => drop(values.insert(key(dock).into(), size.round().into())),
        None => drop(values.remove(key(dock))),
    })
}

/// As they are stored.
fn folders(values: &Map<String, Value>, key: &str) -> Vec<String> {
    let folders = values.get(key).and_then(Value::as_array);
    let folders = folders.into_iter().flatten();
    folders.filter_map(|f| Some(f.as_str()?.into())).collect()
}

fn set_recent(
    path: &Path,
    paths: &StoredPaths,
    folder: &Path,
    opened: bool,
) -> std::io::Result<()> {
    change(path, |values| {
        let mut all = folders(values, RECENT_FOLDERS);
        all.retain(|f| paths.read(f) != folder);
        if opened && let Some(folder) = paths.store(folder) {
            all.insert(0, folder);
            all.truncate(MAX_RECENT);
        }
        values.insert(RECENT_FOLDERS.into(), all.into());
    })
}

/// Changes only these values in the file: another window may have saved
/// others since.
fn change(path: &Path, change: impl FnOnce(&mut Map<String, Value>)) -> std::io::Result<()> {
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
    let _guard = ONE_AT_A_TIME.lock();
    let mut values = read(path);
    change(&mut values);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let text = format!("{:#}\n", Value::Object(values));
    crate::document::write_atomic(path, text.as_bytes()).map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dock_sizes_survive_a_restart() {
        use DockPosition::{Bottom, Left, Right};
        let dir = std::env::temp_dir().join(format!("mdi-state-{}", std::process::id()));
        let path = dir.join("new").join("state.json");
        assert_eq!(size(&path, Left), None);
        set_size(&path, Left, Some(300.4)).unwrap();
        // As another window would.
        set_size(&path, Right, Some(200.)).unwrap();
        set_size(&path, Bottom, Some(150.)).unwrap();
        set_size(&path, Bottom, None).unwrap();
        assert_eq!(size(&path, Left), Some(300.));
        assert_eq!(size(&path, Right), Some(200.));
        assert_eq!(size(&path, Bottom), None);
        std::fs::write(&path, "[ not ours").unwrap();
        assert_eq!(size(&path, Left), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn recent_folders_come_back_last_first() {
        let dir = std::env::temp_dir().join(format!("mdi-recent-{}", std::process::id()));
        let path = dir.join("state.json");
        let state = UiState::at(path.clone());
        set_size(&path, DockPosition::Left, Some(300.)).unwrap();
        let [a, b] = ["a", "b"].map(|name| dir.join(name));
        std::fs::create_dir(&a).unwrap();
        for folder in [&a, &b, &a] {
            set_recent(&path, &state.paths, folder, true).unwrap();
        }
        assert_eq!(state.folders(RECENT_FOLDERS), [a.clone(), b.clone()]);
        set_recent(&path, &state.paths, &a, false).unwrap();
        assert_eq!(state.folders(RECENT_FOLDERS), [b]);
        for n in 0..30 {
            set_recent(&path, &state.paths, &dir.join(n.to_string()), true).unwrap();
        }
        assert_eq!(state.folders(RECENT_FOLDERS).len(), MAX_RECENT);
        assert_eq!(size(&path, DockPosition::Left), Some(300.), "kept");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
