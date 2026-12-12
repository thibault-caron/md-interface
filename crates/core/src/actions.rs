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
    ]
);
