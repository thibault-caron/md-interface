//! What the app remembers by itself between launches (today: the dock
//! sizes), in `state.json` next to the settings file, which stays the
//! user's own. Not found, unreadable or read-only: the defaults.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use gpui_kit::{App, Global};
use serde_json::{Map, Value};

use crate::{DockPosition, Settings};

/// Without this global (tests), nothing is remembered.
pub struct UiState {
    path: PathBuf,
}

impl Global for UiState {}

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
        Some(Self::at(Settings::path()?.with_file_name("state.json")))
    }

    /// Kept in the file `path`.
    pub fn at(path: PathBuf) -> Self {
        Self { path }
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

/// Changes only this size in the file: another window may have saved others
/// since.
fn set_size(path: &Path, dock: DockPosition, size: Option<f32>) -> std::io::Result<()> {
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
    let _guard = ONE_AT_A_TIME.lock();
    let mut values = read(path);
    match size {
        Some(size) => values.insert(key(dock).into(), size.round().into()),
        None => values.remove(key(dock)),
    };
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
}
