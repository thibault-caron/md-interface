//! Default keybindings (Zed-like where it makes sense).

use gpui_kit::*;
use mdi_core::actions::*;

/// Set on the workspace root. App-wide bindings need a context: GPUI treats
/// a binding with none as matching at the deepest level, so it would beat
/// every context-specific binding (`MarkdownEditor`).
const WORKSPACE: &str = "Workspace";
/// Set by `main_area` around the editor of a markdown file.
const MARKDOWN: &str = main_area::MARKDOWN_CONTEXT;
/// Set by `main_area` on the Preview.
const PREVIEW: &str = main_area::PREVIEW_CONTEXT;

pub fn bind(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("ctrl-q", Quit, Some(WORKSPACE)),
        KeyBinding::new("ctrl-b", ToggleLeftDock, Some(WORKSPACE)),
        KeyBinding::new("ctrl-j", ToggleBottomDock, Some(WORKSPACE)),
        KeyBinding::new("ctrl-shift-e", ToggleFileTree, Some(WORKSPACE)),
        KeyBinding::new("ctrl-shift-g", ToggleGitPanel, Some(WORKSPACE)),
        KeyBinding::new("ctrl-`", ToggleTerminal, Some(WORKSPACE)),
        KeyBinding::new("ctrl-1", ShowPreview, Some(WORKSPACE)),
        KeyBinding::new("ctrl-2", ShowSource, Some(WORKSPACE)),
        KeyBinding::new("ctrl-3", ShowLivePreview, Some(WORKSPACE)),
        KeyBinding::new("ctrl-shift-v", CycleViewMode, Some(WORKSPACE)),
        KeyBinding::new("ctrl-tab", NextTab, Some(WORKSPACE)),
        KeyBinding::new("ctrl-pagedown", NextTab, Some(WORKSPACE)),
        KeyBinding::new("ctrl-shift-tab", PreviousTab, Some(WORKSPACE)),
        KeyBinding::new("ctrl-pageup", PreviousTab, Some(WORKSPACE)),
        KeyBinding::new("ctrl-w", CloseTab, Some(WORKSPACE)),
        KeyBinding::new("ctrl-s", Save, Some(WORKSPACE)),
        // Only in a markdown Source editor: there `MarkdownEditor` is deeper
        // than `Workspace`, so it wins; elsewhere Ctrl+B toggles the dock.
        KeyBinding::new("ctrl-b", ToggleBold, Some(MARKDOWN)),
        KeyBinding::new("ctrl-i", ToggleItalic, Some(MARKDOWN)),
        KeyBinding::new("alt-c", ToggleTask, Some(MARKDOWN)),
        KeyBinding::new("alt-s", ToggleStrikethrough, Some(MARKDOWN)),
        KeyBinding::new("ctrl-e", ToggleCode, Some(MARKDOWN)),
        KeyBinding::new("ctrl-shift-]", HeadingUp, Some(MARKDOWN)),
        KeyBinding::new("ctrl-shift-[", HeadingDown, Some(MARKDOWN)),
        KeyBinding::new("ctrl-}", HeadingUp, Some(MARKDOWN)),
        KeyBinding::new("ctrl-{", HeadingDown, Some(MARKDOWN)),
        KeyBinding::new("alt-shift-f", FormatTable, Some(MARKDOWN)),
        KeyBinding::new("alt-shift-t", InsertToc, Some(MARKDOWN)),
        // Preview
        KeyBinding::new("ctrl-c", Copy, Some(PREVIEW)),
        KeyBinding::new("ctrl-insert", Copy, Some(PREVIEW)),
        KeyBinding::new("ctrl-a", SelectAll, Some(PREVIEW)),
        KeyBinding::new("up", ScrollUp, Some(PREVIEW)),
        KeyBinding::new("down", ScrollDown, Some(PREVIEW)),
        KeyBinding::new("pageup", PageUp, Some(PREVIEW)),
        KeyBinding::new("pagedown", PageDown, Some(PREVIEW)),
        KeyBinding::new("shift-space", PageUp, Some(PREVIEW)),
        KeyBinding::new("space", PageDown, Some(PREVIEW)),
        KeyBinding::new("home", ScrollToTop, Some(PREVIEW)),
        KeyBinding::new("ctrl-home", ScrollToTop, Some(PREVIEW)),
        KeyBinding::new("end", ScrollToBottom, Some(PREVIEW)),
        KeyBinding::new("ctrl-end", ScrollToBottom, Some(PREVIEW)),
    ]);
}
