//! Front matter drawn as rows: its values are edited in place, with a cursor
//! (Visual mode). The view tells what to change; the host changes the text.

use std::rc::Rc;

use gpui_kit::component::{
    Sizable as _,
    input::{Escape, Input, InputEvent, InputState},
    list::ListState,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use mdi_markdown::{
    commands::PropertyEdit,
    front_matter,
    model::{Property, PropertyKind},
};

use crate::{
    MarkdownView, ViewEvent,
    render::Texts,
    suggestions::{Suggestions, offer},
};

const CHIP_GROUP: &str = "property";

/// The field open after a list, for a new item, or in place of a value.
#[derive(Clone)]
pub(crate) struct OpenField {
    pub(crate) key: SharedString,
    pub(crate) input: Entity<InputState>,
    /// The value it replaces, as last sent. `None`: for a new item.
    pub(crate) replaces: Option<SharedString>,
    /// For the name of a new key, `key` being empty: the keys whose value is a
    /// list in the other files.
    pub(crate) new_key: Option<Vec<SharedString>>,
    pub(crate) suggestions: Entity<ListState<Suggestions>>,
    /// They just came: to show when the field is drawn.
    pub(crate) offer: bool,
    /// Stops the host's search for them, with the field.
    _search: Option<Rc<Subscription>>,
    /// Its right-click menu opens, and takes the keyboard for a while.
    menu: bool,
}

impl OpenField {
    /// Whether it is for a value of `key`.
    pub(crate) fn is_of(&self, key: &str) -> bool {
        self.new_key.is_none() && self.key == key
    }
}

pub(crate) fn name(property: &Property) -> SharedString {
    SharedString::from(property.cells[0].text.to_string())
}

/// Not if its key is written twice: which one to edit can't be told.
fn is_once(property: &Property, all: &[Property]) -> bool {
    let same = |p: &&Property| p.cells[0].text == property.cells[0].text;
    all.iter().filter(same).count() == 1
}

/// The key typed, without the colon some write after it.
fn key_of(typed: &str) -> SharedString {
    let key = typed.trim();
    key.strip_suffix(':')
        .unwrap_or(key)
        .trim_end()
        .to_string()
        .into()
}

impl MarkdownView {
    /// Opens the field for a new key of the front matter, which must be there.
    pub fn add_key(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_field(SharedString::default(), None, window, cx);
        if let Some(field) = &mut self.open_field {
            field.new_key = Some(Vec::new());
            field.input.update(cx, |input, cx| {
                input.set_validator(|typed, _| front_matter::can_be_key(typed), cx)
            });
        }
        cx.emit(ViewEvent::KeysWanted);
    }

    /// The key typed: adds it, or finds the one there is, and goes on to its
    /// value. False: nothing was typed.
    fn key_typed(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(field) = &self.open_field else {
            return false;
        };
        let typed = key_of(&field.input.read(cx).value());
        if typed.is_empty() {
            return false;
        }
        let parsed = self.parsed();
        let front = parsed.block(0);
        let there = front.as_ref().and_then(|front| {
            let mut all = front.properties().iter();
            all.find(|p| name(p).eq_ignore_ascii_case(&typed))
        });
        let twice = |p| front.as_ref().is_some_and(|f| !is_once(p, f.properties()));
        let (key, list, said) = match there {
            Some(property) if twice(property) => return false,
            Some(property) => {
                let list = match property.kind {
                    PropertyKind::List => true,
                    PropertyKind::Text => false,
                    // No field for these.
                    PropertyKind::Checkbox(_) | PropertyKind::Raw => return false,
                };
                (name(property), list, property.said.to_string())
            }
            None => {
                let Some((key, PropertyEdit::New { list })) = self.take_typed(window, cx) else {
                    return false;
                };
                cx.emit(ViewEvent::PropertyEdited(
                    key.clone(),
                    PropertyEdit::New { list },
                ));
                let list = list || front_matter::is_list(&key);
                (key, list, String::new())
            }
        };
        self.open_field = None;
        self.open_field(key, (!list).then(|| said.into()), window, cx);
        true
    }

    /// Whether a field of the page has the keyboard: the host's keys that
    /// edit the document must not run.
    pub fn is_in_field(&self, window: &Window, cx: &App) -> bool {
        let field = self.open_field.as_ref().map(|a| a.input.focus_handle(cx));
        field.is_some_and(|field| field.is_focused(window))
    }

    fn open_field(
        &mut self,
        key: SharedString,
        replaces: Option<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.leave_field(window, cx);
        let input = cx.new(|cx| InputState::new(window, cx));
        input.update(cx, |input, cx| {
            if let Some(value) = &replaces {
                input.set_value(value.clone(), window, cx);
            }
            input.focus(window, cx);
        });
        cx.subscribe_in(&input, window, |this, input, event, window, cx| {
            // Not one there was before.
            let Some(open_field) = this.open_field.as_mut().filter(|a| a.input == *input) else {
                return;
            };
            match event {
                // For a new item, stays open for the next one; empty, it closes.
                InputEvent::PressEnter { .. } => {
                    if open_field.new_key.is_some() {
                        if !this.key_typed(window, cx) {
                            this.close_field(window, cx);
                        }
                        return;
                    }
                    let replaces = open_field.replaces.is_some();
                    if !this.add_typed(window, cx) || replaces {
                        this.close_field(window, cx);
                    }
                }
                InputEvent::Blur if window.is_window_active() => {
                    let menu = std::mem::take(&mut open_field.menu);
                    // Scrolled out of view, it still has the keyboard.
                    if !menu && !input.focus_handle(cx).is_focused(window) {
                        this.leave_field(window, cx);
                    }
                }
                _ => {}
            }
        })
        .detach();
        let original = replaces.clone().unwrap_or_default();
        let suggestions = Suggestions::new(cx.weak_entity(), &key, original);
        let suggestions = cx.new(|cx| ListState::new(suggestions, window, cx));
        if !key.is_empty() {
            cx.emit(ViewEvent::ValuesWanted(key.clone()));
        }
        self.open_field = Some(OpenField {
            new_key: None,
            suggestions,
            offer: false,
            key,
            input,
            replaces,
            _search: None,
            menu: false,
        });
        cx.notify();
    }

    /// Keeps `search`, the host's for [`ViewEvent::ValuesWanted`] or
    /// [`ViewEvent::KeysWanted`], until the field closes.
    pub fn while_field_open(&mut self, search: Subscription) {
        if let Some(field) = &mut self.open_field {
            field._search = Some(Rc::new(search));
        }
    }

    /// What is typed in the field and not in the text yet, with its key; a new
    /// item's field is emptied. For the host, before it saves or closes the document
    /// or changes its mode.
    pub fn take_typed(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<(SharedString, PropertyEdit)> {
        let field = self.open_field.as_mut()?;
        let typed = field.input.read(cx).value();
        if let Some(value) = &mut field.replaces {
            if *value == typed {
                return None;
            }
            *value = typed.clone();
            return Some((field.key.clone(), PropertyEdit::Set(typed.to_string())));
        }
        if key_of(&typed).is_empty() {
            return None;
        }
        let input = field.input.clone();
        let (key, edit) = match &field.new_key {
            Some(lists) => {
                let key = key_of(&typed);
                let list = lists.contains(&key);
                (key, PropertyEdit::New { list })
            }
            None => (field.key.clone(), PropertyEdit::Add(typed.to_string())),
        };
        input.update(cx, |input, cx| input.set_value("", window, cx));
        field.suggestions.update(cx, |list, cx| {
            list.delegate_mut().added(&typed);
            cx.notify();
        });
        Some((key, edit))
    }

    /// False: nothing was typed.
    fn add_typed(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let typed = self.take_typed(window, cx);
        let added = typed.map(|(key, edit)| cx.emit(ViewEvent::PropertyEdited(key, edit)));
        added.is_some()
    }

    /// Puts `text`, a suggestion chosen, in place of what is typed.
    pub(crate) fn choose(&mut self, text: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(field) = &self.open_field else {
            return;
        };
        let (input, replaces) = (field.input.clone(), field.replaces.is_some());
        let new_key = field.new_key.is_some();
        input.update(cx, |input, cx| input.set_value(text, window, cx));
        if new_key {
            self.key_typed(window, cx);
            return;
        }
        self.add_typed(window, cx);
        if replaces {
            self.close_field(window, cx);
        }
    }

    /// Adds what is typed and closes the field, if one is open.
    pub(crate) fn leave_field(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.add_typed(window, cx);
        if self.open_field.take().is_some() {
            cx.notify();
        }
    }

    fn close_field(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_field = None;
        window.focus(&self.focus, cx);
        cx.notify();
    }
}

/// The front matter: a row per key, lists as chips. `source`: of an empty one,
/// laid out but not seen.
pub(crate) fn properties_element(
    properties: &[Property],
    source: Option<AnyElement>,
    t: &mut Texts,
) -> AnyElement {
    let p = t.p;
    let rows = properties.iter().map(|property| {
        let name = name(property);
        let mut cells = property.cells.iter();
        let key = cells.next().map(|key| t.styled(key));
        let first = t.cell;
        let edits = t.with_cursor && is_once(property, properties);
        let values = cells.enumerate().map(|(i, value)| {
            let cell = first + i;
            let value = div().min_w_0().max_w_full().child(t.styled(value));
            match property.kind {
                PropertyKind::Text | PropertyKind::Checkbox(_) => value,
                PropertyKind::List => value
                    .debug_selector(move || format!("property-{cell}"))
                    .px_2()
                    .rounded(p.font_size * 0.6)
                    .bg(p.code_background)
                    .when(edits, |d| {
                        d.relative()
                            .group(CHIP_GROUP)
                            .child(remove_button(cell, &name, i, t))
                    }),
                PropertyKind::Raw => value
                    .font_family(p.mono_font_family.clone())
                    .text_size(p.font_size * 0.875),
            }
        });
        let mut values: Vec<_> = values.collect();
        let open = t.open_field.as_ref().filter(|f| edits && f.is_of(&name));
        let add = (edits && property.kind == PropertyKind::List).then(|| match open {
            Some(open) => field(open, t),
            _ => {
                let key = name.clone();
                plus_button(
                    format!("add-item-{name}"),
                    "+",
                    t,
                    move |this, window, cx| this.open_field(key.clone(), None, window, cx),
                )
            }
        });
        match property.kind {
            PropertyKind::Text if edits => {
                let value = values.pop();
                values.push(one_value(&name, &property.said, value, open, t));
            }
            PropertyKind::Checkbox(checked) => {
                let value = values.pop();
                values.push(checkbox(&name, checked, value, edits, t));
            }
            _ => {}
        }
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
    let new_key = t.with_cursor.then(|| match &t.open_field {
        Some(open) if open.new_key.is_some() => field(open, t),
        _ => plus_button("add-key".into(), "+ key", t, MarkdownView::add_key),
    });
    // The page looks for places in every text.
    let hidden = div().absolute().inset_0().overflow_hidden().opacity(0.);
    div()
        .relative()
        .children(source.map(|source| hidden.child(source)))
        .debug_selector(|| "properties".into())
        .mb_3()
        .px_3()
        .py_2()
        .rounded_md()
        .border_1()
        .border_color(p.border)
        .text_size(p.font_size * 0.9375)
        .children(rows)
        .children(new_key.map(|new| div().flex().py_0p5().child(new)))
        .into_any_element()
}

/// A one-line value: a click opens a field in its place.
fn one_value(
    key: &SharedString,
    said: &str,
    value: Option<Div>,
    open: Option<&OpenField>,
    t: &Texts,
) -> Div {
    let row = div().relative().flex_1().min_w_0();
    if let Some(open) = open {
        // Still laid out: the page looks for places in every text.
        let value = value.map(|v| v.absolute().top_0().left_0().w_full().opacity(0.));
        let hidden = div().absolute().inset_0().overflow_hidden();
        return row.child(hidden.children(value)).child(field(open, t));
    }
    let (this, over, p) = (t.this.clone(), t.this.clone(), t.p);
    let (name, key) = (key.clone(), key.clone());
    let said = SharedString::from(said.to_string());
    // Following a link, or selecting up to there.
    let is_pages = |this: &WeakEntity<MarkdownView>, window: &Window, cx: &App| {
        let links = this
            .upgrade()
            .is_some_and(|v| v.read(cx).follows_links(window, cx));
        links || window.modifiers().shift
    };
    row.child(
        div()
            .id(SharedString::from(format!("value-{key}")))
            .debug_selector(move || format!("value-{name}"))
            .w_full()
            // Empty: a line to click.
            .min_h(p.font_size * 1.4)
            .rounded(p.font_size * 0.3)
            .hover(|d| d.bg(p.code_background))
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                if !is_pages(&over, window, cx) {
                    cx.stop_propagation();
                }
            })
            .on_click(move |_, window, cx| {
                if is_pages(&this, window, cx) {
                    return;
                }
                cx.stop_propagation();
                let (key, said) = (key.clone(), said.clone());
                this.update(cx, |this, cx| this.open_field(key, Some(said), window, cx))
                    .ok();
            })
            .children(value),
    )
}

/// `true` or `false`, with a box to click.
fn checkbox(key: &SharedString, checked: bool, value: Option<Div>, edits: bool, t: &Texts) -> Div {
    let (this, name, key, p) = (t.this.clone(), key.clone(), key.clone(), t.p);
    let mark = div()
        .id(SharedString::from(format!("check-{key}")))
        .debug_selector(move || format!("check-{name}"))
        .flex_none()
        .child(if checked { "☑" } else { "☐" })
        .when(edits, |d| {
            d.cursor_pointer()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(move |_, window, cx| {
                    cx.stop_propagation();
                    let event = ViewEvent::PropertyEdited(key.clone(), PropertyEdit::Toggle);
                    this.update(cx, |this, cx| {
                        this.leave_field(window, cx);
                        cx.emit(event);
                    })
                    .ok();
                })
        });
    div()
        .flex()
        .gap_2()
        .child(mark)
        .children(value.map(|v| v.text_color(p.muted_text)))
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
            let event = ViewEvent::PropertyEdited(key.clone(), PropertyEdit::Remove(item));
            this.update(cx, |_, cx| cx.emit(event)).ok();
        })
        .child("×")
}

/// A `+`: for a new item or a new key.
fn plus_button(
    id: String,
    label: &'static str,
    t: &Texts,
    open: impl Fn(&mut MarkdownView, &mut Window, &mut Context<MarkdownView>) + 'static,
) -> AnyElement {
    let (this, selector, p) = (t.this.clone(), id.clone(), t.p);
    div()
        .id(SharedString::from(id))
        .debug_selector(move || selector)
        .px_2()
        .rounded(p.font_size * 0.6)
        .text_color(p.muted_text)
        .hover(|d| d.bg(p.code_background).text_color(p.text))
        .cursor_pointer()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(move |_, window, cx| {
            cx.stop_propagation();
            this.update(cx, |this, cx| open(this, window, cx)).ok();
        })
        .child(label)
        .into_any_element()
}

fn field(open_field: &OpenField, t: &Texts) -> AnyElement {
    let (this, right, p) = (t.this.clone(), t.this.clone(), t.p);
    div()
        .debug_selector(|| "new-item".into())
        .map(|d| match open_field.replaces {
            Some(_) => d.w_full(),
            None => d.w(p.font_size * 10.),
        })
        .rounded(p.font_size * 0.6)
        .bg(p.code_background)
        // Linux's is drawn in the window; elsewhere it is the system's.
        .when(cfg!(target_os = "linux"), |d| {
            d.capture_any_mouse_down(move |event, _, cx| {
                let menu = event.button == MouseButton::Right;
                right
                    .update(cx, |this, _| {
                        if let Some(open_field) = &mut this.open_field {
                            open_field.menu = menu;
                        }
                    })
                    .ok();
            })
        })
        // Not the page's, which would place its cursor.
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
        .on_action(move |_: &Escape, window, cx| {
            this.update(cx, |this, cx| this.close_field(window, cx))
                .ok();
        })
        .when(open_field.offer, |d| d.child(offer(t.this.clone())))
        .child(
            Input::new(&open_field.input)
                .xsmall()
                .appearance(false)
                .list(&open_field.suggestions),
        )
        .into_any_element()
}
