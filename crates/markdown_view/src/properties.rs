//! Front matter drawn as rows: its lists are edited in place, with a cursor
//! (Visual mode). The view tells what to change; the host changes the text.

use gpui_kit::component::{
    Sizable as _,
    input::{Escape, Input, InputEvent, InputState},
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use mdi_markdown::{
    commands::ListEdit,
    model::{Property, PropertyKind},
};

use crate::{MarkdownView, ViewEvent, render::Texts};

const CHIP_GROUP: &str = "property";

/// The field open after a list, for a new item.
#[derive(Clone)]
pub(crate) struct Adding {
    key: SharedString,
    input: Entity<InputState>,
}

impl MarkdownView {
    /// Whether a field of the page has the keyboard: the host's keys that
    /// edit the document must not run.
    pub fn is_adding(&self, window: &Window, cx: &App) -> bool {
        let field = self.adding.as_ref().map(|a| a.input.focus_handle(cx));
        field.is_some_and(|field| field.is_focused(window))
    }

    fn add_to_list(&mut self, key: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        self.add_typed(cx);
        let input = cx.new(|cx| InputState::new(window, cx));
        input.update(cx, |input, cx| input.focus(window, cx));
        cx.subscribe_in(&input, window, |this, input, event, window, cx| {
            // Not one there was before.
            if this.adding.as_ref().is_none_or(|a| a.input != *input) {
                return;
            }
            match event {
                // Stays open for the next one; empty, it closes.
                InputEvent::PressEnter { .. } => match this.add_typed(cx) {
                    true => input.update(cx, |input, cx| input.set_value("", window, cx)),
                    false => this.stop_adding(window, cx),
                },
                InputEvent::Blur if window.is_window_active() => {
                    this.add_typed(cx);
                    this.adding = None;
                    cx.notify();
                }
                _ => {}
            }
        })
        .detach();
        self.adding = Some(Adding { key, input });
        cx.notify();
    }

    /// Adds what is in the field. False: nothing.
    fn add_typed(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(Adding { key, input }) = &self.adding else {
            return false;
        };
        let typed = input.read(cx).value();
        if typed.trim().is_empty() {
            return false;
        }
        cx.emit(ViewEvent::ListEdited(
            key.clone(),
            ListEdit::Add(typed.to_string()),
        ));
        true
    }

    fn stop_adding(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.adding = None;
        window.focus(&self.focus, cx);
        cx.notify();
    }
}

/// The front matter: a row per key, lists as chips.
pub(crate) fn properties_element(properties: &[Property], t: &mut Texts) -> AnyElement {
    let p = t.p;
    let rows = properties.iter().map(|property| {
        let name = SharedString::from(property.cells[0].text.to_string());
        let mut cells = property.cells.iter();
        let key = cells.next().map(|key| t.styled(key));
        let first = t.cell;
        let is_list = property.kind == PropertyKind::List;
        let values = cells.enumerate().map(|(i, value)| {
            let cell = first + i;
            let value = div().min_w_0().max_w_full().child(t.styled(value));
            match property.kind {
                PropertyKind::Text => value,
                PropertyKind::List => value
                    .debug_selector(move || format!("property-{cell}"))
                    .px_2()
                    .rounded(p.font_size * 0.6)
                    .bg(p.code_background)
                    .when(t.with_cursor, |d| {
                        d.relative()
                            .group(CHIP_GROUP)
                            .child(remove_button(cell, &name, i, t))
                    }),
                PropertyKind::Raw => value
                    .font_family(p.mono_font_family.clone())
                    .text_size(p.font_size * 0.875),
            }
        });
        let values: Vec<_> = values.collect();
        let add = (is_list && t.with_cursor).then(|| match &t.adding {
            Some(adding) if adding.key == name => field(adding, t),
            _ => add_button(&name, t),
        });
        div()
            .flex()
            .gap_3()
            .py_0p5()
            .child(
                div()
                    .flex_none()
                    .w(p.font_size * 7.)
                    .text_color(p.muted_text)
                    .children(key),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_wrap()
                    .gap_1()
                    .children(values)
                    .children(add),
            )
    });
    let rows: Vec<_> = rows.collect();
    div()
        .debug_selector(|| "properties".into())
        .mb_3()
        .px_3()
        .py_2()
        .rounded_md()
        .border_1()
        .border_color(p.border)
        .text_size(p.font_size * 0.9375)
        .children(rows)
        .into_any_element()
}

/// The `×` of a chip, over its end: shown with the mouse on it.
fn remove_button(cell: usize, key: &SharedString, item: usize, t: &Texts) -> impl IntoElement {
    let (this, key, p) = (t.this.clone(), key.clone(), t.p);
    div()
        .id(("remove-item", cell))
        .debug_selector(move || format!("remove-item-{cell}"))
        .absolute()
        .top_0()
        .bottom_0()
        .right_0()
        .w(p.font_size * 1.2)
        .flex()
        .items_center()
        .justify_center()
        .rounded(p.font_size * 0.6)
        .bg(p.border)
        .text_color(p.text)
        .cursor_pointer()
        .invisible()
        .group_hover(CHIP_GROUP, |d| d.visible())
        // The cursor stays where it is.
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(move |_, _, cx| {
            cx.stop_propagation();
            let event = ViewEvent::ListEdited(key.clone(), ListEdit::Remove(item));
            this.update(cx, |_, cx| cx.emit(event)).ok();
        })
        .child("×")
}

fn add_button(key: &SharedString, t: &Texts) -> AnyElement {
    let (this, name, key, p) = (t.this.clone(), key.clone(), key.clone(), t.p);
    div()
        .id(SharedString::from(format!("add-item-{key}")))
        .debug_selector(move || format!("add-item-{name}"))
        .px_2()
        .rounded(p.font_size * 0.6)
        .text_color(p.muted_text)
        .hover(|d| d.bg(p.code_background).text_color(p.text))
        .cursor_pointer()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(move |_, window, cx| {
            cx.stop_propagation();
            this.update(cx, |this, cx| this.add_to_list(key.clone(), window, cx))
                .ok();
        })
        .child("+")
        .into_any_element()
}

fn field(adding: &Adding, t: &Texts) -> AnyElement {
    let (this, p) = (t.this.clone(), t.p);
    div()
        .debug_selector(|| "new-item".into())
        .w(p.font_size * 10.)
        .rounded(p.font_size * 0.6)
        .bg(p.code_background)
        // Not the page's, which would place its cursor.
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
        .on_action(move |_: &Escape, window, cx| {
            this.update(cx, |this, cx| this.stop_adding(window, cx))
                .ok();
        })
        .child(Input::new(&adding.input).xsmall().appearance(false))
        .into_any_element()
}
