//! Applies the `theme` setting to gpui-component's light/dark themes.

use gpui_kit::component::{Theme, ThemeMode};
use gpui_kit::*;
use mdi_core::ThemeSetting;

pub fn apply(setting: ThemeSetting, window: &mut Window, cx: &mut App) {
    match setting {
        ThemeSetting::Dark => Theme::change(ThemeMode::Dark, Some(window), cx),
        ThemeSetting::Light => Theme::change(ThemeMode::Light, Some(window), cx),
        ThemeSetting::System => Theme::sync_system_appearance(Some(window), cx),
    }
}
