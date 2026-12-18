//! User settings, Zed-style: one JSON file the user edits by hand.
//!
//! Location: `$XDG_CONFIG_HOME/md-interface/settings.json`
//! (usually `~/.config/md-interface/settings.json`).
//!
//! Kept deliberately small. Every key is optional, a missing file means
//! defaults, and comments / trailing commas are allowed. A bad value or an
//! unknown key produces a warning, never a crash.

use std::path::PathBuf;

use gpui_kit::Global;
use serde::Deserialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeSetting {
    #[default]
    Dark,
    Light,
    /// Follow the desktop's light/dark preference.
    System,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub theme: ThemeSetting,
    /// Interface text (panels, tabs, menus) in px; also the `rem` every UI
    /// size is based on. `None`: the theme's default (16).
    pub ui_font_size: Option<f32>,
    /// The document's text in px: the Source editor, the Preview (and Live).
    /// `None`: the theme's defaults (13 monospace in Source, the UI size in
    /// Preview).
    pub content_font_size: Option<f32>,
}

impl Global for Settings {}

/// Keys `Settings` understands; anything else gets an "unknown key" warning.
const KNOWN_KEYS: &[&str] = &["theme", "ui_font_size", "content_font_size"];

/// Font sizes outside this range (px) are refused: a typo like `140` would
/// make the window unusable.
const FONT_SIZES: std::ops::RangeInclusive<f32> = 6.0..=72.0;

impl Settings {
    pub fn path() -> Option<PathBuf> {
        Some(
            dirs::config_dir()?
                .join("md-interface")
                .join("settings.json"),
        )
    }

    /// Loads the settings file. Returns the settings (defaults for anything
    /// missing or invalid) and human-readable warnings to report.
    pub fn load() -> (Self, Vec<String>) {
        let Some(path) = Self::path() else {
            return (
                Self::default(),
                vec!["no config folder found; using default settings".into()],
            );
        };
        match std::fs::read_to_string(&path) {
            Ok(text) => {
                let (settings, warnings) = Self::parse(&text);
                let warnings = warnings
                    .into_iter()
                    .map(|w| format!("{}: {w}", path.display()))
                    .collect();
                (settings, warnings)
            }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => (Self::default(), Vec::new()),
            Err(err) => (Self::default(), vec![format!("{}: {err}", path.display())]),
        }
    }

    /// Parses settings text, keeping every valid key even if others are wrong.
    pub fn parse(text: &str) -> (Self, Vec<String>) {
        let mut warnings = Vec::new();
        let mut settings = Self::default();

        let value: serde_json::Value = match serde_json::from_str(&shared::jsonc::strip(text)) {
            Ok(value) => value,
            Err(err) => {
                return (
                    settings,
                    vec![format!("invalid JSON ({err}); using defaults")],
                );
            }
        };
        let Some(object) = value.as_object() else {
            return (
                settings,
                vec!["expected a JSON object { ... }; using defaults".into()],
            );
        };

        for (key, value) in object {
            if !KNOWN_KEYS.contains(&key.as_str()) {
                warnings.push(format!("unknown setting \"{key}\" (ignored)"));
                continue;
            }
            // One key at a time, so a bad value only resets that key.
            let single = serde_json::json!({ key: value });
            match serde_json::from_value::<Settings>(single) {
                Ok(parsed) => match key.as_str() {
                    "theme" => settings.theme = parsed.theme,
                    "ui_font_size" | "content_font_size" => {
                        let size = parsed.ui_font_size.or(parsed.content_font_size);
                        if size.is_some_and(|s| !FONT_SIZES.contains(&s)) {
                            warnings.push(format!(
                                "\"{key}\" must be between {} and {}; using default",
                                FONT_SIZES.start(),
                                FONT_SIZES.end()
                            ));
                        } else if key == "ui_font_size" {
                            settings.ui_font_size = size;
                        } else {
                            settings.content_font_size = size;
                        }
                    }
                    _ => unreachable!("every KNOWN_KEYS entry is handled"),
                },
                Err(err) => warnings.push(format!(
                    "invalid value for \"{key}\" ({err}); using default"
                )),
            }
        }
        (settings, warnings)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_file_gives_defaults() {
        let (settings, warnings) = Settings::parse("{}");
        assert_eq!(settings.theme, ThemeSetting::Dark);
        assert!(warnings.is_empty());
    }

    #[test]
    fn reads_theme_with_comments() {
        let (settings, warnings) = Settings::parse("{\n  // pick one\n  \"theme\": \"light\",\n}");
        assert_eq!(settings.theme, ThemeSetting::Light);
        assert!(warnings.is_empty());
    }

    #[test]
    fn bad_values_and_unknown_keys_warn_without_failing() {
        let (settings, warnings) = Settings::parse(r#"{ "theme": "purple", "font": 3 }"#);
        assert_eq!(settings.theme, ThemeSetting::Dark);
        assert_eq!(warnings.len(), 2);
    }

    #[test]
    fn reads_font_sizes_and_refuses_odd_ones() {
        let (settings, warnings) =
            Settings::parse(r#"{ "ui_font_size": 14, "content_font_size": 17.5 }"#);
        assert_eq!(settings.ui_font_size, Some(14.0));
        assert_eq!(settings.content_font_size, Some(17.5));
        assert!(warnings.is_empty());

        let (settings, warnings) =
            Settings::parse(r#"{ "ui_font_size": 140, "content_font_size": "big" }"#);
        assert_eq!(settings.ui_font_size, None);
        assert_eq!(settings.content_font_size, None);
        assert_eq!(warnings.len(), 2);
    }

    #[test]
    fn invalid_json_warns() {
        let (settings, warnings) = Settings::parse("{ theme: ");
        assert_eq!(settings.theme, ThemeSetting::Dark);
        assert_eq!(warnings.len(), 1);
    }
}
