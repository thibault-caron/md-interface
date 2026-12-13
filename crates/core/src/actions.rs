//! Every user-facing command. Keybindings are declared in the `app` crate.

gpui_kit::actions!(
    mdi,
    [
        Quit,
        // Docks & panels
        ToggleLeftDock,
        ToggleBottomDock,
        ToggleFileTree,
        ToggleGitPanel,
        ToggleTerminal,
        // Main area
        ShowPreview,
        ShowSource,
        ShowLivePreview,
        CycleViewMode,
        NextTab,
        PreviousTab,
        CloseTab,
        // Files
        Save,
        // Markdown editing (key context `MarkdownEditor`)
        ToggleBold,
        ToggleItalic,
        ToggleTask,
        ToggleStrikethrough,
        ToggleCode,
        HeadingUp,
        HeadingDown,
        FormatTable,
        InsertToc,
        // Preview (key context `MarkdownPreview`)
        Copy,
        SelectAll,
        ScrollUp,
        ScrollDown,
        PageUp,
        PageDown,
        ScrollToTop,
        ScrollToBottom,
    ]
);
