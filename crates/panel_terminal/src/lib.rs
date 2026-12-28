//! Terminal panel: the user's shell, in the project folder. `shell.rs` runs
//! it, `keys.rs` says what keys send, `paint.rs` draws the cells.

mod colors;
mod keys;
mod paint;
mod shell;

use std::{ops::Range, path::PathBuf};

use alacritty_terminal::{
    event::Event,
    grid::{Dimensions as _, Scroll},
    index::{Column, Line, Point as Cell, Side},
    selection::{Selection, SelectionType},
    term::{ClipboardType, TermMode},
};
use futures::StreamExt as _;
use gpui_kit::assets::IconName;
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::*;
use mdi_core::Panel;

use shell::{Screen, Shell};

pub const PANEL_ID: &str = "terminal";

/// Set around the terminal: there, most keys go to the shell (keymap).
pub const KEY_CONTEXT: &str = "Terminal";

actions!(terminal, [Copy, Paste]);

pub struct TerminalPanel {
    folder: PathBuf,
    focus: FocusHandle,
    state: State,
    /// Where the cells were drawn last, and the size of one.
    grid: Option<(Bounds<Pixels>, Size<Pixels>)>,
    /// Text being composed by an input method.
    composed: String,
    /// Part of a line scrolled, for touchpads.
    scrolled: f32,
}

enum State {
    /// Starts once shown: the shell must know its size.
    Waiting,
    /// The task follows its events.
    Running(Shell, #[expect(dead_code)] Task<()>),
    /// Its last screen stays. `Enter` starts another.
    Ended(Shell),
    Failed(SharedString),
}

impl TerminalPanel {
    pub fn new(folder: PathBuf, cx: &mut Context<Self>) -> Self {
        Self {
            folder,
            focus: cx.focus_handle(),
            state: State::Waiting,
            grid: None,
            composed: String::new(),
            scrolled: 0.,
        }
    }

    fn shell(&self) -> Option<&Shell> {
        match &self.state {
            State::Running(shell, _) | State::Ended(shell) => Some(shell),
            State::Waiting | State::Failed(_) => None,
        }
    }

    /// The text on screen, for the UI tests.
    #[doc(hidden)]
    pub fn text(&self) -> String {
        let Some(shell) = self.shell() else {
            return String::new();
        };
        let term = shell.term.lock();
        let end = Cell::new(term.bottommost_line(), term.last_column());
        term.bounds_to_string(Cell::new(Line(0), Column(0)), end)
    }

    /// For the UI tests.
    #[doc(hidden)]
    pub fn has_ended(&self) -> bool {
        matches!(self.state, State::Ended(_))
    }

    /// Laid out with room for `screen`: starts the shell, or tells it.
    fn fit(&mut self, screen: Screen, cx: &mut Context<Self>) {
        match &mut self.state {
            State::Running(shell, _) | State::Ended(shell) => shell.resize(screen),
            // UI tests start no shell, but the one that asks for it.
            State::Waiting => {
                if let Some(app) = cx.try_global::<mdi_core::InApp>() {
                    let program = app.shell.clone().map(|shell| (shell, Vec::new()));
                    self.start(program, screen, cx);
                }
            }
            State::Failed(_) => {}
        }
    }

    fn start(
        &mut self,
        program: Option<(String, Vec<String>)>,
        screen: Screen,
        cx: &mut Context<Self>,
    ) {
        let (shell, mut events) = match Shell::start(&self.folder, program, screen) {
            Ok(started) => started,
            Err(err) => {
                let message = format!("The shell can't start: {err}. Enter: try again.");
                self.state = State::Failed(message.into());
                return cx.notify();
            }
        };
        let task = cx.spawn(async move |this, cx| {
            while let Some(event) = events.next().await {
                // All those there: one redraw.
                let mut all = vec![event];
                all.extend(std::iter::from_fn(|| events.try_recv().ok()));
                let running = this.update(cx, |this, cx| {
                    cx.notify();
                    all.into_iter().all(|event| this.event(event, cx))
                });
                if !running.unwrap_or(false) {
                    return;
                }
            }
        });
        self.state = State::Running(shell, task);
    }

    /// False once the shell has ended.
    fn event(&mut self, event: Event, cx: &mut Context<Self>) -> bool {
        let State::Running(shell, _) = &self.state else {
            return false;
        };
        match event {
            Event::PtyWrite(text) => shell.write(text.into_bytes()),
            Event::ColorRequest(ix, reply) => {
                let color = colors::Palette::new(cx).index(ix, shell.term.lock().colors());
                shell.write(reply(colors::rgb_of(color)).into_bytes());
            }
            Event::TextAreaSizeRequest(reply) => {
                shell.write(reply(shell.screen.into()).into_bytes());
            }
            Event::ClipboardStore(ClipboardType::Clipboard, text) => {
                cx.write_to_clipboard(ClipboardItem::new_string(text));
            }
            Event::ChildExit(_) | Event::Exit => {
                if let State::Running(shell, _) = std::mem::replace(&mut self.state, State::Waiting)
                {
                    self.state = State::Ended(shell);
                }
                return false;
            }
            _ => {}
        }
        true
    }

    /// Sends what the user typed, showing the end of the text.
    fn send(&mut self, text: String, cx: &mut Context<Self>) {
        if let State::Running(shell, _) = &self.state {
            let mut term = shell.term.lock();
            term.selection = None;
            term.scroll_display(Scroll::Bottom);
            drop(term);
            shell.write(text.into_bytes());
            cx.notify();
        }
    }

    fn mode(&self) -> TermMode {
        self.shell()
            .map_or(TermMode::NONE, |shell| *shell.term.lock().mode())
    }

    fn key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let key = &event.keystroke;
        if !matches!(self.state, State::Running(..)) {
            if key.key == "enter" {
                // Once laid out.
                self.state = State::Waiting;
                cx.stop_propagation();
                cx.notify();
            }
            return;
        }
        let mode = self.mode();
        if key.modifiers.shift && !mode.contains(TermMode::ALT_SCREEN) {
            let scroll = match key.key.as_str() {
                "pageup" => Some(Scroll::PageUp),
                "pagedown" => Some(Scroll::PageDown),
                "home" => Some(Scroll::Top),
                "end" => Some(Scroll::Bottom),
                _ => None,
            };
            if let Some(scroll) = scroll {
                cx.stop_propagation();
                return self.scroll(scroll, cx);
            }
        }
        if let Some(sent) = keys::bytes(key, mode) {
            cx.stop_propagation();
            self.send(sent, cx);
        }
    }

    fn scroll(&mut self, scroll: Scroll, cx: &mut Context<Self>) {
        if let Some(shell) = self.shell() {
            shell.term.lock().scroll_display(scroll);
            cx.notify();
        }
    }

    fn wheel(&mut self, event: &ScrollEvent, _: &mut Window, cx: &mut Context<Self>) {
        let Some((_, cell)) = self.grid else { return };
        self.scrolled += event.delta.pixel_delta(cell.height).y / cell.height;
        let lines = self.scrolled.trunc();
        self.scrolled -= lines;
        let lines = lines as i32;
        if lines == 0 {
            return;
        }
        // Full-screen programs (`less`, an editor) have no history: arrows.
        let mode = self.mode();
        if mode.contains(TermMode::ALT_SCREEN | TermMode::ALTERNATE_SCROLL) {
            let arrow = match (lines > 0, mode.contains(TermMode::APP_CURSOR)) {
                (true, true) => "\x1bOA",
                (true, false) => "\x1b[A",
                (false, true) => "\x1bOB",
                (false, false) => "\x1b[B",
            };
            return self.send(arrow.repeat(lines.unsigned_abs() as usize), cx);
        }
        self.scroll(Scroll::Delta(lines), cx);
    }

    /// The cell at `position`, or the nearest one, and the half of it.
    fn cell_at(&self, position: Point<Pixels>) -> Option<(Cell, Side)> {
        let (bounds, size) = self.grid?;
        let term = self.shell()?.term.lock();
        let at = position - bounds.origin;
        let (x, y) = ((at.x / size.width).max(0.), (at.y / size.height).max(0.));
        let line = (y as usize).min(term.screen_lines() - 1);
        let line = Line(line as i32 - term.grid().display_offset() as i32);
        let (column, side) = match x as usize {
            column if column >= term.columns() => (term.last_column(), Side::Right),
            column if x.fract() < 0.5 => (Column(column), Side::Left),
            column => (Column(column), Side::Right),
        };
        Some((Cell::new(line, column), side))
    }

    fn mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        let kind = match event.click_count {
            1 => SelectionType::Simple,
            2 => SelectionType::Semantic,
            _ => SelectionType::Lines,
        };
        if let Some((cell, side)) = self.cell_at(event.position)
            && let Some(shell) = self.shell()
        {
            shell.term.lock().selection = Some(Selection::new(kind, cell, side));
            cx.notify();
        }
    }

    fn mouse_move(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        if event.pressed_button == Some(MouseButton::Left)
            && let Some((cell, side)) = self.cell_at(event.position)
            && let Some(shell) = self.shell()
            && let Some(selection) = &mut shell.term.lock().selection
        {
            selection.update(cell, side);
            cx.notify();
        }
    }

    fn selected(&self) -> Option<String> {
        let text = self.shell()?.term.lock().selection_to_string()?;
        (!text.is_empty()).then_some(text)
    }

    /// The text selected can be pasted with the middle button, as in other
    /// Linux terminals.
    fn mouse_up(&mut self, _: &MouseUpEvent, _: &mut Window, _cx: &mut Context<Self>) {
        #[cfg(target_os = "linux")]
        if let Some(text) = self.selected() {
            _cx.write_to_primary(ClipboardItem::new_string(text));
        }
    }

    #[cfg(target_os = "linux")]
    fn middle_click(&mut self, _: &MouseDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let item = cx.read_from_primary();
        self.paste_item(item, cx);
    }

    fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = self.selected() {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
    }

    fn paste(&mut self, _: &Paste, _: &mut Window, cx: &mut Context<Self>) {
        let item = cx.read_from_clipboard();
        self.paste_item(item, cx);
    }

    fn paste_item(&mut self, item: Option<ClipboardItem>, cx: &mut Context<Self>) {
        if let Some(text) = item.and_then(|item| item.text()) {
            let text = keys::pasted(&text, self.mode());
            self.send(text, cx);
        }
    }
}

/// The text typed. The shell has the text: none is told here.
impl EntityInputHandler for TerminalPanel {
    fn text_for_range(
        &mut self,
        _: Range<usize>,
        _: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        None
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: 0..0,
            reversed: false,
        })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        let len = self.composed.encode_utf16().count();
        (len > 0).then_some(0..len)
    }

    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.composed.clear();
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.composed.clear();
        self.send(text.to_string(), cx);
        cx.notify();
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        text: &str,
        _: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.composed = text.to_string();
        cx.notify();
    }

    /// Where the input method shows its choices: at the cursor.
    fn bounds_for_range(
        &mut self,
        _: Range<usize>,
        _: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let (bounds, size) = self.grid?;
        let term = self.shell()?.term.lock();
        let cursor = term.grid().cursor.point;
        let at = point(
            size.width * cursor.column.0 as f32,
            size.height * cursor.line.0 as f32,
        );
        Some(Bounds::new(bounds.origin + at, size))
    }

    fn character_index_for_point(
        &mut self,
        _: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        None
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
    fn keyboard_focus(&self, _cx: &App) -> Option<FocusHandle> {
        Some(self.focus.clone())
    }
}

impl Render for TerminalPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let message = match &self.state {
            State::Ended(_) => Some("The shell has ended. Enter: start another.".into()),
            State::Failed(message) => Some(message.clone()),
            State::Waiting | State::Running(..) => None,
        };
        let muted = cx.theme().muted_foreground;
        let root = div()
            .id("terminal")
            .key_context(KEY_CONTEXT)
            .track_focus(&self.focus)
            .size_full()
            .flex()
            .flex_col()
            .px_2()
            .pt_1()
            .on_action(cx.listener(Self::copy))
            .on_action(cx.listener(Self::paste))
            .on_key_down(cx.listener(Self::key_down))
            .on_scroll(cx.listener(Self::wheel))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::mouse_down))
            .on_mouse_move(cx.listener(Self::mouse_move))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::mouse_up));
        #[cfg(target_os = "linux")]
        let root = root.on_mouse_down(MouseButton::Middle, cx.listener(Self::middle_click));
        root.child(paint::cells(cx.entity()).flex_1().min_h_0().cursor_text())
            .children(message.map(|m: SharedString| {
                let row = div().flex_shrink_0().py_1().text_sm();
                row.text_color(muted).child(m)
            }))
    }
}
