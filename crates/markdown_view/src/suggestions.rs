//! What other files have for the key whose field is open, offered under it.
//! The host finds them ([`ViewEvent::ValuesWanted`]); the popup, its keys and
//! clicks are gpui-component's `Input::list`.

use gpui_kit::component::{
    ActiveTheme as _, IndexPath,
    input::MoveDown,
    list::{ListDelegate, ListItem, ListState},
};
use gpui_kit::*;
use mdi_markdown::front_matter;

#[cfg(doc)]
use crate::ViewEvent;
use crate::{MarkdownView, properties::name};

/// Offered at once: typing narrows them.
const MAX_SHOWN: usize = 8;

pub(crate) struct Suggestions {
    view: WeakEntity<MarkdownView>,
    tags: bool,
    /// The value the field opened on: as long as it is there, all are offered.
    original: SharedString,
    /// With the number of files that have it, most used first.
    all: Vec<(SharedString, usize)>,
    /// Those for what is typed, in `all`.
    shown: Vec<usize>,
    typed: String,
    chosen: Option<IndexPath>,
}

impl Suggestions {
    pub(crate) fn new(view: WeakEntity<MarkdownView>, key: &str, original: SharedString) -> Self {
        Self {
            view,
            tags: front_matter::is_tags(key),
            original,
            all: Vec::new(),
            shown: Vec::new(),
            typed: String::new(),
            chosen: None,
        }
    }

    pub(crate) fn set(&mut self, all: Vec<(SharedString, usize)>) {
        self.all = all;
        self.filter();
    }

    /// Takes away those of `typed`, now in the list.
    pub(crate) fn added(&mut self, typed: &str) {
        let tags = self.tags;
        let parts: Vec<&str> = typed.split(|c| tags && c == ',').collect();
        let parts: Vec<&str> = parts.into_iter().map(|part| item(part, tags)).collect();
        self.all.retain(|(value, _)| !parts.contains(&&**value));
        self.filter();
    }

    fn filter(&mut self) {
        let typed = self.typed.trim();
        let last = typed.rsplit(|c| self.tags && c == ',').next();
        let query = match typed == self.original.trim() {
            true => String::new(),
            false => item(last.unwrap_or(""), self.tags).to_lowercase(),
        };
        // Those that start with it first.
        let (mut starts, mut has) = (Vec::new(), Vec::new());
        for (ix, (value, _)) in self.all.iter().enumerate() {
            match value.to_lowercase().find(&query) {
                Some(0) => starts.push(ix),
                Some(_) => has.push(ix),
                None => {}
            }
            if starts.len() == MAX_SHOWN {
                break;
            }
        }
        starts.extend(has);
        starts.truncate(MAX_SHOWN);
        self.shown = starts;
    }

    /// What the field says once `value` is chosen: after the tags typed before
    /// it, with commas.
    fn completed(&self, value: &str) -> String {
        match self.typed.rfind(',').filter(|_| self.tags) {
            Some(comma) => format!("{} {value}", &self.typed[..=comma]),
            None => value.to_string(),
        }
    }
}

fn item(typed: &str, tags: bool) -> &str {
    match tags {
        true => typed.trim().trim_start_matches('#').trim_start(),
        false => typed.trim(),
    }
}

impl ListDelegate for Suggestions {
    type Item = ListItem;

    fn perform_search(
        &mut self,
        query: &str,
        _: &mut Window,
        _: &mut Context<ListState<Self>>,
    ) -> Task<()> {
        self.typed = query.to_string();
        self.filter();
        Task::ready(())
    }

    fn items_count(&self, _: usize, _: &App) -> usize {
        self.shown.len()
    }

    fn render_item(
        &mut self,
        ix: IndexPath,
        _: &mut Window,
        cx: &mut Context<ListState<Self>>,
    ) -> Option<ListItem> {
        let (value, files) = self.all.get(*self.shown.get(ix.row)?)?;
        let row = ix.row;
        let content = div()
            .debug_selector(move || format!("suggestion-{row}"))
            .w_full()
            .flex()
            .gap_2()
            .child(div().flex_1().min_w_0().truncate().child(value.clone()))
            .child(
                div()
                    .flex_none()
                    .text_color(cx.theme().muted_foreground)
                    .child(files.to_string()),
            );
        let chosen = self.chosen == Some(ix);
        Some(ListItem::new(row).selected(chosen).child(content))
    }

    fn set_selected_index(
        &mut self,
        ix: Option<IndexPath>,
        _: &mut Window,
        _: &mut Context<ListState<Self>>,
    ) {
        self.chosen = ix;
    }

    fn confirm(&mut self, _: bool, window: &mut Window, cx: &mut Context<ListState<Self>>) {
        let chosen = self.chosen.and_then(|ix| self.shown.get(ix.row));
        let Some((value, _)) = chosen.and_then(|ix| self.all.get(*ix)) else {
            return;
        };
        let (view, text) = (self.view.clone(), self.completed(value));
        // The view changes this list too.
        window.defer(cx, move |window, cx| {
            view.update(cx, |view, cx| view.choose(text, window, cx))
                .ok();
        });
    }
}

impl MarkdownView {
    /// The values other files have for `key`, with how many files have each, most
    /// used first: the host's answer to [`ViewEvent::ValuesWanted`]. Not kept
    /// if its field is closed.
    pub fn set_suggestions(
        &mut self,
        key: &str,
        mut values: Vec<(String, usize)>,
        cx: &mut Context<Self>,
    ) {
        let there = self.values_of(key);
        let Some(field) = self.open_field.as_mut().filter(|f| f.is_of(key)) else {
            return;
        };
        match field.replaces {
            // One of a kind (a title) is no use elsewhere.
            Some(_) => values.retain(|(_, files)| *files > 1),
            None => values.retain(|(value, _)| !there.contains(value)),
        }
        field.offer = !values.is_empty();
        let values = values.into_iter().map(|(v, n)| (v.into(), n)).collect();
        field.suggestions.update(cx, |list, cx| {
            list.delegate_mut().set(values);
            cx.notify();
        });
        cx.notify();
    }

    /// The keys of the other files, with how many files have each and whether a
    /// new one starts a list, most used first: the host's answer to
    /// [`ViewEvent::KeysWanted`].
    pub fn set_key_suggestions(
        &mut self,
        keys: Vec<(String, usize, bool)>,
        cx: &mut Context<Self>,
    ) {
        let there: Vec<SharedString> = match self.parsed().block(0) {
            Some(front) => front.properties().iter().map(name).collect(),
            None => Vec::new(),
        };
        let Some(field) = self.open_field.as_mut() else {
            return;
        };
        let Some(lists) = &mut field.new_key else {
            return;
        };
        let keys = keys
            .into_iter()
            .map(|(k, n, list)| (SharedString::from(k), n, list));
        let keys: Vec<_> = keys
            .filter(|(key, ..)| !there.iter().any(|t| t.eq_ignore_ascii_case(key)))
            .collect();
        *lists = keys.iter().filter(|k| k.2).map(|k| k.0.clone()).collect();
        field.offer = !keys.is_empty();
        let keys = keys.into_iter().map(|(key, n, _)| (key, n)).collect();
        field.suggestions.update(cx, |list, cx| {
            list.delegate_mut().set(keys);
            cx.notify();
        });
        cx.notify();
    }

    /// Those this document has.
    fn values_of(&self, key: &str) -> Vec<String> {
        let parsed = self.parsed();
        let front = self.cursor_source().zip(parsed.block(0));
        front.map_or(Vec::new(), |(source, block)| {
            front_matter::values(&source.slice(0..block.range.end), key)
        })
    }
}

/// Opens the popup, once the field is drawn: as `Down` does. Not if something
/// was typed since, which opens it too.
pub(crate) fn offer(this: WeakEntity<MarkdownView>) -> impl IntoElement {
    canvas(
        move |_, window, cx| {
            window.defer(cx, move |window, cx| {
                let input = this.update(cx, |this, cx| {
                    let field = this.open_field.as_mut()?;
                    let offer = std::mem::take(&mut field.offer);
                    let original = field.replaces.clone().unwrap_or_default();
                    let same = field.input.read(cx).value() == original;
                    (offer && same).then(|| field.input.focus_handle(cx))
                });
                if let Ok(Some(input)) = input
                    && input.is_focused(window)
                {
                    input.dispatch_action(&MoveDown, window, cx);
                }
            });
        },
        |_, _, _, _| {},
    )
    .absolute()
    .size_0()
}
