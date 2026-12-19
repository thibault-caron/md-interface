//! Git panel (Zed-like): changed files, stage/unstage, commit message, commit.
//!
//! Planned implementation: `gix` for status/diff, falling back to the `git`
//! CLI for write operations (commit, push) to respect user hooks and config.

use std::path::{Path, PathBuf};

use gpui_kit::assets::IconName;
use gpui_kit::*;
use mdi_core::{OpenFile, Panel};

pub const PANEL_ID: &str = "git";

pub struct GitPanel {
    /// Read once: `render` runs on every frame while the panel is shown.
    branch: Option<String>,
}

impl EventEmitter<OpenFile> for GitPanel {}

impl GitPanel {
    pub fn new(root: PathBuf) -> Self {
        Self {
            branch: Self::branch(&root),
        }
    }

    /// Reads `.git/HEAD` to show the current branch. Placeholder until gix.
    fn branch(root: &Path) -> Option<String> {
        let head = std::fs::read_to_string(root.join(".git/HEAD")).ok()?;
        Some(match head.trim().strip_prefix("ref: refs/heads/") {
            Some(branch) => branch.to_string(),
            None => format!("detached at {}", &head.trim()[..head.trim().len().min(8)]),
        })
    }
}

impl Panel for GitPanel {
    fn panel_id(&self) -> &'static str {
        PANEL_ID
    }
    fn title(&self) -> SharedString {
        "Git".into()
    }
    fn icon(&self) -> IconName {
        IconName::GitBranch
    }
    fn toggle_action(&self) -> Box<dyn Action> {
        Box::new(mdi_core::actions::ToggleGitPanel)
    }
}

impl Render for GitPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let text = match &self.branch {
            Some(branch) => format!("Branch: {branch}\n(changes list: not implemented yet)"),
            None => "Not a git repository".to_string(),
        };
        shared::ui::placeholder(text, cx)
    }
}
