//! One color per kind of markup, the same in Source and in the Preview
//! (and Live mode, later). From the theme: its syntax colors, and its base
//! colors where the default themes have none (bold and italic).

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::*;
use mdi_core::{PreviewColors, Settings};
use mdi_markdown_view::MarkupColors;

/// Every color. Source always shows them.
pub(crate) fn markup_colors(cx: &App) -> MarkupColors {
    let theme = cx.theme();
    let syntax = |name: &str| theme.highlight_theme.style.syntax.style(name)?.color;
    // The light theme's base colors are too pale for text.
    let base = |mut color: Hsla| {
        if !theme.is_dark() {
            color.l *= 0.8;
        }
        color
    };
    MarkupColors {
        heading: syntax("title"),
        bold: syntax("emphasis.strong").or(Some(base(theme.cyan))),
        italic: syntax("emphasis").or(Some(base(theme.magenta))),
        strike: Some(theme.muted_foreground),
        code: syntax("text.code.span").or(syntax("string")),
        link: syntax("link_text"),
        list_marker: syntax("punctuation.list_marker").or(syntax("keyword")),
        table_header: syntax("title"),
    }
}

/// Those the Preview shows (`"preview_colors"`).
pub(crate) fn preview_colors(cx: &App) -> MarkupColors {
    let setting = cx.try_global::<Settings>().map(|s| s.preview_colors);
    match setting.unwrap_or_default() {
        PreviewColors::All => markup_colors(cx),
        PreviewColors::Headings => MarkupColors {
            heading: markup_colors(cx).heading,
            ..Default::default()
        },
        PreviewColors::None => MarkupColors::default(),
    }
}
