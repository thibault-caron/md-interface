//! Terminal panel: one or more shells opened in the project folder.
//!
//! Planned implementation: `alacritty_terminal` for the PTY and the terminal
//! state machine (what Zed uses), rendered as a grid of styled cells.

use std::path::PathBuf;

use gpui_kit::assets::IconName;
use gpui_kit::*;
use mdi_core::Panel;

pub const PANEL_ID: &str = "terminal";

pub struct TerminalPanel {
    cwd: PathBuf,
}

impl TerminalPanel {
    pub fn new(cwd: PathBuf) -> Self {
        Self { cwd }
    }
}

impl Panel for TerminalPanel {
    fn panel_id(&self) -> &'static str {
        PANEL_ID
    }
    fn title(&self) -> SharedString {
        "Terminal".into()
    }
    fn icon(&self) -> IconName {
        IconName::SquareTerminal
    }
    fn toggle_action(&self) -> Box<dyn Action> {
        Box::new(mdi_core::actions::ToggleTerminal)
    }
}

impl Render for TerminalPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        shared::ui::placeholder(
            format!("Terminal in {} (not implemented yet)", self.cwd.display()),
            cx,
        )
    }
}
