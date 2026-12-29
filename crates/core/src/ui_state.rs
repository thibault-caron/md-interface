//! What the app remembers by itself between launches (the dock sizes, the
//! last folders; each folder's tabs are in `session.rs`), in `state.json`
//! next to the settings file, which stays the user's own. Not found, unreadable or read-only: the defaults.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use gpui_kit::{App, Global};
use serde_json::{Map, Value};

use crate::{Settings, stored_path::StoredPaths};

/// Without this global (tests), nothing is remembered.
pub struct UiState {
    path: PathBuf,
    pub(crate) paths: StoredPaths,
}

impl Global for UiState {}

const RECENT_FOLDERS: &str = "recent_folders";
const MAX_RECENT: usize = 20;
const OPEN_FOLDERS: &str = "open_folders";
const TERMINAL_ON_THE_RIGHT: &str = "terminal_on_the_right";
const GIT_AS_A_LIST: &str = "git_as_a_list";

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

    /// A size the user gave, in px, under this name.
    pub(crate) fn size(name: &str, cx: &App) -> Option<f32> {
        size(&cx.try_global::<Self>()?.path, name)
    }

    /// What remembers sizes (`None`: the default). Takes a few ms on a slow
    /// disk: to call off the UI thread.
    pub(crate) fn save_sizes(
        sizes: Vec<(&'static str, Option<f32>)>,
        cx: &App,
    ) -> impl FnOnce() + Send + 'static {
        Self::save(cx, move |values| {
            for (name, size) in sizes {
                set_size(values, name, size);
            }
        })
    }

    /// Where the user put the terminal: at the bottom until moved.
    pub fn terminal_on_the_right(cx: &App) -> bool {
        let state = cx.try_global::<Self>();
        state
            .is_some_and(|state| read(&state.path).get(TERMINAL_ON_THE_RIGHT) == Some(&true.into()))
    }

    /// What remembers it: to call off the UI thread.
    pub fn save_terminal_on_the_right(right: bool, cx: &App) -> impl FnOnce() + Send + 'static {
        Self::save(cx, move |values| {
            values.insert(TERMINAL_ON_THE_RIGHT.into(), right.into());
        })
    }

    /// The git panel's files as a flat list: a tree until changed.
    pub fn git_as_a_list(cx: &App) -> bool {
        let state = cx.try_global::<Self>();
        state.is_some_and(|state| read(&state.path).get(GIT_AS_A_LIST) == Some(&true.into()))
    }

    /// What remembers it: to call off the UI thread.
    pub fn save_git_as_a_list(list: bool, cx: &App) -> impl FnOnce() + Send + 'static {
        Self::save(cx, move |values| {
            values.insert(GIT_AS_A_LIST.into(), list.into());
        })
    }

    fn save(
        cx: &App,
        values: impl FnOnce(&mut Map<String, Value>) + Send + 'static,
    ) -> impl FnOnce() + Send + 'static {
        let path = cx.try_global::<Self>().map(|s| s.path.clone());
        move || {
            if let Some(path) = path
                && let Err(err) = change(&path, values)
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

fn size(path: &Path, name: &str) -> Option<f32> {
    Some(read(path).get(name)?.as_f64()? as f32)
}

fn set_size(values: &mut Map<String, Value>, name: &str, size: Option<f32>) {
    match size {
        Some(size) => drop(values.insert(name.into(), size.round().into())),
        None => drop(values.remove(name)),
    }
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

/// The values to write again with some changed. An error if they can't be
/// read: they would be lost. A file that makes no sense is put aside.
fn read_to_change(path: &Path) -> std::io::Result<Map<String, Value>> {
    let text = match std::fs::read(path) {
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Map::new()),
        text => text?,
    };
    match serde_json::from_slice(&text) {
        Ok(values) => Ok(values),
        // As a power cut can leave it.
        Err(_) if text.trim_ascii().is_empty() => Ok(Map::new()),
        Err(err) => {
            let aside = path.with_extension("json.bad");
            eprintln!("{}: {err}. Kept as {}", path.display(), aside.display());
            std::fs::rename(path, aside).map(|_| Map::new())
        }
    }
}

/// Changes only these values in the file: another window may have saved
/// others since.
fn change(path: &Path, change: impl FnOnce(&mut Map<String, Value>)) -> std::io::Result<()> {
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
    let _guard = ONE_AT_A_TIME.lock();
    let mut values = read_to_change(path)?;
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
        let [left, right, bottom] = ["left", "right", "bottom"];
        let set_size = |path: &Path, name, size| {
            change(path, |values| set_size(values, name, size)).unwrap();
        };
        let dir = std::env::temp_dir().join(format!("mdi-state-{}", std::process::id()));
        let path = dir.join("new").join("state.json");
        assert_eq!(size(&path, left), None);
        set_size(&path, left, Some(300.4));
        // As another window would.
        set_size(&path, right, Some(200.));
        set_size(&path, bottom, Some(150.));
        set_size(&path, bottom, None);
        assert_eq!(size(&path, left), Some(300.));
        assert_eq!(size(&path, right), Some(200.));
        assert_eq!(size(&path, bottom), None);
        std::fs::write(&path, "[ not ours").unwrap();
        assert_eq!(size(&path, left), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn recent_folders_come_back_last_first() {
        let dir = std::env::temp_dir().join(format!("mdi-recent-{}", std::process::id()));
        let path = dir.join("state.json");
        let state = UiState::at(path.clone());
        change(&path, |values| set_size(values, "left", Some(300.))).unwrap();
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
        assert_eq!(size(&path, "left"), Some(300.), "kept");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// What can't be read is not taken for nothing.
    #[test]
    fn a_file_not_read_is_not_lost() {
        let dir = std::env::temp_dir().join(format!("mdi-unread-{}", std::process::id()));
        let path = dir.join("state.json");
        let set = |name| change(&path, |values| set_size(values, name, Some(300.)));
        set("left").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = |mode| {
                let mode = std::fs::Permissions::from_mode(mode);
                std::fs::set_permissions(&path, mode).unwrap();
            };
            mode(0o200);
            // Not for root, who reads all.
            if std::fs::read(&path).is_err() {
                assert!(set("right").is_err());
            }
            mode(0o600);
            assert_eq!(size(&path, "left"), Some(300.), "still there");
        }

        // Broken by hand: put aside, and the app goes on remembering.
        let broken = "{ \"left\": 300,, }";
        std::fs::write(&path, broken).unwrap();
        set("right").unwrap();
        assert_eq!(size(&path, "right"), Some(300.));
        let aside = std::fs::read_to_string(dir.join("state.json.bad"));
        assert_eq!(aside.unwrap(), broken);
        // Left empty by a power cut: nothing to keep.
        std::fs::write(&path, "").unwrap();
        set("right").unwrap();
        let aside = std::fs::read_to_string(dir.join("state.json.bad"));
        assert_eq!(aside.unwrap(), broken);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
