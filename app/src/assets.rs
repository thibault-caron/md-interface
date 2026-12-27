//! The app's assets: gpui-kit's default icons plus the few extra Lucide
//! icons we use (status bar), embedded one by one.

use std::borrow::Cow;

use gpui_kit::assets::Assets;
use gpui_kit::*;

gpui_kit::assets::icon_assets!(
    ExtraIcons,
    [
        FolderTree,
        ListTree,
        GitBranch,
        SquareTerminal,
        ListChevronsDownUp,
        ListChevronsUpDown,
        Lock,
        LockOpen
    ]
);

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
            IconName::Lock,
            IconName::LockOpen,
            IconName::Search,
            IconName::Check,
        ] {
            let path = icon.path();
            assert!(AppAssets.load(&path).unwrap().is_some(), "{path}");
        }
    }
}
