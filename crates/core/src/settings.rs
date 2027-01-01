//! User settings, Zed-style: one JSON file the user edits by hand.
//!
//! Location: `$XDG_CONFIG_HOME/md-interface/settings.json`
//! (usually `~/.config/md-interface/settings.json`; Windows:
//! `%APPDATA%\md-interface\settings.json`).
//!
//! **Portable mode:** a `settings.json` next to the executable (for an
//! AppImage, next to the `.AppImage` file) is used instead. Anything the app
//! stores later must go next to the file [`Settings::path`] returns.
//!
//! Kept deliberately small. Every key is optional, a missing file means
//! defaults, and comments / trailing commas are allowed. A bad value or an
//! unknown key produces a warning, never a crash.

use std::path::{Path, PathBuf};

use gpui_kit::Global;
use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ThemeSetting {
    #[default]
    Dark,
    Light,
    /// Follow the desktop's light/dark preference.
    System,
}

/// Which GPU drivers the app may load (Linux). See `app/src/gpu.rs`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GpuDrivers {
    /// Only the Vulkan driver of the GPU that drives the screen, no OpenGL:
    /// ~140 MB less RAM on an Intel + NVIDIA laptop.
    #[default]
    Display,
    /// Every installed driver, OpenGL as a fallback (GPUI's own behavior).
    /// For a machine where `display` shows no window.
    All,
}

/// How a Markdown file opens, whatever it was when last closed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DefaultMode {
    /// Visual, to read.
    #[default]
    Locked,
    /// Visual, to edit.
    Visual,
    Source,
}

/// Which markup Visual colors, as Source does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum VisualColors {
    #[default]
    All,
    /// Only the headings.
    Headings,
    None,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    pub theme: ThemeSetting,
    pub default_mode: DefaultMode,
    pub visual_colors: VisualColors,
    /// Visual shows the line numbers of the file in its margin.
    pub visual_line_numbers: bool,
    /// Images on the web are fetched: their servers then know it.
    pub web_images: bool,
    /// Font families; `None`: those in the app ([`Settings::ui_font`]...).
    /// The app drops those not installed, each time it reads them.
    pub ui_font: Option<String>,
    pub text_font: Option<String>,
    pub code_font: Option<String>,
    /// Interface text (panels, tabs, menus) in px; also the `rem` every UI
    /// size is based on. `None`: the theme's default (16).
    pub ui_font_size: Option<f32>,
    /// The document's text in px: in Source and in Visual.
    /// `None`: [`SOURCE_SIZE`] in Source, the UI size + 1 in Visual.
    pub content_font_size: Option<f32>,
    /// `Ctrl+=` / `Ctrl+-`: px added to the content size, this session only
    /// (`Ctrl+0` resets it; the file is not changed).
    pub content_zoom: f32,
    /// Read once, before the window opens: a change needs a restart.
    pub gpu_drivers: GpuDrivers,
    /// Where the templates are. A full path (`~/` read as the home folder).
    pub template_folder: Option<PathBuf>,
    pub lint: LintSettings,
    pub spelling: SpellingSettings,
    pub speech: SpeechSettings,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: ThemeSetting::default(),
            default_mode: DefaultMode::default(),
            visual_colors: VisualColors::default(),
            visual_line_numbers: false,
            web_images: true,
            ui_font: None,
            text_font: None,
            code_font: None,
            ui_font_size: None,
            content_font_size: None,
            content_zoom: 0.,
            gpu_drivers: GpuDrivers::default(),
            template_folder: None,
            lint: LintSettings::default(),
            spelling: SpellingSettings::default(),
            speech: SpeechSettings::default(),
        }
    }
}

/// The `"speech"` key: `{ "tts", "language", "stt", "corrections" }`.
#[derive(Debug, Clone, PartialEq)]
pub struct SpeechSettings {
    /// What reads aloud: `"auto"`, or a command (text in, WAV out).
    pub tts: String,
    /// The language of texts whose front matter gives none (`fr`...).
    pub language: Option<String>,
    /// The command that writes what is dictated (WAV in, text out).
    pub stt: Option<String>,
    /// What it writes wrong, and what to put instead.
    pub corrections: Vec<(String, String)>,
}

impl Default for SpeechSettings {
    fn default() -> Self {
        Self {
            tts: "auto".into(),
            language: None,
            stt: None,
            corrections: Vec::new(),
        }
    }
}

/// The `"lint"` key: `false`, or `{ "enabled", "rules", "fix_on_save" }`.
#[derive(Debug, Clone, PartialEq)]
pub struct LintSettings {
    /// Off: no underlines, no fixes.
    pub enabled: bool,
    /// The user's rule choices, `.markdownlint.json` keys (`MD013`,
    /// `no-trailing-spaces`, `whitespace`, `default`) in file order, with
    /// their values as written (`false`, `true`, an options object...):
    /// used where no project `.markdownlint.json` is found up the folder
    /// tree. The lint reads the options (`main_area::markdownlint`).
    /// Starts with [`DEFAULT_RULES`]; the user's keys come after, so they win.
    pub rules: Vec<(String, Value)>,
    /// `Ctrl+S` first applies every fix of the enabled rules.
    pub fix_on_save: bool,
}

/// The `"spelling"` key: `false`, or `{ "enabled", "languages" }`.
#[derive(Debug, Clone, PartialEq)]
pub struct SpellingSettings {
    pub enabled: bool,
    /// The user's (`fr`, `en-GB`): the language of a text is guessed among
    /// them, unless its front matter gives it. Empty: among all.
    pub languages: Vec<String>,
}

impl Default for SpellingSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            languages: Vec::new(),
        }
    }
}

/// Our defaults where markdownlint's don't suit notes: MD013 (line
/// length) off, as prose is often written one paragraph per line, and
/// MD033 (inline HTML) too, as Visual shows the common tags. A
/// project's `.markdownlint.json` replaces these too (it wins whole).
pub const DEFAULT_RULES: &[(&str, bool)] = &[("MD013", false), ("MD033", false)];

impl Default for LintSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            rules: DEFAULT_RULES
                .iter()
                .map(|(k, on)| (k.to_string(), Value::Bool(*on)))
                .collect(),
            fix_on_save: false,
        }
    }
}

impl Global for Settings {}

/// Font sizes outside this range (px) are refused: a typo like `140` would
/// make the window unusable.
const FONT_SIZES: std::ops::RangeInclusive<f32> = 6.0..=72.0;

/// The Source text size when `content_font_size` is unset.
pub const SOURCE_SIZE: f32 = 15.0;

/// The fonts in the app (`app/assets/fonts`).
const TEXT_FONT: &str = "Inter";
/// "NL", no ligatures: `->` shows as the two characters it is.
const CODE_FONT: &str = "JetBrains Mono NL";

impl Settings {
    /// The interface's font.
    pub fn ui_font(&self) -> &str {
        self.ui_font.as_deref().unwrap_or(TEXT_FONT)
    }

    /// The font of the text in Visual.
    pub fn text_font(&self) -> &str {
        self.text_font.as_deref().unwrap_or(TEXT_FONT)
    }

    /// The font of Source, and of the code in Visual.
    pub fn code_font(&self) -> &str {
        self.code_font.as_deref().unwrap_or(CODE_FONT)
    }

    /// The font settings, by key.
    pub fn fonts_mut(&mut self) -> [(&'static str, &mut Option<String>); 3] {
        [
            ("ui_font", &mut self.ui_font),
            ("text_font", &mut self.text_font),
            ("code_font", &mut self.code_font),
        ]
    }

    /// The content text size: `content_font_size` (else `default`) plus the
    /// zoom, kept within the allowed font sizes.
    pub fn content_size(&self, default: f32) -> f32 {
        (self.content_font_size.unwrap_or(default) + self.content_zoom)
            .clamp(*FONT_SIZES.start(), *FONT_SIZES.end())
    }

    /// Zooms the content by `step` px, or back to the file's size (`None`).
    /// Stops at the size limits, so zooming back takes as many steps.
    pub fn zoom_content(&mut self, step: Option<f32>, default: f32) {
        let Some(step) = step else {
            self.content_zoom = 0.0;
            return;
        };
        let base = self.content_font_size.unwrap_or(default);
        let size = (base + self.content_zoom + step).clamp(*FONT_SIZES.start(), *FONT_SIZES.end());
        self.content_zoom = size - base;
    }

    /// Where files that can be made again are kept: the user's cache folder,
    /// or in portable mode next to the program.
    pub fn cache_dir() -> Option<PathBuf> {
        match Self::portable() {
            Some(settings) => Some(settings.with_file_name("cache")),
            None => Some(dirs::cache_dir()?.join("md-interface")),
        }
    }

    /// The settings file: the portable one if there is one, else the
    /// user's config folder.
    pub fn path() -> Option<PathBuf> {
        Self::portable().or_else(|| {
            Some(
                dirs::config_dir()?
                    .join("md-interface")
                    .join("settings.json"),
            )
        })
    }

    /// The settings file next to the program, if there is one.
    pub(crate) fn portable() -> Option<PathBuf> {
        // An AppImage runs from a read-only mount: use the image's folder.
        let program = std::env::var_os("APPIMAGE")
            .map(PathBuf::from)
            .or_else(|| std::env::current_exe().ok());
        portable_path(&program?)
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
        Self::read(&path).unwrap_or_else(|err| {
            let warning = format!("{err}; using defaults");
            (Self::default(), vec![warning])
        })
    }

    /// The settings in the file `path` (none: the defaults) and the warnings.
    /// An error if nothing can be read from it: not JSON, half written...
    pub fn read(path: &Path) -> Result<(Self, Vec<String>), String> {
        let named = |what: String| format!("{}: {what}", path.display());
        let text = match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Default::default()),
            Err(err) => return Err(named(err.to_string())),
        };
        let (settings, warnings) = Self::from_object(&object(&text).map_err(named)?);
        Ok((settings, warnings.into_iter().map(named).collect()))
    }

    /// Parses settings text, keeping every valid key even if others are wrong.
    pub fn parse(text: &str) -> (Self, Vec<String>) {
        match object(text) {
            Ok(object) => Self::from_object(&object),
            Err(err) => (Self::default(), vec![format!("{err}; using defaults")]),
        }
    }

    fn from_object(object: &serde_json::Map<String, Value>) -> (Self, Vec<String>) {
        let mut warnings = Vec::new();
        let mut settings = Self::default();
        for (key, value) in object {
            // One key at a time, so a bad value only resets that key.
            let bad = |expected: &str| {
                format!("invalid value for \"{key}\" (expected {expected}); using default")
            };
            match key.as_str() {
                "theme" => match value.as_str() {
                    Some("dark") => settings.theme = ThemeSetting::Dark,
                    Some("light") => settings.theme = ThemeSetting::Light,
                    Some("system") => settings.theme = ThemeSetting::System,
                    _ => warnings.push(bad("\"dark\", \"light\" or \"system\"")),
                },
                "default_mode" => match value.as_str() {
                    Some("locked") => settings.default_mode = DefaultMode::Locked,
                    Some("visual") => settings.default_mode = DefaultMode::Visual,
                    Some("source") => settings.default_mode = DefaultMode::Source,
                    _ => warnings.push(bad("\"locked\", \"visual\" or \"source\"")),
                },
                "visual_colors" => match value {
                    Value::Bool(true) => settings.visual_colors = VisualColors::All,
                    Value::Bool(false) => settings.visual_colors = VisualColors::None,
                    _ => match value.as_str() {
                        Some("all") => settings.visual_colors = VisualColors::All,
                        Some("headings") => settings.visual_colors = VisualColors::Headings,
                        Some("none") => settings.visual_colors = VisualColors::None,
                        _ => warnings.push(bad("\"all\", \"headings\" or \"none\"")),
                    },
                },
                "visual_line_numbers" => match value {
                    Value::Bool(on) => settings.visual_line_numbers = *on,
                    _ => warnings.push(bad("true or false")),
                },
                "web_images" => match value {
                    Value::Bool(on) => settings.web_images = *on,
                    _ => warnings.push(bad("true or false")),
                },
                "gpu_drivers" => match value.as_str() {
                    Some("display") => settings.gpu_drivers = GpuDrivers::Display,
                    Some("all") => settings.gpu_drivers = GpuDrivers::All,
                    _ => warnings.push(bad("\"display\" or \"all\"")),
                },
                "template_folder" => match value {
                    Value::Null => settings.template_folder = None,
                    Value::String(path) => match full_path(path.trim()) {
                        Some(path) => settings.template_folder = Some(path),
                        None => warnings.push(bad("a full path, or one from ~/")),
                    },
                    _ => warnings.push(bad("a folder's path")),
                },
                "speech" => match value {
                    Value::Object(speech) => {
                        read_speech(speech, &mut settings.speech, &mut warnings)
                    }
                    _ => warnings.push(bad("{ ... }")),
                },
                "lint" => match value {
                    Value::Bool(on) => settings.lint.enabled = *on,
                    Value::Object(lint) => read_lint(lint, &mut settings.lint, &mut warnings),
                    _ => warnings.push(bad("true, false or { ... }")),
                },
                "spelling" => match value {
                    Value::Bool(on) => settings.spelling.enabled = *on,
                    Value::Object(spelling) => {
                        read_spelling(spelling, &mut settings.spelling, &mut warnings)
                    }
                    _ => warnings.push(bad("true, false or { ... }")),
                },
                "ui_font" | "text_font" | "code_font" => {
                    let font = match value {
                        Value::Null => None,
                        Value::String(name) if !name.trim().is_empty() => {
                            Some(name.trim().to_string())
                        }
                        _ => {
                            warnings.push(bad("a font name"));
                            continue;
                        }
                    };
                    for (name, setting) in settings.fonts_mut() {
                        if name == key {
                            *setting = font.clone();
                        }
                    }
                }
                "ui_font_size" | "content_font_size" => {
                    let size = match value {
                        Value::Null => None,
                        Value::Number(n) => n.as_f64().map(|n| n as f32),
                        _ => {
                            warnings.push(bad("a number"));
                            continue;
                        }
                    };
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
                _ => warnings.push(format!("unknown setting \"{key}\" (ignored)")),
            }
        }
        (settings, warnings)
    }
}

/// The keys of a settings file.
fn object(text: &str) -> Result<serde_json::Map<String, Value>, String> {
    match serde_json::from_str(&shared::jsonc::strip(text)) {
        Ok(Value::Object(object)) => Ok(object),
        Ok(_) => Err("expected a JSON object { ... }".into()),
        Err(err) => Err(format!("invalid JSON ({err})")),
    }
}

/// `path` with `~` read as the home folder; `None` if it depends on where
/// the app was started.
fn full_path(path: &str) -> Option<PathBuf> {
    let path = match path.strip_prefix('~') {
        Some("") => std::env::home_dir()?,
        Some(rest) => std::env::home_dir()?.join(rest.strip_prefix(['/', '\\'])?),
        None => PathBuf::from(path),
    };
    path.is_absolute().then_some(path)
}

/// The `"speech"` object.
fn read_speech(
    speech: &serde_json::Map<String, Value>,
    out: &mut SpeechSettings,
    warnings: &mut Vec<String>,
) {
    let bad = |key: &str, expected: &str| {
        format!("invalid value for \"speech\": \"{key}\" (expected {expected}); using default")
    };
    for (key, value) in speech {
        if key == "corrections" {
            let pair = |(from, to): (&String, &Value)| Some((from.clone(), to.as_str()?.into()));
            match value.as_object().map(|o| o.iter().map(pair).collect()) {
                Some(Some(corrections)) => out.corrections = corrections,
                _ => warnings.push(bad(key, "{ \"wrong\": \"right\" }")),
            }
            continue;
        }
        let text = value.as_str().map(str::trim).filter(|v| !v.is_empty());
        match (key.as_str(), text) {
            ("tts", Some(tts)) => out.tts = tts.into(),
            ("language", Some(language)) => out.language = Some(language.into()),
            ("stt", Some(stt)) => out.stt = Some(stt.into()),
            ("tts" | "language" | "stt", None) => warnings.push(bad(key, "a text")),
            _ => warnings.push(format!("unknown setting \"speech\": \"{key}\" (ignored)")),
        }
    }
}

/// The `"spelling"` object.
fn read_spelling(
    spelling: &serde_json::Map<String, Value>,
    out: &mut SpellingSettings,
    warnings: &mut Vec<String>,
) {
    let bad = |key: &str, expected: &str| {
        format!("invalid value for \"spelling.{key}\" (expected {expected}); using default")
    };
    for (key, value) in spelling {
        match (key.as_str(), value) {
            ("enabled", Value::Bool(on)) => out.enabled = *on,
            ("enabled", _) => warnings.push(bad(key, "true or false")),
            ("languages", Value::Array(languages)) => {
                let text = |l: &Value| Some(l.as_str()?.trim().to_string());
                match languages.iter().map(text).collect() {
                    Some(languages) => out.languages = languages,
                    None => warnings.push(bad(key, "[\"en-US\", \"fr\"]")),
                }
            }
            ("languages", _) => warnings.push(bad(key, "[\"en-US\", \"fr\"]")),
            _ => warnings.push(format!("unknown setting \"spelling.{key}\" (ignored)")),
        }
    }
}

/// The keys of a `"lint": { ... }` object.
fn read_lint(
    lint: &serde_json::Map<String, Value>,
    out: &mut LintSettings,
    warnings: &mut Vec<String>,
) {
    let bad = |key: &str, expected: &str| {
        format!("invalid value for \"lint.{key}\" (expected {expected}); using default")
    };
    for (key, value) in lint {
        match (key.as_str(), value) {
            ("enabled", Value::Bool(on)) => out.enabled = *on,
            ("fix_on_save", Value::Bool(on)) => out.fix_on_save = *on,
            ("enabled" | "fix_on_save", _) => warnings.push(bad(key, "true or false")),
            ("rules", Value::Object(rules)) => {
                for (rule, value) in rules {
                    // As in `.markdownlint.json`: an options object or a
                    // severity turns a rule on, `null` off.
                    match value {
                        Value::Bool(_) | Value::Null | Value::Object(_) | Value::String(_) => {
                            out.rules.push((rule.clone(), value.clone()))
                        }
                        _ => warnings.push(bad(&format!("rules.{rule}"), "true or false")),
                    }
                }
            }
            ("rules", _) => warnings.push(bad(key, "{ \"MD013\": false, ... }")),
            _ => warnings.push(format!("unknown setting \"lint.{key}\" (ignored)")),
        }
    }
}

/// `settings.json` next to `program`, if it exists (portable mode).
fn portable_path(program: &Path) -> Option<PathBuf> {
    let path = program.parent()?.join("settings.json");
    path.is_file().then_some(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spelling() {
        let parse = |text: &str| {
            let (settings, warnings) = Settings::parse(text);
            let spelling = settings.spelling;
            (spelling.enabled, spelling.languages, warnings.len())
        };
        assert_eq!(parse("{}"), (true, vec![], 0));
        assert_eq!(parse(r#"{"spelling": false}"#), (false, vec![], 0));
        let languages = r#"{"spelling": {"languages": ["en-GB", "fr"]}}"#;
        assert_eq!(
            parse(languages),
            (true, vec!["en-GB".into(), "fr".into()], 0)
        );
        let off = r#"{"spelling": {"enabled": false, "languages": "fr", "x": 1}}"#;
        assert_eq!(parse(off), (false, vec![], 2));
    }

    #[test]
    fn portable_only_with_a_settings_file_next_to_the_program() {
        let dir = std::env::temp_dir().join(format!("mdi-portable-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let program = dir.join("mdi.exe");
        assert_eq!(portable_path(&program), None);
        std::fs::write(dir.join("settings.json"), "{}").unwrap();
        assert_eq!(portable_path(&program), Some(dir.join("settings.json")));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn empty_file_gives_defaults() {
        let (settings, warnings) = Settings::parse("{}");
        assert_eq!(settings.theme, ThemeSetting::Dark);
        assert_eq!(settings.gpu_drivers, GpuDrivers::Display);
        assert!(warnings.is_empty());
    }

    #[test]
    fn reads_the_template_folder() {
        let read = |path: &str| {
            let (settings, warnings) =
                Settings::parse(&serde_json::json!({ "template_folder": path }).to_string());
            (settings.template_folder, warnings.len())
        };
        let home = std::env::home_dir().unwrap();
        assert_eq!(read("~/a b"), (Some(home.join("a b")), 0));
        let full = home.join("t");
        assert_eq!(read(full.to_str().unwrap()), (Some(full.clone()), 0));
        for refused in ["", "templates", "~someone/t"] {
            assert_eq!(read(refused), (None, 1), "{refused}");
        }
    }

    #[test]
    fn reads_gpu_drivers() {
        let (settings, warnings) = Settings::parse(r#"{ "gpu_drivers": "all" }"#);
        assert_eq!(settings.gpu_drivers, GpuDrivers::All);
        assert!(warnings.is_empty());
    }

    #[test]
    fn reads_default_mode() {
        for (value, expected, warned) in [
            ("locked", DefaultMode::Locked, 0),
            ("visual", DefaultMode::Visual, 0),
            ("source", DefaultMode::Source, 0),
            ("Preview", DefaultMode::Locked, 1),
        ] {
            let text = format!("{{ \"default_mode\": \"{value}\" }}");
            let (settings, warnings) = Settings::parse(&text);
            assert_eq!(settings.default_mode, expected, "{value}");
            assert_eq!(warnings.len(), warned, "{value}");
        }
    }

    #[test]
    fn reads_visual_colors() {
        for (value, expected, warned) in [
            ("\"all\"", VisualColors::All, 0),
            ("\"headings\"", VisualColors::Headings, 0),
            ("\"none\"", VisualColors::None, 0),
            ("false", VisualColors::None, 0),
            ("\"some\"", VisualColors::All, 1),
        ] {
            let text = format!("{{ \"visual_colors\": {value} }}");
            let (settings, warnings) = Settings::parse(&text);
            assert_eq!(settings.visual_colors, expected, "{value}");
            assert_eq!(warnings.len(), warned, "{value}");
        }
    }

    #[test]
    fn reads_visual_line_numbers() {
        for (text, expected, warned) in [
            ("{}", false, 0),
            ("{ \"visual_line_numbers\": true }", true, 0),
            ("{ \"visual_line_numbers\": 1 }", false, 1),
        ] {
            let (settings, warnings) = Settings::parse(text);
            assert_eq!(settings.visual_line_numbers, expected, "{text}");
            assert_eq!(warnings.len(), warned, "{text}");
        }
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
    fn reads_lint_on_off() {
        assert!(Settings::parse("{}").0.lint.enabled);
        assert!(!Settings::parse(r#"{ "lint": false }"#).0.lint.enabled);
        let (settings, warnings) = Settings::parse(r#"{ "lint": { "enabled": false } }"#);
        assert!(!settings.lint.enabled);
        assert!(warnings.is_empty());
        let (settings, warnings) =
            Settings::parse(r#"{ "lint": { "enabled": "no", "rumdl": "auto" } }"#);
        assert!(settings.lint.enabled);
        assert_eq!(warnings.len(), 2);
        let (settings, warnings) = Settings::parse(r#"{ "lint": 0 }"#);
        assert!(settings.lint.enabled);
        assert_eq!(warnings.len(), 1);
    }

    #[test]
    fn reads_speech() {
        let text = r#"{ "speech": { "tts": "say", "language": "fr", "stt": "x", "y": 1,
            "corrections": { "cloud code": "Claude Code" } } }"#;
        let (settings, warnings) = Settings::parse(text);
        let (tts, language, stt) = ("say".into(), Some("fr".into()), Some("x".into()));
        let corrections = vec![("cloud code".into(), "Claude Code".into())];
        assert_eq!(
            settings.speech,
            SpeechSettings {
                tts,
                language,
                stt,
                corrections
            }
        );
        assert_eq!(warnings.len(), 1);
        let (settings, warnings) =
            Settings::parse(r#"{ "speech": { "tts": 1, "corrections": { "a": 1 } } }"#);
        assert_eq!(settings.speech, SpeechSettings::default());
        assert_eq!(warnings.len(), 2);
    }

    #[test]
    fn reads_lint_rules_and_fix_on_save() {
        let (settings, warnings) = Settings::parse(
            r#"{ "lint": { "fix_on_save": true, "rules": {
                "default": false, "MD009": true, "MD013": { "line_length": 100 },
                "whitespace": null, "MD040": "warning", "MD022": 3 } } }"#,
        );
        assert!(settings.lint.fix_on_save);
        let rules: Vec<(&str, bool)> = settings
            .lint
            .rules
            .iter()
            .map(|(k, v)| (k.as_str(), !matches!(v, Value::Bool(false) | Value::Null)))
            .collect();
        assert_eq!(
            rules,
            [
                ("MD013", false),
                ("MD033", false),
                ("default", false),
                ("MD009", true),
                ("MD013", true),
                ("whitespace", false),
                ("MD040", true),
            ]
        );
        assert_eq!(warnings.len(), 1, "{warnings:?}"); // MD022: 3
    }

    #[test]
    fn reads_fonts() {
        let text = r#"{ "ui_font": " Noto Sans ", "text_font": null, "code_font": 3 }"#;
        let (settings, warnings) = Settings::parse(text);
        assert_eq!(settings.ui_font(), "Noto Sans");
        assert_eq!(settings.text_font(), "Inter");
        assert_eq!(settings.code_font(), "JetBrains Mono NL");
        assert_eq!(warnings.len(), 1, "{warnings:?}");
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
    fn zoom_moves_the_content_size_within_limits() {
        let mut settings = Settings {
            content_font_size: Some(70.0),
            ..Settings::default()
        };
        settings.zoom_content(Some(1.0), 13.0);
        settings.zoom_content(Some(1.0), 13.0);
        settings.zoom_content(Some(1.0), 13.0);
        assert_eq!(settings.content_size(13.0), 72.0);
        settings.zoom_content(Some(-1.0), 13.0);
        assert_eq!(settings.content_size(13.0), 71.0);
        settings.zoom_content(None, 13.0);
        assert_eq!(settings.content_size(13.0), 70.0);
        // Unset in the file: from each view's own default.
        settings.content_font_size = None;
        settings.zoom_content(Some(2.0), 13.0);
        assert_eq!(settings.content_size(13.0), 15.0);
        assert_eq!(settings.content_size(16.0), 18.0);
    }

    #[test]
    fn invalid_json_warns() {
        let (settings, warnings) = Settings::parse("{ theme: ");
        assert_eq!(settings.theme, ThemeSetting::Dark);
        assert_eq!(warnings.len(), 1);
    }
}
