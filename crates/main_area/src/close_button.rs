//! The tabs of the bar, closed with their `×` or a middle click.

use gpui_kit::component::tooltip::Tooltip;

use super::{opening::Shown, *};

/// A tab with its `×`, a `•` while it is modified and the mouse elsewhere.
/// `which`: the tab to close, `None` for the guest.
pub(crate) fn tab(
    name: impl Into<SharedString>,
    modified: bool,
    which: Option<Shown>,
    main: &MainArea,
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
    let theme = cx.theme();
    let (hover, muted) = (theme.secondary_hover, theme.muted_foreground);
    let mark = match modified && (which.is_none() || main.hovered_tab != which) {
        true => "•",
        false => "×",
    };
    let selector = format!("close-{name}");
    let button = div()
        .id(id)
        .debug_selector(move || selector)
        .flex()
        .items_center()
        .justify_center()
        .size_4()
        // Into the label's own padding.
        .ml(rems(-0.375))
        .mr_0p5()
        .rounded_sm()
        .text_color(muted)
        .hover(move |style| style.bg(hover))
        .tooltip(|window, cx| Tooltip::new("Close").build(window, cx))
        .child(div().debug_selector(move || mark.into()).child(mark))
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
        .label(name)
        .suffix(button)
        // Not a hover group: the bar gives the tab its own, for the dragging.
        .on_hover(cx.listener(move |this, over: &bool, _, cx| {
            if *over {
                this.hovered_tab = which;
            } else if this.hovered_tab == which {
                this.hovered_tab = None;
            }
            if modified {
                cx.notify();
            }
        }))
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
