//! A list in a centered popup, filtered as you type; Enter or a click closes
//! it and runs the row.
//! - Help (`F1`, `Ctrl+Shift+P`): every key binding of the app. Runs the
//!   command on the view that had focus (e.g. bold on the Source selection).
//!   Built from the keymap, so new bindings show up by themselves.
//! - Recent folders (`Ctrl+R`).
//! - Templates (`Alt+Shift+I`).

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use mdi_core::actions::OpenFolder;

use crate::keymap;

/// Set around the palette; its keys (`keymap.rs`) use `Palette > Input`
/// so they beat the filter field's own Up/Down/Enter/Escape.
pub const KEY_CONTEXT: &str = "Palette";
pub const INPUT_CONTEXT: &str = "Palette > Input";

actions!(
    palette,
    [SelectPrev, SelectNext, Confirm, ConfirmInWindow, Dismiss]
);

/// Emitted once the palette is done: closed, a command ran, or a folder
/// or template was chosen.
pub struct Dismissed(pub Option<Chosen>);

#[derive(Clone)]
pub enum Chosen {
    Folder {
        path: PathBuf,
        /// To open in another window.
        new_window: bool,
    },
    Template(PathBuf),
}

enum Run {
    Action(Box<dyn Action>),
    Folder(PathBuf),
    Template(PathBuf),
}

struct Row {
    label: SharedString,
    /// Where it works: empty for everywhere, else "Markdown" / "Visual". For
    /// a folder or a template, the one it is in.
    scope: SharedString,
    keys: SharedString,
    run: Run,
    /// Whether it applies to the view that had focus.
    enabled: bool,
}

pub struct Palette {
    input: Entity<InputState>,
    rows: Vec<Row>,
    /// Indexes into `rows` matching the filter.
    shown: Vec<usize>,
    selected: usize,
    scroll: ScrollHandle,
    /// Focus before the palette opened; given back on close.
    restore: Option<FocusHandle>,
    /// A folder chosen opens in another window.
    new_window: bool,
    _sub: Subscription,
}

impl EventEmitter<Dismissed> for Palette {}

impl Palette {
    /// Every shortcut.
    pub fn help(window: &mut Window, cx: &mut Context<Self>) -> Self {
        // Before focusing the filter: availability is read from the focus.
        let rows = shortcuts(window, cx);
        Self::new("Search shortcuts", rows, window, cx)
    }

    /// These folders, then the command to open another one.
    pub fn folders(folders: Vec<PathBuf>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut rows: Vec<Row> = folders.into_iter().map(folder).collect();
        let open = shortcuts(window, cx).into_iter();
        rows.extend(open.filter(|r| matches!(&r.run, Run::Action(a) if a.partial_eq(&OpenFolder))));
        Self::new(
            "Recent folders (Ctrl+Enter: in a new window)",
            rows,
            window,
            cx,
        )
    }

    /// These files of `folder`.
    pub fn templates(
        folder: &Path,
        files: Vec<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let rows = files.into_iter().map(|path| {
            let inside = path.parent().and_then(|p| p.strip_prefix(folder).ok());
            Row {
                label: lossy(path.file_stem()),
                scope: lossy(inside.map(Path::as_os_str)),
                keys: "".into(),
                run: Run::Template(path),
                enabled: true,
            }
        });
        Self::new("Insert a template", rows.collect(), window, cx)
    }

    fn new(
        placeholder: &'static str,
        rows: Vec<Row>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let restore = window.focused(cx);
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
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
            new_window: false,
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
        let row = run
            .and_then(|i| self.rows.get(*self.shown.get(i)?))
            .filter(|r| r.enabled);
        if run.is_some() && row.is_none() {
            return; // Disabled row: stay open.
        }
        if let Some(focus) = &self.restore {
            window.focus(focus, cx);
        }
        let (action, chosen) = match row.map(|r| &r.run) {
            Some(Run::Action(action)) => (Some(action.boxed_clone()), None),
            Some(Run::Folder(path)) => {
                let chosen = Chosen::Folder {
                    path: path.clone(),
                    new_window: self.new_window,
                };
                (None, Some(chosen))
            }
            Some(Run::Template(path)) => (None, Some(Chosen::Template(path.clone()))),
            None => (None, None),
        };
        // Before the command runs: it may open a palette itself.
        cx.emit(Dismissed(chosen));
        if let Some(action) = action {
            // Deferred by GPUI: reaches the view focused just above.
            window.dispatch_action(action, cx);
        }
    }
}

fn lossy(name: Option<&OsStr>) -> SharedString {
    let name = name.unwrap_or_default().to_string_lossy();
    name.into_owned().into()
}

fn folder(path: PathBuf) -> Row {
    let name = path.file_name().unwrap_or(path.as_os_str());
    let parent = path.parent().unwrap_or(&path);
    Row {
        label: name.to_string_lossy().into_owned().into(),
        scope: parent.to_string_lossy().into_owned().into(),
        keys: "".into(),
        run: Run::Folder(path),
        enabled: true,
    }
}

/// One row per command and scope, its key bindings joined; then the commands
/// without a key.
fn shortcuts(window: &Window, cx: &App) -> Vec<Row> {
    let os = cx.platform_info().os;
    let bindings = cx.key_bindings();
    let bindings = bindings.borrow();
    let mut rows: Vec<Row> = Vec::new();
    for b in bindings.bindings() {
        let ctx = b.predicate().map(|p| p.to_string()).unwrap_or_default();
        if ctx.contains(KEY_CONTEXT) {
            continue; // The palette's own keys.
        }
        let scope: SharedString = match ctx.as_str() {
            "" | "Workspace" => "".into(),
            "MarkdownEditor" => "Markdown".into(),
            keymap::SOURCE | keymap::MARKDOWN_SOURCE => "Source".into(),
            "Input" if keymap::LISTED.contains(&b.action().name()) => "Source".into(),
            "MarkdownView" => "Visual, locked".into(),
            "MarkdownViewEdit" => "Visual".into(),
            "MarkdownImageViewer" => "Image".into(),
            // Not the keys left to the shell.
            "Terminal" if !b.action().partial_eq(&NoAction) => "Terminal".into(),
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
            .find(|r| r.scope == scope && matches!(&r.run, Run::Action(a) if a.name() == name))
        {
            Some(r) => r.keys = format!("{}  /  {keys}", r.keys).into(),
            None => rows.push(Row {
                label: humanize(name).into(),
                scope,
                keys: keys.into(),
                run: Run::Action(b.action().boxed_clone()),
                // Checks handlers, not bindings: hides compiled-out panels.
                enabled: window.is_action_available(b.action(), cx),
            }),
        }
    }
    rows.extend(keymap::without_key().map(|(scope, action)| Row {
        label: humanize(action.name()).into(),
        scope: scope.into(),
        keys: "".into(),
        enabled: window.is_action_available(&*action, cx),
        run: Run::Action(action),
    }));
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

impl Render for Palette {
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
                .map(|d| {
                    let scope = div().text_color(theme.muted_foreground);
                    let scope = scope.child(r.scope.clone());
                    match r.run {
                        Run::Action(_) => d
                            .child(div().flex_1().child(r.label.clone()))
                            .child(scope)
                            .child(div().w(rems(11.)).text_right().child(r.keys.clone())),
                        // A path can be long.
                        Run::Folder(_) | Run::Template(_) => d
                            .child(div().flex_shrink_0().child(r.label.clone()))
                            .child(scope.flex_1().min_w_0().truncate()),
                    }
                })
        });
        // Backdrop: a click outside the box closes.
        div()
            .id("palette-backdrop")
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .justify_center()
            .pt(rems(5.))
            .on_click(cx.listener(|this, _, window, cx| this.close(None, window, cx)))
            .child(
                div()
                    .id("palette")
                    .key_context(KEY_CONTEXT)
                    .on_action(cx.listener(|this, _: &SelectPrev, _, cx| this.select(-1, cx)))
                    .on_action(cx.listener(|this, _: &SelectNext, _, cx| this.select(1, cx)))
                    .on_action(cx.listener(|this, _: &Confirm, window, cx| {
                        this.close(Some(this.selected), window, cx)
                    }))
                    .on_action(cx.listener(|this, _: &ConfirmInWindow, window, cx| {
                        this.new_window = true;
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
                            .id("palette-list")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .track_scroll(&self.scroll)
                            .children(list),
                    ),
            )
    }
}
