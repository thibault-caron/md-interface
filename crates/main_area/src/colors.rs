//! One color per kind of markup, the same in Source and in Visual.
//! From the theme: its syntax colors, and its base
//! colors where the default themes have none (bold and italic).

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::*;
use mdi_core::{Settings, VisualColors};
use mdi_markdown_view::{AlertColors, MarkupColors};

/// Every color. Source always shows them.
pub(crate) fn markup_colors(cx: &App) -> MarkupColors {
    let theme = cx.theme();
    let syntax = |name: &str| theme.highlight_theme.style.syntax.style(name)?.color;
    let base = |color| shared::ui::base_text_color(color, cx);
    MarkupColors {
        heading: syntax("title"),
        bold: syntax("emphasis.strong").or(Some(base(theme.cyan))),
        italic: syntax("emphasis").or(Some(base(theme.magenta))),
        strike: Some(theme.muted_foreground),
        code: syntax("text.code.span").or(syntax("string")),
        link: syntax("link_text"),
        list_marker: syntax("punctuation.list_marker").or(syntax("keyword")),
        table_header: syntax("title"),
        alerts: Some(AlertColors {
            note: base(theme.blue),
            tip: base(theme.green),
            important: base(theme.magenta),
            warning: base(theme.yellow),
            caution: base(theme.red),
        }),
        // Fainter than a selection.
        spoken: Some(theme.selection.opacity(0.7)),
    }
}

fn setting(cx: &App) -> VisualColors {
    let setting = cx.try_global::<Settings>().map(|s| s.visual_colors);
    setting.unwrap_or_default()
}

/// Whether the view shows every color, those of code too.
pub(crate) fn shows_all(cx: &App) -> bool {
    matches!(setting(cx), VisualColors::All)
}

/// Those the view shows (`"visual_colors"`).
pub fn visual_colors(cx: &App) -> MarkupColors {
    let all = markup_colors(cx);
    match setting(cx) {
        VisualColors::All => all,
        VisualColors::Headings => MarkupColors {
            heading: all.heading,
            spoken: all.spoken,
            ..Default::default()
        },
        VisualColors::None => MarkupColors {
            spoken: all.spoken,
            ..Default::default()
        },
    }
}
