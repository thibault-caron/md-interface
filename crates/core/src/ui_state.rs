//! What the app remembers by itself between launches (today: the dock
//! sizes), in `state.json` next to the settings file, which stays the
//! user's own. Not found, unreadable or read-only: the defaults.

use std::path::PathBuf;

use gpui_kit::{App, Global};
use serde_json::{Map, Value};

use crate::{DockPosition, Settings};

/// Without this global (tests), nothing is remembered.
pub struct UiState {
    path: PathBuf,
    values: Map<String, Value>,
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
    pub fn load() -> Option<Self> {
        Some(Self::read(Settings::path()?.with_file_name("state.json")))
    }

    fn read(path: PathBuf) -> Self {
        let text = std::fs::read_to_string(&path).unwrap_or_default();
        let values = serde_json::from_str(&text).unwrap_or_default();
        Self { path, values }
    }

    /// The size the user gave this dock, in px.
    pub(crate) fn dock_size(dock: DockPosition, cx: &App) -> Option<f32> {
        cx.try_global::<Self>()?.size(dock)
    }

    fn size(&self, dock: DockPosition) -> Option<f32> {
        Some(self.values.get(key(dock))?.as_f64()? as f32)
    }

    /// Remembers it (`None`: the default), and writes the file off the UI
    /// thread.
    pub(crate) fn set_dock_size(dock: DockPosition, size: Option<f32>, cx: &mut App) {
        if !cx.has_global::<Self>() {
            return;
        }
        let state = cx.global_mut::<Self>();
        state.set_size(dock, size);
        let (path, text) = (state.path.clone(), state.text());
        let task = cx.background_executor().spawn(async move {
            if let Err(err) = write(&path, &text) {
                eprintln!("{}: {err}", path.display());
            }
        });
        task.detach();
    }

    fn set_size(&mut self, dock: DockPosition, size: Option<f32>) {
        match size {
            Some(size) => self.values.insert(key(dock).into(), size.round().into()),
            None => self.values.remove(key(dock)),
        };
    }

    fn text(&self) -> String {
        format!("{:#}\n", Value::Object(self.values.clone()))
    }
}

fn write(path: &std::path::Path, text: &str) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(path, text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dock_sizes_survive_a_restart() {
        let dir = std::env::temp_dir().join(format!("mdi-state-{}", std::process::id()));
        let path = dir.join("new").join("state.json");
        let mut state = UiState::read(path.clone());
        assert_eq!(state.size(DockPosition::Left), None);
        state.set_size(DockPosition::Left, Some(300.4));
        state.set_size(DockPosition::Bottom, Some(200.));
        state.set_size(DockPosition::Bottom, None);
        write(&path, &state.text()).unwrap();
        let state = UiState::read(path.clone());
        assert_eq!(state.size(DockPosition::Left), Some(300.));
        assert_eq!(state.size(DockPosition::Bottom), None);
        std::fs::write(&path, "[ not ours").unwrap();
        assert_eq!(UiState::read(path).size(DockPosition::Left), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
