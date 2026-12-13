//! Applies the `theme` setting to gpui-component's light/dark themes, and
//! makes sure the UI font can show bold.

use gpui_kit::component::{Theme, ThemeMode};
use gpui_kit::*;
use mdi_core::ThemeSetting;

/// UI fonts with a separate bold file, tried in order when the system UI
/// font has none.
const BOLD_CAPABLE_FONTS: [&str; 5] = [
    "Noto Sans",
    "DejaVu Sans",
    "Liberation Sans",
    "Open Sans",
    "Ubuntu",
];

pub fn apply(setting: ThemeSetting, window: &mut Window, cx: &mut App) {
    match setting {
        ThemeSetting::Dark => Theme::change(ThemeMode::Dark, Some(window), cx),
        ThemeSetting::Light => Theme::change(ThemeMode::Light, Some(window), cx),
        ThemeSetting::System => Theme::sync_system_appearance(Some(window), cx),
    }
    // After gpui-component's own deferred font probe (queued by the change).
    cx.defer(ensure_bold_ui_font);
}

/// GPUI on Linux picks a face per font file and doesn't set the weight axis
/// of variable fonts. So with a variable UI font (e.g. Adwaita Sans, one file
/// for all weights) bold text is drawn regular. Then switch the UI font to
/// an installed family with a real bold face.
fn ensure_bold_ui_font(cx: &mut App) {
    let current = Theme::global(cx).font_family.clone();
    if has_bold_face(&current, cx) {
        return;
    }
    let installed = cx.text_system().all_font_names();
    let Some(family) = BOLD_CAPABLE_FONTS
        .into_iter()
        .filter(|name| installed.iter().any(|f| f == name))
        .find(|name| has_bold_face(name, cx))
    else {
        return;
    };
    Theme::global_mut(cx).font_family = family.into();
    Theme::sync_base(cx);
    cx.refresh_windows();
}

/// Bold and regular resolve to different faces.
fn has_bold_face(family: &str, cx: &App) -> bool {
    let text = cx.text_system();
    let regular = text.resolve_font(&font(family.to_string()));
    let bold = text.resolve_font(&font(family.to_string()).bold());
    regular != bold
}
