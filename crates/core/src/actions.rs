//! Every user-facing command. Keybindings are declared in the `app` crate.

/// Puts this on the clipboard: for a menu.
#[derive(Clone, PartialEq, gpui_kit::Action)]
#[action(namespace = mdi, no_json)]
pub struct CopyText(pub gpui_kit::SharedString);

/// Puts `guess` in place of `word`, misspelled there: for a menu.
#[derive(Clone, PartialEq, gpui_kit::Action)]
#[action(namespace = mdi, no_json)]
pub struct Correct {
    /// Bytes of the source.
    pub range: std::ops::Range<usize>,
    pub word: gpui_kit::SharedString,
    pub guess: gpui_kit::SharedString,
}

/// Adds this word to the user's dictionary: for a menu.
#[derive(Clone, PartialEq, gpui_kit::Action)]
#[action(namespace = mdi, no_json)]
pub struct AddWord(pub gpui_kit::SharedString);

gpui_kit::actions!(
    mdi,
    [
        Quit,
        /// The help palette: every shortcut, clickable.
        ShowHelp,
        /// Asks for a folder, to open instead of this one.
        OpenFolder,
        /// The same, in another window.
        NewWindow,
        /// The folders opened before, to open one of them.
        RecentFolders,
        /// `settings.json`, in a tab.
        OpenSettings,
        // Docks & panels
        ToggleLeftDock,
        ToggleRightDock,
        ToggleBottomDock,
        ToggleFileTree,
        ToggleSearch,
        /// The search panel, with its replace field.
        ReplaceInFolder,
        ToggleGitPanel,
        ToggleOutline,
        ToggleTerminal,
        /// To the right, or back to the bottom.
        MoveTerminal,
        // Main area
        /// Visual mode, locked: to read.
        ShowVisual,
        ShowSource,
        /// Visual mode, unlocked.
        EditVisual,
        /// Visual or Source, the lock as it was.
        SwitchViewMode,
        ToggleLock,
        /// Starts, pauses, goes on.
        ReadAloud,
        /// From the place of the menu, even if something is read already.
        ReadFromHere,
        Dictate,
        StopReading,
        ReadNext,
        ReadPrevious,
        NextTab,
        PreviousTab,
        CloseTab,
        ReopenClosedTab,
        CloseOtherTabs,
        CloseSavedTabs,
        CloseAllTabs,
        /// Of the active file.
        CopyFilePath,
        ShowInFileManager,
        /// Source shows spaces and tabs, or not.
        ToggleWhitespace,
        // Content text size (Source, Visual), this session only
        IncreaseContentFontSize,
        DecreaseContentFontSize,
        ResetContentFontSize,
        // Files
        /// Asks for its name, in the file tree.
        NewFile,
        Save,
        /// In the active file.
        Find,
        Replace,
        // Markdown editing (key context `MarkdownEditor`)
        ToggleBold,
        ToggleItalic,
        ToggleTask,
        ToggleStrikethrough,
        ToggleCode,
        HeadingUp,
        HeadingDown,
        // The section the cursor is in
        MoveSectionUp,
        MoveSectionDown,
        PromoteSection,
        DemoteSection,
        FormatTable,
        InsertTableRowAbove,
        InsertTableRowBelow,
        InsertTableColumnLeft,
        InsertTableColumnRight,
        DeleteTableRow,
        DeleteTableColumn,
        InsertToc,
        InsertFootnote,
        InsertLink,
        InsertImage,
        InsertTemplate,
        // Lint (key context `MarkdownEditor`)
        /// The misspelled word at the cursor.
        AddToDictionary,
        FixAllLint,
        FixLintProblem,
        ToggleFold,
        FoldAll,
        UnfoldAll,
        // Lint, anywhere in the window: the status bar's problem count
        NextProblem,
        PreviousProblem,
    ]
);
