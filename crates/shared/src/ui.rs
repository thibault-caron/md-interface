//! Small, app-agnostic UI helpers shared by panels and the main area.

use gpui_kit::component::{
    ActiveTheme as _, Sizable as _, WindowExt as _, checkbox::Checkbox, notification::Notification,
};
use gpui_kit::*;

use crate::FileKind;

/// One of the theme's base colors (`theme.blue`...), for text: the light
/// theme's are too pale for it.
pub fn base_text_color(mut color: Hsla, cx: &App) -> Hsla {
    if !cx.theme().is_dark() {
        color.l *= 0.8;
    }
    color
}

/// The color of a file's name, by its kind.
pub fn file_color(kind: FileKind, cx: &App) -> Hsla {
    let theme = cx.theme();
    let base = |color| base_text_color(color, cx);
    match kind {
        FileKind::Markdown => base(theme.green),
        FileKind::Json => base(theme.yellow),
        FileKind::Yaml => base(theme.magenta),
        FileKind::Toml => base(theme.cyan),
        FileKind::PlainText | FileKind::OtherText => theme.foreground,
        // Faint: a click can't open it.
        FileKind::Binary => theme.muted_foreground.opacity(0.7),
    }
}

/// How long a warning shows, not counting while the mouse is on it: time to
/// read a long path.
const WARNING: std::time::Duration = std::time::Duration::from_secs(8);

/// Tells of something that could not be done.
pub fn warn(message: impl Into<SharedString>, window: &mut Window, cx: &mut App) {
    window.push_notification(Notification::warning(message).timeout(Some(WARNING)), cx);
}

/// Tells of something that is no problem.
pub fn note(message: impl Into<SharedString>, window: &mut Window, cx: &mut App) {
    window.push_notification(Notification::info(message), cx);
}

/// The color of a folder's name.
pub fn folder_color(cx: &App) -> Hsla {
    base_text_color(cx.theme().blue, cx)
}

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
        .h(rems(1.375))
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
