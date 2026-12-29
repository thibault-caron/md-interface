//! Small, app-agnostic UI helpers shared by panels and the main area.

use gpui_kit::component::{ActiveTheme as _, Sizable as _, checkbox::Checkbox};
use gpui_kit::*;

/// A row of a panel's list: a click does something.
pub fn list_row(id: impl Into<ElementId>, cx: &App) -> Stateful<Div> {
    let hover = cx.theme().accent;
    list_title(id).cursor_pointer().hover(move |s| s.bg(hover))
}

/// A row of the same height, that is no button.
pub fn list_title(id: impl Into<ElementId>) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .w_full()
        .h(px(22.))
        .items_center()
        .text_sm()
}

/// The box of a row. A click on it is not one on the row. `name`: for the UI
/// tests.
pub fn row_box(
    id: impl Into<ElementId>,
    name: String,
    checked: bool,
    on_change: impl Fn(&bool, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    div()
        .id(id)
        .debug_selector(|| name)
        .flex_shrink_0()
        .on_click(|_, _, cx| cx.stop_propagation())
        .child(
            Checkbox::new("box")
                .small()
                .tab_stop(false)
                .checked(checked)
                .on_change(on_change),
        )
}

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
