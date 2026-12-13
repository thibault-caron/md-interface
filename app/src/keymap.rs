//! Default keybindings (Zed-like where it makes sense).

use gpui_kit::*;
use mdi_core::actions::*;

/// Set by `main_area` around the editor of a markdown file.
const MARKDOWN: &str = main_area::MARKDOWN_CONTEXT;

pub fn bind(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("ctrl-q", Quit, None),
        KeyBinding::new("ctrl-b", ToggleLeftDock, None),
        KeyBinding::new("ctrl-j", ToggleBottomDock, None),
        KeyBinding::new("ctrl-shift-e", ToggleFileTree, None),
        KeyBinding::new("ctrl-shift-g", ToggleGitPanel, None),
        KeyBinding::new("ctrl-`", ToggleTerminal, None),
        KeyBinding::new("ctrl-1", ShowPreview, None),
        KeyBinding::new("ctrl-2", ShowSource, None),
        KeyBinding::new("ctrl-3", ShowLivePreview, None),
        KeyBinding::new("ctrl-shift-v", CycleViewMode, None),
        KeyBinding::new("ctrl-tab", NextTab, None),
        KeyBinding::new("ctrl-pagedown", NextTab, None),
        KeyBinding::new("ctrl-shift-tab", PreviousTab, None),
        KeyBinding::new("ctrl-pageup", PreviousTab, None),
        KeyBinding::new("ctrl-w", CloseTab, None),
        KeyBinding::new("ctrl-s", Save, None),
        // Only in a markdown Source editor: elsewhere Ctrl+B still toggles
        // the left dock (the deeper key context wins).
        KeyBinding::new("ctrl-b", ToggleBold, Some(MARKDOWN)),
        KeyBinding::new("ctrl-i", ToggleItalic, Some(MARKDOWN)),
        KeyBinding::new("alt-c", ToggleTask, Some(MARKDOWN)),
    ]);
}
