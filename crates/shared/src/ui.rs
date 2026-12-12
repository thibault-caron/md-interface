//! Small, app-agnostic UI helpers shared by panels and the main area.

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::*;

/// A centered, muted message used for empty states and not-yet-built features.
pub fn placeholder(text: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .p_4()
        .text_sm()
        .text_color(cx.theme().muted_foreground)
        .child(text.into())
}
