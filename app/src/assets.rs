//! The app's assets: gpui-kit's default icons plus the few extra Lucide
//! icons we use (status bar), embedded one by one; and our default fonts.

use std::borrow::Cow;

use gpui_kit::assets::Assets;
use gpui_kit::*;

gpui_kit::assets::icon_assets!(
    ExtraIcons,
    [
        ChevronsLeft,
        ChevronsRight,
        Code,
        FolderTree,
        ListTree,
        GitBranch,
        SquareTerminal,
        ListChevronsDownUp,
        ListChevronsUpDown,
        Lock,
        LockOpen,
        PanelRight,
        PanelBottom,
        Mic,
        Pause,
        Play,
        Square,
        // The titles of alerts, in the view.
        Info,
        Lightbulb,
        MessageSquareWarning,
        TriangleAlert,
        OctagonAlert
    ]
);

/// Inter and JetBrains Mono (both under the SIL Open Font License, next to
/// them), one file per face: GPUI on Linux can't draw bold from a variable
/// font.
pub const FONTS: [&[u8]; 8] = [
    include_bytes!("../assets/fonts/inter/Inter-Regular.ttf"),
    include_bytes!("../assets/fonts/inter/Inter-Italic.ttf"),
    include_bytes!("../assets/fonts/inter/Inter-Bold.ttf"),
    include_bytes!("../assets/fonts/inter/Inter-BoldItalic.ttf"),
    include_bytes!("../assets/fonts/jetbrains-mono/JetBrainsMonoNL-Regular.ttf"),
    include_bytes!("../assets/fonts/jetbrains-mono/JetBrainsMonoNL-Italic.ttf"),
    include_bytes!("../assets/fonts/jetbrains-mono/JetBrainsMonoNL-Bold.ttf"),
    include_bytes!("../assets/fonts/jetbrains-mono/JetBrainsMonoNL-BoldItalic.ttf"),
];

pub struct AppAssets;

impl AssetSource for AppAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        match ExtraIcons.load(path)? {
            Some(bytes) => Ok(Some(bytes)),
            None => Assets.load(path),
        }
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut all = Assets.list(path)?;
        all.extend(ExtraIcons.list(path)?);
        Ok(all)
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::AssetSource as _;
    use gpui_kit::assets::IconName;

    use super::AppAssets;

    #[test]
    fn status_bar_and_default_icons_load() {
        for icon in [
            IconName::FolderTree,
            IconName::ListTree,
            IconName::GitBranch,
            IconName::SquareTerminal,
            IconName::ListChevronsDownUp,
            IconName::ListChevronsUpDown,
            IconName::BookOpen,
            IconName::ChevronsLeft,
            IconName::ChevronsRight,
            IconName::Code,
            IconName::Lock,
            IconName::LockOpen,
            IconName::PanelRight,
            IconName::PanelBottom,
            IconName::Mic,
            IconName::Pause,
            IconName::Play,
            IconName::Square,
            IconName::Info,
            IconName::Lightbulb,
            IconName::MessageSquareWarning,
            IconName::TriangleAlert,
            IconName::OctagonAlert,
            IconName::Search,
            IconName::Check,
        ] {
            let path = icon.path();
            assert!(AppAssets.load(&path).unwrap().is_some(), "{path}");
        }
    }
}
