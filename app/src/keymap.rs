//! Default keybindings (Zed-like where it makes sense).

use gpui_kit::*;

use crate::palette;
use gpui_kit::component::input::{self, language_config::LanguageConfig};
use main_area::markdown_view::actions as view;
use mdi_core::actions::*;

/// Set on the workspace root. App-wide bindings need a context: GPUI treats
/// a binding with none as matching at the deepest level, so it would beat
/// every context-specific binding (`MarkdownEditor`).
pub(crate) const WORKSPACE: &str = "Workspace";
/// Set by `main_area` around the editor of a markdown file.
const MARKDOWN: &str = main_area::MARKDOWN_CONTEXT;
/// Set by gpui-kit's code editor: Source, for every file.
pub(crate) const SOURCE: &str = "Input && mode == editor";
/// Source, for a markdown file.
pub(crate) const MARKDOWN_SOURCE: &str = "MarkdownEditor > Input";
/// Set by Visual mode's view (`mdi_markdown_view`), locked.
const VIEW: &str = main_area::markdown_view::KEY_CONTEXT;
/// The same, unlocked.
const VIEW_EDIT: &str = main_area::markdown_view::EDIT_KEY_CONTEXT;
/// An image opened from it.
const VIEWER: &str = main_area::markdown_view::VIEWER_KEY_CONTEXT;
/// The palette's filter field (help, recent folders).
const PALETTE: &str = palette::INPUT_CONTEXT;
/// The folder search's field.
#[cfg(feature = "search")]
const SEARCH: &str = panel_search::INPUT_CONTEXT;
#[cfg(feature = "file-tree")]
const FILE_TREE: &str = panel_tree::KEY_CONTEXT;
#[cfg(feature = "outline")]
const OUTLINE: &str = panel_outline::INPUT_CONTEXT;

/// The git panel's message field.
#[cfg(feature = "git")]
const GIT: &str = panel_git::INPUT_CONTEXT;
/// Its list of commits.
#[cfg(feature = "git")]
const HISTORY: &str = panel_git::HISTORY_CONTEXT;
/// A file's changes or a commit, in the main area.
#[cfg(feature = "git")]
const DIFF: &str = panel_git::DIFF_CONTEXT;

#[cfg(feature = "terminal")]
const TERMINAL: &str = panel_terminal::KEY_CONTEXT;

/// The app's keys that go to the shell when the terminal has the keyboard.
/// Not here, so still the app's: the help, the panels' own keys, the tabs',
/// the zoom, and those with `Ctrl+Shift`.
#[cfg(feature = "terminal")]
const TO_THE_SHELL: [&str; 16] = [
    "ctrl-n",
    "ctrl-f",
    "ctrl-h",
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

/// The commands of gpui-kit's fields listed in the help palette, for Source,
/// with the keys it gives them. The others are too plain (arrows...).
pub(crate) const LISTED: [&str; 6] = [
    "input::AddCursorAbove",
    "input::AddCursorBelow",
    "input::Undo",
    "input::Redo",
    "input::Indent",
    "input::Outdent",
];

/// The commands without a key, for the help palette, and where they work.
pub(crate) fn without_key() -> [(&'static str, Box<dyn Action>); 16] {
    [
        ("", Box::new(OpenSettings)),
        ("", Box::new(CloseOtherTabs)),
        ("", Box::new(CloseSavedTabs)),
        ("", Box::new(CloseAllTabs)),
        ("", Box::new(CopyFilePath)),
        ("", Box::new(ShowInFileManager)),
        ("Markdown", Box::new(InsertLink)),
        ("Markdown", Box::new(InsertImage)),
        ("Markdown", Box::new(MoveSectionUp)),
        ("Markdown", Box::new(MoveSectionDown)),
        ("Markdown", Box::new(PromoteSection)),
        ("Markdown", Box::new(DemoteSection)),
        ("Markdown", Box::new(AddToDictionary)),
        ("Source", Box::new(input::CopyLineUp)),
        ("Source", Box::new(input::CopyLineDown)),
        ("Source", Box::new(ToggleWhitespace)),
    ]
}

pub fn bind(cx: &mut App) {
    // Prose: `Enter` between brackets is a line break as any other.
    let prose = LanguageConfig::default().brackets([]);
    input::set_language_config("markdown", prose.auto_closing_pairs([]), cx);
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
        #[cfg(feature = "file-tree")]
        KeyBinding::new("ctrl-n", NewFile, Some(WORKSPACE)),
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
        KeyBinding::new("ctrl-1", ShowVisual, Some(WORKSPACE)),
        KeyBinding::new("ctrl-2", ShowSource, Some(WORKSPACE)),
        KeyBinding::new("ctrl-3", EditVisual, Some(WORKSPACE)),
        KeyBinding::new("ctrl-shift-v", SwitchViewMode, Some(WORKSPACE)),
        KeyBinding::new("ctrl-shift-l", ToggleLock, Some(WORKSPACE)),
        #[cfg(feature = "speech")]
        KeyBinding::new("ctrl-alt-r", ReadAloud, Some(WORKSPACE)),
        #[cfg(feature = "speech")]
        KeyBinding::new("ctrl-alt-d", Dictate, Some(WORKSPACE)),
        #[cfg(feature = "speech")]
        KeyBinding::new("ctrl-alt-shift-r", StopReading, Some(WORKSPACE)),
        #[cfg(feature = "speech")]
        KeyBinding::new("ctrl-alt-n", ReadNext, Some(WORKSPACE)),
        #[cfg(feature = "speech")]
        KeyBinding::new("ctrl-alt-p", ReadPrevious, Some(WORKSPACE)),
        // As in VS Code and Zed.
        KeyBinding::new("f8", NextProblem, Some(WORKSPACE)),
        KeyBinding::new("shift-f8", PreviousProblem, Some(WORKSPACE)),
        KeyBinding::new("ctrl-tab", NextTab, Some(WORKSPACE)),
        KeyBinding::new("ctrl-pagedown", NextTab, Some(WORKSPACE)),
        KeyBinding::new("ctrl-shift-tab", PreviousTab, Some(WORKSPACE)),
        KeyBinding::new("ctrl-pageup", PreviousTab, Some(WORKSPACE)),
        KeyBinding::new("ctrl-w", CloseTab, Some(WORKSPACE)),
        // In the terminal, it opens one more: its own key, below.
        KeyBinding::new("ctrl-shift-t", ReopenClosedTab, Some(WORKSPACE)),
        KeyBinding::new("ctrl-s", Save, Some(WORKSPACE)),
        KeyBinding::new("ctrl-f", Find, Some(WORKSPACE)),
        KeyBinding::new("ctrl-h", Replace, Some(WORKSPACE)),
        KeyBinding::new("ctrl-=", IncreaseContentFontSize, Some(WORKSPACE)),
        KeyBinding::new("ctrl-+", IncreaseContentFontSize, Some(WORKSPACE)),
        KeyBinding::new("ctrl--", DecreaseContentFontSize, Some(WORKSPACE)),
        KeyBinding::new("ctrl-0", ResetContentFontSize, Some(WORKSPACE)),
        // Only in a markdown Source or Visual editor: there `MarkdownEditor` is deeper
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
        KeyBinding::new("alt-shift-i", InsertTemplate, Some(MARKDOWN)),
        KeyBinding::new("alt-shift-p", AddFrontMatterKey, Some(MARKDOWN)),
        KeyBinding::new("alt-shift-l", FixAllLint, Some(MARKDOWN)),
        // In Source, where a lint fix goes first: it corrects the word if there is none.
        KeyBinding::new("ctrl-.", FixLintProblem, Some(MARKDOWN_SOURCE)),
        KeyBinding::new("ctrl-.", CorrectSpelling, Some(VIEW_EDIT)),
        KeyBinding::new("f7", NextMisspelledWord, Some(MARKDOWN)),
        KeyBinding::new("shift-f7", PreviousMisspelledWord, Some(MARKDOWN)),
        // As in VS Code and Zed.
        KeyBinding::new("ctrl-k ctrl-l", ToggleFold, Some(MARKDOWN_SOURCE)),
        KeyBinding::new("ctrl-k ctrl-0", FoldAll, Some(MARKDOWN_SOURCE)),
        KeyBinding::new("ctrl-k ctrl-j", UnfoldAll, Some(MARKDOWN_SOURCE)),
        // gpui-kit's editor: it gives the first ones no key on Linux.
        KeyBinding::new("alt-up", input::MoveLineUp, Some(SOURCE)),
        KeyBinding::new("alt-down", input::MoveLineDown, Some(SOURCE)),
        KeyBinding::new("ctrl-shift-k", input::DeleteLine, Some(SOURCE)),
        KeyBinding::new("ctrl-/", input::ToggleComments, Some(SOURCE)),
        KeyBinding::new("ctrl-d", input::SelectNextOccurrence, Some(SOURCE)),
        KeyBinding::new("ctrl-shift-d", input::SelectAllOccurrences, Some(SOURCE)),
        // Palette: beats its filter field's own keys (same depth, added later).
        KeyBinding::new("up", palette::SelectPrev, Some(PALETTE)),
        KeyBinding::new("down", palette::SelectNext, Some(PALETTE)),
        KeyBinding::new("enter", palette::Confirm, Some(PALETTE)),
        KeyBinding::new("ctrl-enter", palette::ConfirmInWindow, Some(PALETTE)),
        KeyBinding::new("escape", palette::Dismiss, Some(PALETTE)),
    ]);
    #[cfg(feature = "search")]
    cx.bind_keys([
        // Folder search: beats its field's own keys, as above.
        KeyBinding::new("up", panel_search::SelectPrev, Some(SEARCH)),
        KeyBinding::new("down", panel_search::SelectNext, Some(SEARCH)),
        KeyBinding::new("enter", panel_search::Confirm, Some(SEARCH)),
        KeyBinding::new("escape", panel_search::Dismiss, Some(SEARCH)),
        KeyBinding::new("tab", panel_search::NextField, Some(SEARCH)),
    ]);
    #[cfg(feature = "file-tree")]
    cx.bind_keys([
        // The kit's tree has the arrows, `Home`, `End` and `Ctrl+A`.
        KeyBinding::new("enter", panel_tree::Open, Some(FILE_TREE)),
        KeyBinding::new("f2", panel_tree::Rename, Some(FILE_TREE)),
        KeyBinding::new("delete", panel_tree::Trash, Some(FILE_TREE)),
        KeyBinding::new("escape", panel_tree::Dismiss, Some(FILE_TREE)),
    ]);
    #[cfg(feature = "outline")]
    cx.bind_keys([
        // Outline: the same.
        KeyBinding::new("up", panel_outline::SelectPrev, Some(OUTLINE)),
        KeyBinding::new("down", panel_outline::SelectNext, Some(OUTLINE)),
        KeyBinding::new("enter", panel_outline::Confirm, Some(OUTLINE)),
        KeyBinding::new("escape", panel_outline::Dismiss, Some(OUTLINE)),
        KeyBinding::new("left", panel_outline::Fold, Some(OUTLINE)),
        KeyBinding::new("right", panel_outline::Unfold, Some(OUTLINE)),
        KeyBinding::new("alt-up", panel_outline::MoveUp, Some(OUTLINE)),
        KeyBinding::new("alt-down", panel_outline::MoveDown, Some(OUTLINE)),
        KeyBinding::new("alt-left", panel_outline::Promote, Some(OUTLINE)),
        KeyBinding::new("alt-right", panel_outline::Demote, Some(OUTLINE)),
    ]);
    #[cfg(feature = "git")]
    cx.bind_keys([
        // Git panel: the same.
        KeyBinding::new("ctrl-enter", panel_git::Commit, Some(GIT)),
        KeyBinding::new("escape", panel_git::Dismiss, Some(GIT)),
        // Without a repository, there is no field.
        KeyBinding::new("escape", panel_git::Dismiss, Some(panel_git::KEY_CONTEXT)),
        KeyBinding::new("up", panel_git::SelectPrev, Some(HISTORY)),
        KeyBinding::new("down", panel_git::SelectNext, Some(HISTORY)),
        KeyBinding::new("enter", panel_git::OpenSelected, Some(HISTORY)),
        KeyBinding::new("escape", panel_git::Close, Some(DIFF)),
    ]);
    cx.bind_keys([
        // Visual mode, locked
        KeyBinding::new("ctrl-k ctrl-l", ToggleFold, Some(VIEW)),
        KeyBinding::new("ctrl-k ctrl-0", FoldAll, Some(VIEW)),
        KeyBinding::new("ctrl-k ctrl-j", UnfoldAll, Some(VIEW)),
        KeyBinding::new("ctrl-c", view::Copy, Some(VIEW)),
        KeyBinding::new("ctrl-insert", view::Copy, Some(VIEW)),
        KeyBinding::new("ctrl-a", view::SelectAll, Some(VIEW)),
        KeyBinding::new("up", view::ScrollUp, Some(VIEW)),
        KeyBinding::new("down", view::ScrollDown, Some(VIEW)),
        KeyBinding::new("pageup", view::PageUp, Some(VIEW)),
        KeyBinding::new("pagedown", view::PageDown, Some(VIEW)),
        KeyBinding::new("shift-space", view::PageUp, Some(VIEW)),
        KeyBinding::new("space", view::PageDown, Some(VIEW)),
        KeyBinding::new("home", view::ScrollToTop, Some(VIEW)),
        KeyBinding::new("ctrl-home", view::ScrollToTop, Some(VIEW)),
        KeyBinding::new("end", view::ScrollToBottom, Some(VIEW)),
        KeyBinding::new("ctrl-end", view::ScrollToBottom, Some(VIEW)),
        // Visual mode, unlocked
        KeyBinding::new("ctrl-k ctrl-l", ToggleFold, Some(VIEW_EDIT)),
        KeyBinding::new("ctrl-k ctrl-0", FoldAll, Some(VIEW_EDIT)),
        KeyBinding::new("ctrl-k ctrl-j", UnfoldAll, Some(VIEW_EDIT)),
        KeyBinding::new("ctrl-c", view::Copy, Some(VIEW_EDIT)),
        KeyBinding::new("ctrl-insert", view::Copy, Some(VIEW_EDIT)),
        KeyBinding::new("ctrl-a", view::SelectAll, Some(VIEW_EDIT)),
        KeyBinding::new("ctrl-up", view::ScrollUp, Some(VIEW_EDIT)),
        KeyBinding::new("ctrl-down", view::ScrollDown, Some(VIEW_EDIT)),
        KeyBinding::new("left", view::MoveLeft, Some(VIEW_EDIT)),
        KeyBinding::new("shift-left", view::SelectLeft, Some(VIEW_EDIT)),
        KeyBinding::new("right", view::MoveRight, Some(VIEW_EDIT)),
        KeyBinding::new("shift-right", view::SelectRight, Some(VIEW_EDIT)),
        KeyBinding::new("ctrl-left", view::MoveWordLeft, Some(VIEW_EDIT)),
        KeyBinding::new("ctrl-shift-left", view::SelectWordLeft, Some(VIEW_EDIT)),
        KeyBinding::new("ctrl-right", view::MoveWordRight, Some(VIEW_EDIT)),
        KeyBinding::new("ctrl-shift-right", view::SelectWordRight, Some(VIEW_EDIT)),
        KeyBinding::new("up", view::MoveUp, Some(VIEW_EDIT)),
        KeyBinding::new("shift-up", view::SelectUp, Some(VIEW_EDIT)),
        KeyBinding::new("down", view::MoveDown, Some(VIEW_EDIT)),
        KeyBinding::new("shift-down", view::SelectDown, Some(VIEW_EDIT)),
        KeyBinding::new("pageup", view::MovePageUp, Some(VIEW_EDIT)),
        KeyBinding::new("shift-pageup", view::SelectPageUp, Some(VIEW_EDIT)),
        KeyBinding::new("pagedown", view::MovePageDown, Some(VIEW_EDIT)),
        KeyBinding::new("shift-pagedown", view::SelectPageDown, Some(VIEW_EDIT)),
        KeyBinding::new("home", view::MoveToLineStart, Some(VIEW_EDIT)),
        KeyBinding::new("shift-home", view::SelectToLineStart, Some(VIEW_EDIT)),
        KeyBinding::new("end", view::MoveToLineEnd, Some(VIEW_EDIT)),
        KeyBinding::new("shift-end", view::SelectToLineEnd, Some(VIEW_EDIT)),
        KeyBinding::new("ctrl-home", view::MoveToStart, Some(VIEW_EDIT)),
        KeyBinding::new("ctrl-shift-home", view::SelectToStart, Some(VIEW_EDIT)),
        KeyBinding::new("ctrl-end", view::MoveToEnd, Some(VIEW_EDIT)),
        KeyBinding::new("ctrl-shift-end", view::SelectToEnd, Some(VIEW_EDIT)),
        KeyBinding::new("backspace", input::Backspace, Some(VIEW_EDIT)),
        KeyBinding::new("shift-backspace", input::Backspace, Some(VIEW_EDIT)),
        KeyBinding::new("delete", input::Delete, Some(VIEW_EDIT)),
        KeyBinding::new(
            "ctrl-backspace",
            input::DeleteToPreviousWordStart,
            Some(VIEW_EDIT),
        ),
        KeyBinding::new("ctrl-delete", input::DeleteToNextWordEnd, Some(VIEW_EDIT)),
        KeyBinding::new("enter", ENTER, Some(VIEW_EDIT)),
        KeyBinding::new(
            "shift-enter",
            input::Enter {
                shift: true,
                ..ENTER
            },
            Some(VIEW_EDIT),
        ),
        KeyBinding::new("tab", input::IndentInline, Some(VIEW_EDIT)),
        KeyBinding::new("shift-tab", input::OutdentInline, Some(VIEW_EDIT)),
        KeyBinding::new("ctrl-x", input::Cut, Some(VIEW_EDIT)),
        KeyBinding::new("shift-delete", input::Cut, Some(VIEW_EDIT)),
        KeyBinding::new("ctrl-v", input::Paste, Some(VIEW_EDIT)),
        KeyBinding::new("shift-insert", input::Paste, Some(VIEW_EDIT)),
        KeyBinding::new("ctrl-z", input::Undo, Some(VIEW_EDIT)),
        KeyBinding::new("ctrl-y", input::Redo, Some(VIEW_EDIT)),
        KeyBinding::new("ctrl-shift-z", input::Redo, Some(VIEW_EDIT)),
        KeyBinding::new("escape", view::CloseImage, Some(VIEWER)),
        KeyBinding::new("right", view::NextImage, Some(VIEWER)),
        KeyBinding::new("left", view::PreviousImage, Some(VIEWER)),
        KeyBinding::new("+", view::ZoomIn, Some(VIEWER)),
        KeyBinding::new("=", view::ZoomIn, Some(VIEWER)),
        KeyBinding::new("ctrl-=", view::ZoomIn, Some(VIEWER)),
        KeyBinding::new("ctrl-+", view::ZoomIn, Some(VIEWER)),
        KeyBinding::new("-", view::ZoomOut, Some(VIEWER)),
        KeyBinding::new("ctrl--", view::ZoomOut, Some(VIEWER)),
        KeyBinding::new("0", view::ZoomFit, Some(VIEWER)),
        KeyBinding::new("ctrl-0", view::ZoomFit, Some(VIEWER)),
        KeyBinding::new("1", view::ZoomActualSize, Some(VIEWER)),
    ]);
    #[cfg(feature = "terminal")]
    cx.bind_keys([
        // Tabs, as in other terminals; `Ctrl+Tab` stays for the files.
        KeyBinding::new("ctrl-shift-t", panel_terminal::NewTerminal, Some(TERMINAL)),
        KeyBinding::new(
            "ctrl-shift-w",
            panel_terminal::CloseTerminal,
            Some(TERMINAL),
        ),
        KeyBinding::new(
            "ctrl-pagedown",
            panel_terminal::NextTerminal,
            Some(TERMINAL),
        ),
        KeyBinding::new(
            "ctrl-pageup",
            panel_terminal::PreviousTerminal,
            Some(TERMINAL),
        ),
        KeyBinding::new("ctrl-shift-c", panel_terminal::Copy, Some(TERMINAL)),
        KeyBinding::new("ctrl-shift-v", panel_terminal::Paste, Some(TERMINAL)),
        KeyBinding::new("shift-insert", panel_terminal::Paste, Some(TERMINAL)),
    ]);
    #[cfg(feature = "terminal")]
    cx.bind_keys(TO_THE_SHELL.map(|key| KeyBinding::new(key, NoAction, Some(TERMINAL))));
}
