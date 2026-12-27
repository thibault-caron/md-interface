//! Help palette (`F1`, `Ctrl+Shift+P`): every key binding of the app in a
//! centered popup, filtered as you type. Enter or a click closes it and runs
//! the command on the view that had focus (e.g. bold on the Source
//! selection). Built from the keymap, so new bindings show up by themselves.

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

/// Set around the palette; its keys (`keymap.rs`) use `HelpPalette > Input`
/// so they beat the filter field's own Up/Down/Enter/Escape.
pub const KEY_CONTEXT: &str = "HelpPalette";
pub const INPUT_CONTEXT: &str = "HelpPalette > Input";

actions!(help, [SelectPrev, SelectNext, Confirm, Dismiss]);

/// Emitted once the palette is done (closed, or a command ran).
pub struct Dismissed;

struct Row {
    label: SharedString,
    /// Where it works: empty for everywhere, else "Markdown" / "Preview".
    scope: SharedString,
    keys: SharedString,
    action: Box<dyn Action>,
    /// Whether it applies to the view that had focus.
    enabled: bool,
}

pub struct HelpPalette {
    input: Entity<InputState>,
    rows: Vec<Row>,
    /// Indexes into `rows` matching the filter.
    shown: Vec<usize>,
    selected: usize,
    scroll: ScrollHandle,
    /// Focus before the palette opened; given back on close.
    restore: Option<FocusHandle>,
    _sub: Subscription,
}

impl EventEmitter<Dismissed> for HelpPalette {}

impl HelpPalette {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let restore = window.focused(cx);
        // Before focusing the filter: availability is read from the focus.
        let rows = rows(window, cx);
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("Search shortcuts"));
        input.update(cx, |i, cx| i.focus_handle(cx).focus(window, cx));
        let sub = cx.subscribe(&input, |this, input, ev, cx| {
            if matches!(ev, InputEvent::Change) {
                let q = input.read(cx).value().to_lowercase();
                this.filter(&q);
                cx.notify();
            }
        });
        let mut this = Self {
            input,
            shown: Vec::new(),
            rows,
            selected: 0,
            scroll: ScrollHandle::new(),
            restore,
            _sub: sub,
        };
        this.filter("");
        this
    }

    fn filter(&mut self, query: &str) {
        self.shown = (0..self.rows.len())
            .filter(|&i| {
                let r = &self.rows[i];
                query.split_whitespace().all(|w| {
                    [&r.label, &r.scope, &r.keys]
                        .iter()
                        .any(|s| s.to_lowercase().contains(w))
                })
            })
            .collect();
        self.selected = 0;
        self.scroll.scroll_to_item(0);
    }

    fn select(&mut self, delta: isize, cx: &mut Context<Self>) {
        let n = self.shown.len() as isize;
        if n > 0 {
            self.selected = (self.selected as isize + delta).rem_euclid(n) as usize;
            self.scroll.scroll_to_item(self.selected);
            cx.notify();
        }
    }

    /// Closes the palette; with `run`, runs the row's command afterwards.
    pub fn close(&mut self, run: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        let action = run
            .and_then(|i| self.rows.get(*self.shown.get(i)?))
            .filter(|r| r.enabled)
            .map(|r| r.action.boxed_clone());
        if run.is_some() && action.is_none() {
            return; // Disabled row: stay open.
        }
        if let Some(focus) = &self.restore {
            window.focus(focus, cx);
        }
        if let Some(action) = action {
            // Deferred by GPUI: reaches the view focused just above.
            window.dispatch_action(action, cx);
        }
        cx.emit(Dismissed);
    }
}

/// One row per command and scope, its key bindings joined.
fn rows(window: &Window, cx: &App) -> Vec<Row> {
    let os = cx.platform_info().os;
    let keymap = cx.key_bindings();
    let keymap = keymap.borrow();
    let mut rows: Vec<Row> = Vec::new();
    for b in keymap.bindings() {
        let ctx = b.predicate().map(|p| p.to_string()).unwrap_or_default();
        if ctx.contains(KEY_CONTEXT) {
            continue; // The palette's own keys.
        }
        let scope: SharedString = match ctx.as_str() {
            "" | "Workspace" => "".into(),
            "MarkdownEditor" => "Markdown".into(),
            "MarkdownPreview" => "Preview".into(),
            "MarkdownLive" => "Live".into(),
            "MarkdownImageViewer" => "Image".into(),
            _ => continue, // Library bindings (editor, lists...).
        };
        let keys = b
            .keystrokes()
            .iter()
            .map(|k| k.display(os).to_string())
            .collect::<Vec<_>>()
            .join(" ");
        let name = b.action().name();
        match rows
            .iter_mut()
            .find(|r| r.scope == scope && r.action.name() == name)
        {
            Some(r) => r.keys = format!("{}  /  {keys}", r.keys).into(),
            None => rows.push(Row {
                label: humanize(name).into(),
                scope,
                keys: keys.into(),
                action: b.action().boxed_clone(),
                // Checks handlers, not bindings: hides compiled-out panels.
                enabled: window.is_action_available(b.action(), cx),
            }),
        }
    }
    rows
}

/// `mdi::ToggleBold` -> `Toggle bold`.
fn humanize(name: &str) -> String {
    let short = name.rsplit("::").next().unwrap_or(name);
    let mut out = String::new();
    for (i, c) in short.chars().enumerate() {
        if i > 0 && c.is_uppercase() {
            out.push(' ');
            out.extend(c.to_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

impl Render for HelpPalette {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let list = self.shown.iter().enumerate().map(|(pos, &i)| {
            let r = &self.rows[i];
            div()
                .id(pos)
                .flex()
                .gap_2()
                .px_2()
                .py_1()
                .rounded_sm()
                .when(pos == self.selected, |d| d.bg(theme.accent))
                .when(!r.enabled, |d| d.text_color(theme.muted_foreground))
                .when(r.enabled, |d| {
                    d.cursor_pointer().hover(|d| d.bg(theme.accent))
                })
                .on_click(cx.listener(move |this, _, window, cx| this.close(Some(pos), window, cx)))
                .child(div().flex_1().child(r.label.clone()))
                .child(
                    div()
                        .text_color(theme.muted_foreground)
                        .child(r.scope.clone()),
                )
                .child(div().w(rems(11.)).text_right().child(r.keys.clone()))
        });
        // Backdrop: a click outside the box closes.
        div()
            .id("help-backdrop")
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .justify_center()
            .pt(rems(5.))
            .on_click(cx.listener(|this, _, window, cx| this.close(None, window, cx)))
            .child(
                div()
                    .id("help-palette")
                    .key_context(KEY_CONTEXT)
                    .on_action(cx.listener(|this, _: &SelectPrev, _, cx| this.select(-1, cx)))
                    .on_action(cx.listener(|this, _: &SelectNext, _, cx| this.select(1, cx)))
                    .on_action(cx.listener(|this, _: &Confirm, window, cx| {
                        this.close(Some(this.selected), window, cx)
                    }))
                    .on_action(
                        cx.listener(|this, _: &Dismiss, window, cx| this.close(None, window, cx)),
                    )
                    .on_click(|_, _, cx| cx.stop_propagation())
                    .w(rems(36.))
                    .max_h(rems(28.))
                    .flex()
                    .flex_col()
                    .gap_1()
                    .p_2()
                    .text_sm()
                    .bg(theme.popover)
                    .text_color(theme.popover_foreground)
                    .border_1()
                    .border_color(theme.border)
                    .rounded(theme.radius)
                    .shadow_lg()
                    .child(Input::new(&self.input))
                    .child(
                        div()
                            .id("help-list")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .track_scroll(&self.scroll)
                            .children(list),
                    ),
            )
    }
}
