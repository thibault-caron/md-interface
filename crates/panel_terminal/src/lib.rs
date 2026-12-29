//! Terminal panel: the user's shells, in the project folder, one per tab.
//! `terminal.rs` is one of them: `shell.rs` runs it, `keys.rs` and `mouse.rs`
//! say what is sent, `links.rs` finds links, `paint.rs` draws the cells.

mod colors;
mod keys;
mod links;
mod mouse;
mod paint;
mod shell;
mod terminal;

use std::path::PathBuf;

use gpui_kit::assets::IconName;
use gpui_kit::component::{
    ActiveTheme as _, Selectable as _, Sizable as _,
    button::{Button, ButtonVariants as _},
};
use gpui_kit::*;
use mdi_core::{OpenMatch, Panel};

use terminal::{Changed, Terminal};

pub const PANEL_ID: &str = "terminal";

/// Set around a terminal: there, most keys go to the shell (keymap).
pub const KEY_CONTEXT: &str = "Terminal";

actions!(
    terminal,
    [
        Copy,
        Paste,
        /// In a new tab.
        NewTerminal,
        CloseTerminal,
        NextTerminal,
        PreviousTerminal
    ]
);

pub struct TerminalPanel {
    folder: PathBuf,
    /// Never empty.
    tabs: Vec<Tab>,
    active: usize,
    /// A question is shown: no other meanwhile.
    asking: bool,
}

struct Tab {
    terminal: Entity<Terminal>,
    _subscriptions: [Subscription; 2],
}

/// The last tab was closed: the panel is to be hidden.
pub struct AllClosed;

impl EventEmitter<AllClosed> for TerminalPanel {}
impl EventEmitter<OpenMatch> for TerminalPanel {}

impl TerminalPanel {
    pub fn new(folder: PathBuf, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut this = Self {
            folder,
            tabs: Vec::new(),
            active: 0,
            asking: false,
        };
        this.tabs.push(this.tab(window, cx));
        this
    }

    fn tab(&self, window: &mut Window, cx: &mut Context<Self>) -> Tab {
        let terminal = cx.new(|cx| Terminal::new(self.folder.clone(), cx));
        let changed = cx.subscribe_in(&terminal, window, |this, terminal, event, window, cx| {
            match event {
                // `exit` closes its tab. The last one stays, to start another.
                Changed::Ended if this.tabs.len() > 1 => {
                    this.close(terminal.entity_id(), window, cx)
                }
                // The header shows it, even if the terminal is hidden.
                Changed::Ended | Changed::Title => cx.notify(),
            }
        });
        // A file clicked in the text.
        let link = cx.subscribe(&terminal, |_, _, link: &OpenMatch, cx| {
            cx.emit(link.clone())
        });
        Tab {
            terminal,
            _subscriptions: [changed, link],
        }
    }

    fn active(&self) -> &Entity<Terminal> {
        &self.tabs[self.active].terminal
    }

    fn open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let tab = self.tab(window, cx);
        self.tabs.insert(self.active + 1, tab);
        self.show(self.active + 1, window, cx);
    }

    /// Shows this tab, with the keyboard.
    fn show(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.active = ix;
        let focus = self.active().read(cx).focus.clone();
        window.focus(&focus, cx);
        cx.notify();
    }

    /// `by` tabs further, around the ends.
    fn go(&mut self, by: isize, window: &mut Window, cx: &mut Context<Self>) {
        let count = self.tabs.len() as isize;
        let ix = (self.active as isize + by).rem_euclid(count);
        self.show(ix as usize, window, cx);
    }

    /// Closes the tab, asking first if a program runs in it.
    fn ask_and_close(&mut self, id: EntityId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.iter().find(|t| t.terminal.entity_id() == id) else {
            return;
        };
        let Some(program) = tab.terminal.read(cx).running() else {
            return self.close(id, window, cx);
        };
        if self.asking || window.has_active_prompt() {
            return;
        }
        self.asking = true;
        let answer = window.prompt(
            PromptLevel::Warning,
            &format!("{program} is still running in this terminal. End it?"),
            Some("What it is doing will stop."),
            &["End", "Cancel"],
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            let end = answer.await == Ok(0);
            this.update_in(cx, |this, window, cx| {
                this.asking = false;
                if end {
                    this.close(id, window, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// Closing the last one hides the panel, with a new one ready.
    fn close(&mut self, id: EntityId, window: &mut Window, cx: &mut Context<Self>) {
        let ended = |t: &Tab| t.terminal.entity_id() == id;
        let Some(ix) = self.tabs.iter().position(ended) else {
            return;
        };
        let focused = self.tabs[ix].terminal.read(cx).focus.is_focused(window);
        self.tabs.remove(ix);
        if self.tabs.is_empty() {
            self.tabs.push(self.tab(window, cx));
            self.active = 0;
            if focused {
                self.show(0, window, cx);
            }
            cx.emit(AllClosed);
            cx.notify();
            return;
        }
        if ix < self.active {
            self.active -= 1;
        }
        self.active = self.active.min(self.tabs.len() - 1);
        if focused {
            self.show(self.active, window, cx);
        }
        cx.notify();
    }

    /// The terminal to dictate in: the one with the keyboard.
    pub fn takes_dictation(&self, window: &Window, cx: &App) -> Option<EntityId> {
        let focused = self.active().read(cx).focus.is_focused(window);
        let id = self.active().entity_id();
        (focused && self.shows(id, cx)).then_some(id)
    }

    /// Whether terminal `id` is that of the tab shown, its shell running.
    pub fn shows(&self, id: EntityId, cx: &App) -> bool {
        self.active().entity_id() == id && !self.active().read(cx).has_ended()
    }

    /// Writes what was dictated in terminal `id`; nothing if it was closed.
    pub fn put_phrase(&self, id: EntityId, text: &str, cx: &mut App) {
        let mut tabs = self.tabs.iter().map(|t| &t.terminal);
        if let Some(terminal) = tabs.find(|t| t.entity_id() == id) {
            terminal.update(cx, |terminal, cx| terminal.put_phrase(text, cx));
        }
    }

    /// The text on screen, for the UI tests.
    #[doc(hidden)]
    pub fn text(&self, cx: &App) -> String {
        self.active().read(cx).text()
    }

    /// The middle of a cell, for the UI tests.
    #[doc(hidden)]
    pub fn cell_place(&self, column: usize, row: usize, cx: &App) -> Option<Point<Pixels>> {
        self.active().read(cx).cell_place(column, row)
    }

    /// For the UI tests.
    #[doc(hidden)]
    pub fn has_ended(&self, cx: &App) -> bool {
        self.active().read(cx).has_ended()
    }

    /// The names of the tabs, for the UI tests.
    #[doc(hidden)]
    pub fn titles(&self, cx: &App) -> Vec<SharedString> {
        let tabs = self.tabs.iter();
        tabs.map(|t| t.terminal.read(cx).title()).collect()
    }

    /// The tab shown and how many there are, for the UI tests.
    #[doc(hidden)]
    pub fn tabs(&self) -> (usize, usize) {
        (self.active, self.tabs.len())
    }
}

impl Panel for TerminalPanel {
    fn panel_id(&self) -> &'static str {
        PANEL_ID
    }
    fn title(&self) -> SharedString {
        "Terminal".into()
    }
    fn icon(&self) -> IconName {
        IconName::SquareTerminal
    }
    fn toggle_action(&self) -> Box<dyn Action> {
        Box::new(mdi_core::actions::ToggleTerminal)
    }
    fn keyboard_focus(&self, cx: &App) -> Option<FocusHandle> {
        Some(self.active().read(cx).focus.clone())
    }
    /// About 80 columns, for programs that count on them.
    fn side_width(&self) -> Option<(&'static str, f32)> {
        Some(("terminal_width", 760.))
    }
    fn move_action(&self) -> Option<Box<dyn Action>> {
        Some(Box::new(mdi_core::actions::MoveTerminal))
    }
    fn running(&self, cx: &App) -> Vec<String> {
        let tabs = self.tabs.iter();
        tabs.filter_map(|t| t.terminal.read(cx).running()).collect()
    }

    /// The tabs, if there are several, and a button for a new one.
    fn header(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let several = self.tabs.len() > 1;
        let tabs = self.tabs.iter().enumerate().filter(|_| several);
        let tabs = tabs.map(|(ix, tab)| {
            let id = tab.terminal.entity_id();
            let title = tab.terminal.read(cx).title();
            let close = Button::new(("close-terminal", id))
                .ghost()
                .xsmall()
                .label("×")
                .tooltip("Close")
                .on_click(cx.listener(move |this, _, window, cx| {
                    // Not a click on the tab.
                    cx.stop_propagation();
                    this.ask_and_close(id, window, cx)
                }));
            let show = Button::new(("terminal", id))
                .ghost()
                .xsmall()
                .selected(ix == self.active)
                .tooltip(title.clone())
                .child(div().max_w(px(160.)).truncate().child(title))
                .on_click(cx.listener(move |this, _, window, cx| {
                    let ix = this.tabs.iter().position(|t| t.terminal.entity_id() == id);
                    if let Some(ix) = ix {
                        this.show(ix, window, cx);
                    }
                }));
            div()
                .flex()
                .flex_shrink_0()
                .items_center()
                .child(show)
                .child(close)
                .on_mouse_down(
                    MouseButton::Middle,
                    cx.listener(move |this, _, window, cx| this.ask_and_close(id, window, cx)),
                )
        });
        let tabs: Vec<_> = tabs.collect();
        let new = Button::new("new-terminal")
            .ghost()
            .xsmall()
            .label("+")
            .tooltip_with_action("New terminal", &NewTerminal, Some(KEY_CONTEXT))
            .on_click(cx.listener(|this, _, window, cx| this.open(window, cx)));
        let row = div()
            .flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .gap_1()
            .pl_1()
            .border_l_1()
            .border_color(cx.theme().border)
            .child(
                div()
                    .id("terminal-tabs")
                    .flex()
                    .min_w_0()
                    .gap_1()
                    .overflow_x_scroll()
                    .children(tabs),
            )
            .child(new);
        Some(row.into_any_element())
    }
}

impl Render for TerminalPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .on_action(cx.listener(|this, _: &NewTerminal, window, cx| this.open(window, cx)))
            .on_action(cx.listener(|this, _: &CloseTerminal, window, cx| {
                let id = this.active().entity_id();
                this.ask_and_close(id, window, cx)
            }))
            .on_action(cx.listener(|this, _: &NextTerminal, window, cx| this.go(1, window, cx)))
            .on_action(
                cx.listener(|this, _: &PreviousTerminal, window, cx| this.go(-1, window, cx)),
            )
            .child(self.active().clone())
    }
}
