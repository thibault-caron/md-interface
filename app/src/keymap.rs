//! Default keybindings (Zed-like where it makes sense).

use gpui_kit::*;

use crate::palette;
use gpui_kit::component::input;
use main_area::markdown_view::actions as preview;
use mdi_core::actions::*;

/// Set on the workspace root. App-wide bindings need a context: GPUI treats
/// a binding with none as matching at the deepest level, so it would beat
/// every context-specific binding (`MarkdownEditor`).
pub(crate) const WORKSPACE: &str = "Workspace";
/// Set by `main_area` around the editor of a markdown file.
const MARKDOWN: &str = main_area::MARKDOWN_CONTEXT;
/// Set by the Preview (`mdi_markdown_view`).
const PREVIEW: &str = main_area::markdown_view::KEY_CONTEXT;
/// The same in Live mode.
const LIVE: &str = main_area::markdown_view::LIVE_KEY_CONTEXT;
/// An image opened from the Preview.
const VIEWER: &str = main_area::markdown_view::VIEWER_KEY_CONTEXT;
/// The palette's filter field (help, recent folders).
const PALETTE: &str = palette::INPUT_CONTEXT;
/// The folder search's field.
#[cfg(feature = "search")]
const SEARCH: &str = panel_search::INPUT_CONTEXT;

/// The git panel's message field.
#[cfg(feature = "git")]
const GIT: &str = panel_git::INPUT_CONTEXT;
/// A file's changes, in the main area.
#[cfg(feature = "git")]
const DIFF: &str = panel_git::DIFF_CONTEXT;

#[cfg(feature = "terminal")]
const TERMINAL: &str = panel_terminal::KEY_CONTEXT;

/// The app's keys that go to the shell when the terminal has the keyboard.
/// Not here, so still the app's: the help, the panels' own keys, the tabs',
/// the zoom, and those with `Ctrl+Shift`.
#[cfg(feature = "terminal")]
const TO_THE_SHELL: [&str; 13] = [
    "ctrl-q",
    "ctrl-o",
    "ctrl-r",
    "ctrl-b",
    "ctrl-j",
    "ctrl-w",
    "ctrl-s",
    "ctrl-alt-b",
    "f8",
    "shift-f8",
    // Those of gpui-kit, that go from one field to the next.
    "tab",
    "shift-tab",
    "escape",
];

const ENTER: input::Enter = input::Enter {
    secondary: false,
    shift: false,
};

pub fn bind(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("ctrl-q", Quit, Some(WORKSPACE)),
        KeyBinding::new("ctrl-o", OpenFolder, Some(WORKSPACE)),
        KeyBinding::new("ctrl-shift-n", NewWindow, Some(WORKSPACE)),
        KeyBinding::new("ctrl-r", RecentFolders, Some(WORKSPACE)),
        KeyBinding::new("f1", ShowHelp, Some(WORKSPACE)),
        KeyBinding::new("ctrl-shift-p", ShowHelp, Some(WORKSPACE)),
        KeyBinding::new("ctrl-b", ToggleLeftDock, Some(WORKSPACE)),
        KeyBinding::new("ctrl-alt-b", ToggleRightDock, Some(WORKSPACE)),
        KeyBinding::new("ctrl-j", ToggleBottomDock, Some(WORKSPACE)),
        #[cfg(feature = "file-tree")]
        KeyBinding::new("ctrl-shift-e", ToggleFileTree, Some(WORKSPACE)),
        #[cfg(feature = "search")]
        KeyBinding::new("ctrl-shift-f", ToggleSearch, Some(WORKSPACE)),
        #[cfg(feature = "search")]
        KeyBinding::new("ctrl-shift-h", ReplaceInFolder, Some(WORKSPACE)),
        #[cfg(feature = "git")]
        KeyBinding::new("ctrl-shift-g", ToggleGitPanel, Some(WORKSPACE)),
        #[cfg(feature = "outline")]
        KeyBinding::new("ctrl-shift-o", ToggleOutline, Some(WORKSPACE)),
        #[cfg(feature = "terminal")]
        KeyBinding::new("ctrl-`", ToggleTerminal, Some(WORKSPACE)),
        #[cfg(feature = "terminal")]
        KeyBinding::new("ctrl-shift-j", MoveTerminal, Some(WORKSPACE)),
        KeyBinding::new("ctrl-1", ShowPreview, Some(WORKSPACE)),
        KeyBinding::new("ctrl-2", ShowSource, Some(WORKSPACE)),
        KeyBinding::new("ctrl-3", ShowLivePreview, Some(WORKSPACE)),
        KeyBinding::new("ctrl-shift-v", CycleViewMode, Some(WORKSPACE)),
        KeyBinding::new("ctrl-shift-l", ToggleLiveLock, Some(WORKSPACE)),
        // As in VS Code and Zed.
        KeyBinding::new("f8", NextProblem, Some(WORKSPACE)),
        KeyBinding::new("shift-f8", PreviousProblem, Some(WORKSPACE)),
        KeyBinding::new("ctrl-tab", NextTab, Some(WORKSPACE)),
        KeyBinding::new("ctrl-pagedown", NextTab, Some(WORKSPACE)),
        KeyBinding::new("ctrl-shift-tab", PreviousTab, Some(WORKSPACE)),
        KeyBinding::new("ctrl-pageup", PreviousTab, Some(WORKSPACE)),
        KeyBinding::new("ctrl-w", CloseTab, Some(WORKSPACE)),
        KeyBinding::new("ctrl-s", Save, Some(WORKSPACE)),
        KeyBinding::new("ctrl-=", IncreaseContentFontSize, Some(WORKSPACE)),
        KeyBinding::new("ctrl-+", IncreaseContentFontSize, Some(WORKSPACE)),
        KeyBinding::new("ctrl--", DecreaseContentFontSize, Some(WORKSPACE)),
        KeyBinding::new("ctrl-0", ResetContentFontSize, Some(WORKSPACE)),
        // Only in a markdown Source or Live editor: there `MarkdownEditor` is deeper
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
        // `Alt+T`, then the side of the new row or column (`Alt+Shift` and
        // `Ctrl+Alt` with the arrows are the editor's).
        KeyBinding::new("alt-t up", InsertTableRowAbove, Some(MARKDOWN)),
        KeyBinding::new("alt-t down", InsertTableRowBelow, Some(MARKDOWN)),
        KeyBinding::new("alt-t left", InsertTableColumnLeft, Some(MARKDOWN)),
        KeyBinding::new("alt-t right", InsertTableColumnRight, Some(MARKDOWN)),
        KeyBinding::new("alt-t backspace", DeleteTableRow, Some(MARKDOWN)),
        KeyBinding::new("alt-t shift-backspace", DeleteTableColumn, Some(MARKDOWN)),
        KeyBinding::new("alt-shift-t", InsertToc, Some(MARKDOWN)),
        KeyBinding::new("ctrl-alt-f", InsertFootnote, Some(MARKDOWN)),
        KeyBinding::new("alt-shift-l", FixAllLint, Some(MARKDOWN)),
        // Palette: beats its filter field's own keys (same depth, added later).
        KeyBinding::new("up", palette::SelectPrev, Some(PALETTE)),
        KeyBinding::new("down", palette::SelectNext, Some(PALETTE)),
        KeyBinding::new("enter", palette::Confirm, Some(PALETTE)),
        KeyBinding::new("ctrl-enter", palette::ConfirmInWindow, Some(PALETTE)),
        KeyBinding::new("escape", palette::Dismiss, Some(PALETTE)),
        // Folder search: beats its field's own keys, as above.
        #[cfg(feature = "search")]
        KeyBinding::new("up", panel_search::SelectPrev, Some(SEARCH)),
        #[cfg(feature = "search")]
        KeyBinding::new("down", panel_search::SelectNext, Some(SEARCH)),
        #[cfg(feature = "search")]
        KeyBinding::new("enter", panel_search::Confirm, Some(SEARCH)),
        #[cfg(feature = "search")]
        KeyBinding::new("escape", panel_search::Dismiss, Some(SEARCH)),
        #[cfg(feature = "search")]
        KeyBinding::new("tab", panel_search::NextField, Some(SEARCH)),
        // Git panel: the same.
        #[cfg(feature = "git")]
        KeyBinding::new("ctrl-enter", panel_git::Commit, Some(GIT)),
        #[cfg(feature = "git")]
        KeyBinding::new("escape", panel_git::Dismiss, Some(GIT)),
        // Without a repository, there is no field.
        #[cfg(feature = "git")]
        KeyBinding::new("escape", panel_git::Dismiss, Some(panel_git::KEY_CONTEXT)),
        #[cfg(feature = "git")]
        KeyBinding::new("escape", panel_git::Close, Some(DIFF)),
        #[cfg(feature = "git")]
        KeyBinding::new("up", panel_git::ScrollUp, Some(DIFF)),
        #[cfg(feature = "git")]
        KeyBinding::new("down", panel_git::ScrollDown, Some(DIFF)),
        #[cfg(feature = "git")]
        KeyBinding::new("pageup", panel_git::PageUp, Some(DIFF)),
        #[cfg(feature = "git")]
        KeyBinding::new("pagedown", panel_git::PageDown, Some(DIFF)),
        // Preview
        KeyBinding::new("ctrl-c", preview::Copy, Some(PREVIEW)),
        KeyBinding::new("ctrl-insert", preview::Copy, Some(PREVIEW)),
        KeyBinding::new("ctrl-a", preview::SelectAll, Some(PREVIEW)),
        KeyBinding::new("up", preview::ScrollUp, Some(PREVIEW)),
        KeyBinding::new("down", preview::ScrollDown, Some(PREVIEW)),
        KeyBinding::new("pageup", preview::PageUp, Some(PREVIEW)),
        KeyBinding::new("pagedown", preview::PageDown, Some(PREVIEW)),
        KeyBinding::new("shift-space", preview::PageUp, Some(PREVIEW)),
        KeyBinding::new("space", preview::PageDown, Some(PREVIEW)),
        KeyBinding::new("home", preview::ScrollToTop, Some(PREVIEW)),
        KeyBinding::new("ctrl-home", preview::ScrollToTop, Some(PREVIEW)),
        KeyBinding::new("end", preview::ScrollToBottom, Some(PREVIEW)),
        KeyBinding::new("ctrl-end", preview::ScrollToBottom, Some(PREVIEW)),
        // Live mode
        KeyBinding::new("ctrl-c", preview::Copy, Some(LIVE)),
        KeyBinding::new("ctrl-insert", preview::Copy, Some(LIVE)),
        KeyBinding::new("ctrl-a", preview::SelectAll, Some(LIVE)),
        KeyBinding::new("ctrl-up", preview::ScrollUp, Some(LIVE)),
        KeyBinding::new("ctrl-down", preview::ScrollDown, Some(LIVE)),
        KeyBinding::new("left", preview::MoveLeft, Some(LIVE)),
        KeyBinding::new("shift-left", preview::SelectLeft, Some(LIVE)),
        KeyBinding::new("right", preview::MoveRight, Some(LIVE)),
        KeyBinding::new("shift-right", preview::SelectRight, Some(LIVE)),
        KeyBinding::new("ctrl-left", preview::MoveWordLeft, Some(LIVE)),
        KeyBinding::new("ctrl-shift-left", preview::SelectWordLeft, Some(LIVE)),
        KeyBinding::new("ctrl-right", preview::MoveWordRight, Some(LIVE)),
        KeyBinding::new("ctrl-shift-right", preview::SelectWordRight, Some(LIVE)),
        KeyBinding::new("up", preview::MoveUp, Some(LIVE)),
        KeyBinding::new("shift-up", preview::SelectUp, Some(LIVE)),
        KeyBinding::new("down", preview::MoveDown, Some(LIVE)),
        KeyBinding::new("shift-down", preview::SelectDown, Some(LIVE)),
        KeyBinding::new("pageup", preview::MovePageUp, Some(LIVE)),
        KeyBinding::new("shift-pageup", preview::SelectPageUp, Some(LIVE)),
        KeyBinding::new("pagedown", preview::MovePageDown, Some(LIVE)),
        KeyBinding::new("shift-pagedown", preview::SelectPageDown, Some(LIVE)),
        KeyBinding::new("home", preview::MoveToLineStart, Some(LIVE)),
        KeyBinding::new("shift-home", preview::SelectToLineStart, Some(LIVE)),
        KeyBinding::new("end", preview::MoveToLineEnd, Some(LIVE)),
        KeyBinding::new("shift-end", preview::SelectToLineEnd, Some(LIVE)),
        KeyBinding::new("ctrl-home", preview::MoveToStart, Some(LIVE)),
        KeyBinding::new("ctrl-shift-home", preview::SelectToStart, Some(LIVE)),
        KeyBinding::new("ctrl-end", preview::MoveToEnd, Some(LIVE)),
        KeyBinding::new("ctrl-shift-end", preview::SelectToEnd, Some(LIVE)),
        KeyBinding::new("backspace", input::Backspace, Some(LIVE)),
        KeyBinding::new("shift-backspace", input::Backspace, Some(LIVE)),
        KeyBinding::new("delete", input::Delete, Some(LIVE)),
        KeyBinding::new(
            "ctrl-backspace",
            input::DeleteToPreviousWordStart,
            Some(LIVE),
        ),
        KeyBinding::new("ctrl-delete", input::DeleteToNextWordEnd, Some(LIVE)),
        KeyBinding::new("enter", ENTER, Some(LIVE)),
        KeyBinding::new(
            "shift-enter",
            input::Enter {
                shift: true,
                ..ENTER
            },
            Some(LIVE),
        ),
        KeyBinding::new("tab", input::IndentInline, Some(LIVE)),
        KeyBinding::new("shift-tab", input::OutdentInline, Some(LIVE)),
        KeyBinding::new("ctrl-x", input::Cut, Some(LIVE)),
        KeyBinding::new("shift-delete", input::Cut, Some(LIVE)),
        KeyBinding::new("ctrl-v", input::Paste, Some(LIVE)),
        KeyBinding::new("shift-insert", input::Paste, Some(LIVE)),
        KeyBinding::new("ctrl-z", input::Undo, Some(LIVE)),
        KeyBinding::new("ctrl-y", input::Redo, Some(LIVE)),
        KeyBinding::new("ctrl-shift-z", input::Redo, Some(LIVE)),
        KeyBinding::new("escape", preview::CloseImage, Some(VIEWER)),
        KeyBinding::new("right", preview::NextImage, Some(VIEWER)),
        KeyBinding::new("left", preview::PreviousImage, Some(VIEWER)),
        KeyBinding::new("+", preview::ZoomIn, Some(VIEWER)),
        KeyBinding::new("=", preview::ZoomIn, Some(VIEWER)),
        KeyBinding::new("ctrl-=", preview::ZoomIn, Some(VIEWER)),
        KeyBinding::new("ctrl-+", preview::ZoomIn, Some(VIEWER)),
        KeyBinding::new("-", preview::ZoomOut, Some(VIEWER)),
        KeyBinding::new("ctrl--", preview::ZoomOut, Some(VIEWER)),
        KeyBinding::new("0", preview::ZoomFit, Some(VIEWER)),
        KeyBinding::new("ctrl-0", preview::ZoomFit, Some(VIEWER)),
        KeyBinding::new("1", preview::ZoomActualSize, Some(VIEWER)),
        // Tabs, as in other terminals; `Ctrl+Tab` stays for the files.
        #[cfg(feature = "terminal")]
        KeyBinding::new("ctrl-shift-t", panel_terminal::NewTerminal, Some(TERMINAL)),
        #[cfg(feature = "terminal")]
        KeyBinding::new(
            "ctrl-shift-w",
            panel_terminal::CloseTerminal,
            Some(TERMINAL),
        ),
        #[cfg(feature = "terminal")]
        KeyBinding::new(
            "ctrl-pagedown",
            panel_terminal::NextTerminal,
            Some(TERMINAL),
        ),
        #[cfg(feature = "terminal")]
        KeyBinding::new(
            "ctrl-pageup",
            panel_terminal::PreviousTerminal,
            Some(TERMINAL),
        ),
        #[cfg(feature = "terminal")]
        KeyBinding::new("ctrl-shift-c", panel_terminal::Copy, Some(TERMINAL)),
        #[cfg(feature = "terminal")]
        KeyBinding::new("ctrl-shift-v", panel_terminal::Paste, Some(TERMINAL)),
        #[cfg(feature = "terminal")]
        KeyBinding::new("shift-insert", panel_terminal::Paste, Some(TERMINAL)),
    ]);
    #[cfg(feature = "terminal")]
    cx.bind_keys(TO_THE_SHELL.map(|key| KeyBinding::new(key, NoAction, Some(TERMINAL))));
}
