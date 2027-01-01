//! The app's "spine". Every feature crate (main area, panels) depends on this
//! crate, and on nothing else of ours except `shared`. Feature crates never
//! depend on each other: the `app` binary wires them together.

pub mod actions;
pub mod dock;
pub mod document;
pub mod edit;
pub mod events;
pub mod file_format;
pub mod session;
pub mod settings;
mod stored_path;
mod ui_state;
mod watch;

pub use dock::{Dock, DockPosition, Panel, PanelHandle};
pub use document::{
    DiskState, Document, LoadedFile, OnDisk, SaveJob, Stamp, ViewMode, write_atomic,
};
pub use edit::{Edit, Transaction, TransactionExt};
pub use events::{
    EditOpenFiles, FileMoved, Heading, OpenMatch, OutlineChanged, RevealOffset, SectionChanged,
    TemplateWanted, Writing,
};
pub use file_format::FileFormat;
pub use session::{DockState, Session, TabState};
pub use settings::{
    DefaultMode, GpuDrivers, LintSettings, Settings, SpeechSettings, SpellingSettings,
    ThemeSetting, VisualColors,
};
pub use ui_state::{Choice, UiState};
pub use watch::{Change, FolderWatcher};

/// Set by the app, not by the UI tests: without it no file is watched and no
/// shell started.
#[derive(Default)]
pub struct InApp {
    /// The terminal's. `None`: the user's own.
    pub shell: Option<String>,
}

impl gpui_kit::Global for InApp {}
