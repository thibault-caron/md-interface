mod cursor;
mod footnotes;
mod front_matter;
mod line_numbers;
mod sections;

use gpui_kit::px;

use crate::{MarkupColors, ViewStyle};

/// A style for tests (all gray).
pub fn test_style() -> ViewStyle {
    let gray = gpui_kit::hsla(0., 0., 0.5, 1.);
    ViewStyle {
        text: gray,
        colors: MarkupColors::default(),
        code_colors: None,
        muted_text: gray,
        border: gray,
        code_background: gray,
        popup_background: gray,
        link: gray,
        selection: gray,
        cursor: gray,
        found: gray,
        found_current: gray,
        misspelled: gray,
        font_family: "Arial".into(),
        mono_font_family: "Courier".into(),
        font_size: px(17.),
        line_numbers: false,
    }
}

/// Keeps the crate reusable outside the app (docs/portability.md).
#[test]
fn no_app_dependencies() {
    let manifest = include_str!("../Cargo.toml");
    let deps = manifest
        .split("[dependencies]")
        .nth(1)
        .and_then(|rest| rest.split("\n[").next())
        .unwrap_or("");
    for line in deps.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let name = line.split(['.', ' ', '=']).next().unwrap();
        assert!(
            ["gpui-kit", "mdi_markdown", "image"].contains(&name),
            "`{name}`: mdi_markdown_view must not depend on app crates (docs/portability.md)"
        );
    }
}
