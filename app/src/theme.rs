//! Applies the `theme` and font settings to gpui-component's light/dark
//! themes, and loads the fonts in the app.

use std::borrow::Cow;

use gpui_kit::component::{Theme, ThemeMode};
use gpui_kit::*;
use mdi_core::{Settings, ThemeSetting, settings::SOURCE_SIZE};

use crate::assets;

pub fn apply(setting: ThemeSetting, window: &mut Window, cx: &mut App) {
    match setting {
        ThemeSetting::Dark => Theme::change(ThemeMode::Dark, Some(window), cx),
        ThemeSetting::Light => Theme::change(ThemeMode::Light, Some(window), cx),
        ThemeSetting::System => Theme::sync_system_appearance(Some(window), cx),
    }
    soften_dark_text(cx);
    apply_fonts(cx);
}

/// The default dark theme's text is almost white, on almost black: tiring.
/// This light gray has there the contrast of Obsidian's text on its own
/// background. Before `apply_fonts`, which passes the theme on.
const DARK_TEXT: u32 = 0xc8c8c8;

fn soften_dark_text(cx: &mut App) {
    let theme = Theme::global_mut(cx);
    if !theme.is_dark() {
        return;
    }
    let text = rgb(DARK_TEXT).into();
    theme.foreground = text;
    theme.accent_foreground = text;
    theme.button_foreground = text;
    theme.button_secondary_foreground = text;
    theme.group_box_foreground = text;
    theme.link = text;
    theme.popover_foreground = text;
    theme.secondary_foreground = text;
    theme.sidebar_accent_foreground = text;
    theme.sidebar_foreground = text;
    theme.tab_active_foreground = text;
    // The other tabs stay fainter than the active one.
    theme.tab_foreground = theme.muted_foreground;
}

/// gpui-component's own.
const UI_SIZE: f32 = 16.0;

/// `ui_font_size` is the theme's `font_size`, which also sets the window's
/// `rem` (so all UI spacing follows); the content size (with the zoom) is
/// its `mono_font_size`, the Source editor's text. Visual reads the
/// settings itself (`main_area::view_style`).
fn apply_fonts(cx: &mut App) {
    let settings = cx.global::<Settings>();
    let ui = settings.ui_font_size;
    let mono = settings.content_size(SOURCE_SIZE);
    let ui_font = SharedString::from(settings.ui_font().to_string());
    let code_font = SharedString::from(settings.code_font().to_string());
    let theme = Theme::global_mut(cx);
    theme.font_family = ui_font;
    theme.mono_font_family = code_font;
    theme.font_size = px(ui.unwrap_or(UI_SIZE));
    theme.mono_font_size = px(mono);
    Theme::sync_base(cx);
    cx.refresh_windows();
}

/// `Ctrl+=` / `Ctrl+-` / `Ctrl+0`: zoom the content by `step` px, or reset.
pub fn zoom_content(step: Option<f32>, cx: &mut App) {
    cx.global_mut::<Settings>().zoom_content(step, SOURCE_SIZE);
    apply_fonts(cx);
}

/// Adds the fonts in the app to the system's. A font of the settings that is
/// neither is dropped; returns the warnings.
pub fn load_fonts(cx: &mut App) -> Vec<String> {
    let mut warnings = Vec::new();
    let fonts = assets::FONTS.map(Cow::Borrowed).to_vec();
    if let Err(err) = cx.text_system().add_fonts(fonts) {
        warnings.push(format!("the app's fonts can't be used: {err}"));
    }
    let mut settings = cx.global::<Settings>().clone();
    warnings.extend(check_fonts(&mut settings, cx));
    cx.set_global(settings);
    warnings
}

/// Drops the fonts of `settings` that are not there; returns the warnings.
pub(crate) fn check_fonts(settings: &mut Settings, cx: &App) -> Vec<String> {
    let mut warnings = Vec::new();
    // Only if one is set: there may be thousands.
    let mut installed = None;
    for (key, setting) in settings.fonts_mut() {
        let Some(name) = setting else { continue };
        let installed = installed.get_or_insert_with(|| cx.text_system().all_font_names());
        match installed.iter().find(|f| f.eq_ignore_ascii_case(name)) {
            Some(found) => {
                *name = found.clone();
                if !has_bold_face(name, cx) {
                    warnings.push(format!(
                        "\"{key}\": \"{name}\" has no bold of its own that the app can use: \
                         bold text will look regular"
                    ));
                }
            }
            None => {
                warnings.push(format!(
                    "\"{key}\": the font \"{name}\" is not installed; using default"
                ));
                *setting = None;
            }
        }
    }
    warnings
}

/// Bold and regular resolve to different faces. Not with a variable font (one
/// file for all weights, such as Adwaita Sans): on Linux GPUI picks a face
/// per file and doesn't set the weight.
fn has_bold_face(family: &str, cx: &App) -> bool {
    let text = cx.text_system();
    let regular = text.resolve_font(&font(family.to_string()));
    let bold = text.resolve_font(&font(family.to_string()).bold());
    regular != bold
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use gpui_kit::font;
    use mdi_core::Settings;

    use super::{has_bold_face, load_fonts};

    /// With the system's text engine: that of the UI tests has no fonts.
    #[test]
    fn fonts_load() {
        gpui_kit::platform::headless().run(|cx| {
            let text = r#"{ "ui_font": "inter", "text_font": "No Such Font" }"#;
            cx.set_global(Settings::parse(text).0);
            let warnings = load_fonts(cx);
            assert_eq!(warnings.len(), 1, "{warnings:?}");
            assert!(warnings[0].contains("No Such Font"));
            let settings = cx.global::<Settings>().clone();
            assert_eq!(settings.ui_font(), "Inter", "as the system names it");
            let installed = cx.text_system().all_font_names();
            for name in [settings.text_font(), settings.code_font()] {
                assert!(installed.iter().any(|f| f == name), "{name}");
                assert!(has_bold_face(name, cx), "{name}");
                let text = cx.text_system();
                let regular = text.resolve_font(&font(name.to_string()));
                let italic = text.resolve_font(&font(name.to_string()).italic());
                assert_ne!(regular, italic, "{name}");
            }
            // Once the loop runs: before, it would not hear it.
            cx.spawn(async move |cx| cx.update(|cx| cx.quit())).detach();
        });
    }
}
