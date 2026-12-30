//! The tabs of the bar, closed with their `×` or a middle click.

use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;

use super::{opening::Shown, *};

/// A tab with its `×`, a `•` while it is modified and the mouse elsewhere.
/// `which`: the tab to close, `None` for the guest.
pub(crate) fn tab(
    name: impl Into<SharedString>,
    modified: bool,
    which: Option<Shown>,
    cx: &Context<MainArea>,
) -> Tab {
    let name = name.into();
    let close =
        move |this: &mut MainArea, window: &mut Window, cx: &mut Context<MainArea>| match which {
            Some(which) => this.close(which, window, cx),
            None => {
                this.leave_guest(window, cx);
            }
        };
    let id = match which {
        Some(Shown::Tab(editor)) => ElementId::from(("close-tab", editor)),
        Some(Shown::Loading(id)) => ElementId::from(("close-loading", id)),
        None => "close-guest".into(),
    };
    let group = SharedString::from(format!("{id:?}"));
    let theme = cx.theme();
    let (hover, muted) = (theme.secondary_hover, theme.muted_foreground);
    let mark = |mark: &'static str| {
        div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .child(mark)
    };
    let selector = format!("close-{name}");
    let button = div()
        .id(id)
        .debug_selector(move || selector)
        .relative()
        .size_4()
        // Into the label's own padding.
        .ml(rems(-0.375))
        .mr_0p5()
        .rounded_sm()
        .text_color(muted)
        .hover(move |style| style.bg(hover))
        .tooltip(|window, cx| Tooltip::new("Close").build(window, cx))
        .map(|button| match modified {
            true => button
                .child(mark("•").group_hover(group.clone(), |style| style.invisible()))
                .child(
                    mark("×")
                        .invisible()
                        .group_hover(group.clone(), |style| style.visible()),
                ),
            false => button.child(mark("×")),
        })
        .on_mouse_down(MouseButton::Left, |_, window, cx| {
            // Not a press on the tab; the keyboard stays where it is.
            window.prevent_default();
            cx.stop_propagation();
        })
        .on_click(cx.listener(move |this, _, window, cx| {
            cx.stop_propagation();
            close(this, window, cx);
        }));
    Tab::new()
        .group(group)
        .label(name)
        .suffix(button)
        // Then the bar shows the menu.
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(move |this, _, window, _| {
                // The keyboard stays where it is.
                window.prevent_default();
                this.menu_tab = which;
            }),
        )
        .on_mouse_down(
            MouseButton::Middle,
            cx.listener(move |this, _, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
                close(this, window, cx);
            }),
        )
}
