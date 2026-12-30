//! One terminal: a shell, what is typed and drawn.

use std::{ops::Range, path::PathBuf};

use alacritty_terminal::{
    event::Event,
    grid::{Dimensions as _, Scroll},
    index::{Column, Line, Point as Cell, Side},
    selection::{Selection, SelectionType},
    term::{ClipboardType, TermMode, cell::Flags},
};
use futures::StreamExt as _;
use gpui_kit::component::{ActiveTheme as _, native_menu::NativeMenu};
use gpui_kit::*;
use mdi_core::OpenMatch;

use crate::{
    Copy, KEY_CONTEXT, Paste, colors, keys,
    links::{self, Target},
    mouse::{self, Mouse},
    paint,
    shell::{self, Screen, Shell},
};

pub enum Changed {
    /// The shell has ended.
    Ended,
    /// Its tab has another name.
    Title,
}

impl EventEmitter<Changed> for Terminal {}
impl EventEmitter<OpenMatch> for Terminal {}

/// How many rows a wrapped line is followed over, each way.
const MAX_WRAPPED: usize = 50;

/// A link in the text, from its first to its last cell.
#[derive(Clone, PartialEq)]
struct Link {
    cells: (Cell, Cell),
    target: Target,
}

/// The link under the mouse while `Ctrl` is down.
struct Pointed {
    link: Link,
    /// The file to open, once found. Until then, it doesn't show.
    file: Option<PathBuf>,
    _find: Option<Task<()>>,
}

pub struct Terminal {
    folder: PathBuf,
    pub focus: FocusHandle,
    /// What the program calls it.
    title: Option<SharedString>,
    state: State,
    /// Where the cells were drawn last, and the size of one.
    pub(crate) grid: Option<(Bounds<Pixels>, Size<Pixels>)>,
    /// Text being composed by an input method.
    pub(crate) composed: String,
    /// Part of a line scrolled, for touchpads.
    scrolled: f32,
    /// The program was told of this button, and the last cell (column, row)
    /// it was told of.
    pressed: Option<MouseButton>,
    told: Option<(usize, usize)>,
    /// The mouse, still down, began a selection here.
    selecting: bool,
    pointed: Option<Pointed>,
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

impl Terminal {
    pub fn new(folder: PathBuf, cx: &mut Context<Self>) -> Self {
        Self {
            folder,
            focus: cx.focus_handle(),
            title: None,
            state: State::Waiting,
            grid: None,
            composed: String::new(),
            scrolled: 0.,
            pressed: None,
            told: None,
            selecting: false,
            pointed: None,
        }
    }

    /// The name of its tab.
    pub fn title(&self) -> SharedString {
        self.title.clone().unwrap_or("Shell".into())
    }

    /// The program running in it.
    pub fn running(&self) -> Option<String> {
        match &self.state {
            State::Running(shell, _) => shell.running(),
            _ => None,
        }
    }

    pub(crate) fn shell(&self) -> Option<&Shell> {
        match &self.state {
            State::Running(shell, _) | State::Ended(shell) => Some(shell),
            State::Waiting | State::Failed(_) => None,
        }
    }

    /// The text on screen, for the UI tests.
    pub fn text(&self) -> String {
        let Some(shell) = self.shell() else {
            return String::new();
        };
        let term = shell.term.lock();
        let end = Cell::new(term.bottommost_line(), term.last_column());
        term.bounds_to_string(Cell::new(Line(0), Column(0)), end)
    }

    /// The middle of a cell, for the UI tests.
    pub fn cell_place(&self, column: usize, row: usize) -> Option<Point<Pixels>> {
        let (bounds, size) = self.grid?;
        let at = |n: usize, one: Pixels| one * (n as f32 + 0.4);
        Some(bounds.origin + point(at(column, size.width), at(row, size.height)))
    }

    /// For the UI tests.
    pub fn has_ended(&self) -> bool {
        matches!(self.state, State::Ended(_))
    }

    /// Laid out with room for `screen`: starts the shell, or tells it.
    pub(crate) fn fit(&mut self, screen: Screen, cx: &mut Context<Self>) {
        match &mut self.state {
            State::Running(shell, _) | State::Ended(shell) => {
                if shell.screen != screen {
                    // Its cells are elsewhere now, or gone.
                    self.pointed = None;
                }
                shell.resize(screen)
            }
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
                    let running = all.into_iter().all(|event| this.event(event, cx));
                    // The text may have changed under the mouse.
                    let link = this.pointed.as_ref().map(|p| &p.link);
                    if link.is_some_and(|l| this.link_at(l.cells.0).as_ref() != Some(l)) {
                        this.pointed = None;
                    }
                    running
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
            Event::Title(title) => {
                let title = title.trim();
                self.title = (!title.is_empty()).then(|| title.to_string().into());
                cx.emit(Changed::Title);
            }
            Event::ResetTitle => {
                self.title = None;
                cx.emit(Changed::Title);
            }
            event if shell::has_ended(&event) => {
                if let State::Running(shell, _) = std::mem::replace(&mut self.state, State::Waiting)
                {
                    self.state = State::Ended(shell);
                }
                self.title = None;
                cx.emit(Changed::Ended);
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
        let wheel = match lines > 0 {
            true => Mouse::WheelUp,
            false => Mouse::WheelDown,
        };
        if self.tell(wheel, event.position, event.modifiers) {
            for _ in 1..lines.unsigned_abs() {
                self.tell(wheel, event.position, event.modifiers);
            }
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

    /// The link at this cell. A file may not exist.
    fn link_at(&self, at: Cell) -> Option<Link> {
        let term = self.shell()?.term.lock();
        let grid = term.grid();
        let lines = term.topmost_line()..=term.bottommost_line();
        if !lines.contains(&at.line) || at.column > term.last_column() {
            return None;
        }
        let wraps = |line: Line| {
            grid[line][term.last_column()]
                .flags
                .contains(Flags::WRAPLINE)
        };
        let (mut first, mut last) = (at.line, at.line);
        for _ in 0..MAX_WRAPPED {
            if first > term.topmost_line() && wraps(first - 1i32) {
                first -= 1i32;
            }
            if last < term.bottommost_line() && wraps(last) {
                last += 1i32;
            }
        }
        let (mut text, mut cells) = (Vec::new(), Vec::new());
        for line in first.0..=last.0 {
            for column in 0..term.columns() {
                let cell = Cell::new(Line(line), Column(column));
                let flags = grid[cell].flags;
                if !flags.intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER) {
                    text.push(grid[cell].c);
                    cells.push(cell);
                }
            }
        }
        let ix = cells.partition_point(|cell| *cell <= at).checked_sub(1)?;
        let (range, target) = match grid[at].hyperlink() {
            Some(link) => {
                let same = |cell: &Cell| grid[*cell].hyperlink().as_ref() == Some(&link);
                let start = cells[..ix].iter().rposition(|c| !same(c));
                let end = cells[ix..].iter().position(|c| !same(c));
                let range = start.map_or(0, |s| s + 1)..end.map_or(cells.len(), |e| ix + e);
                (range, links::marked(link.uri())?)
            }
            None => links::at(&text, ix)?,
        };
        let cells = (cells[range.start], *cells[range].last()?);
        Some(Link { cells, target })
    }

    /// Follows the mouse: with `Ctrl` down, the link under it shows.
    fn point_at(&mut self, position: Point<Pixels>, mods: Modifiers, cx: &mut Context<Self>) {
        let inside = self.grid.is_some_and(|(b, _)| b.contains(&position));
        let link = (mods.secondary(cx) && inside)
            .then(|| self.link_at(self.cell_at(position)?.0))
            .flatten();
        if self.pointed.as_ref().map(|p| &p.link) == link.as_ref() {
            return;
        }
        cx.notify();
        self.pointed = link.map(|link| {
            let find = match &link.target {
                Target::Web(_) => None,
                Target::File(written, _) => {
                    let shell = self.shell().and_then(|shell| shell.folder());
                    let folders: Vec<_> = shell.into_iter().chain([self.folder.clone()]).collect();
                    let written = written.clone();
                    let find = cx.background_spawn(async move { links::find(&written, &folders) });
                    Some(cx.spawn(async move |this, cx| {
                        let file = find.await;
                        // Dropped if it points at something else meanwhile.
                        this.update(cx, |this, cx| {
                            if let Some(pointed) = &mut this.pointed {
                                pointed.file = file;
                                cx.notify();
                            }
                        })
                        .ok();
                    }))
                }
            };
            Pointed {
                link,
                file: None,
                _find: find,
            }
        });
    }

    /// The cells of the link that a click would open.
    pub(crate) fn link_shown(&self) -> Option<(Cell, Cell)> {
        let pointed = self.pointed.as_ref()?;
        let opens = pointed.file.is_some() || matches!(pointed.link.target, Target::Web(_));
        opens.then_some(pointed.link.cells)
    }

    /// Opens the link shown, if it is at `position`.
    fn open_link(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) -> bool {
        let at = self.cell_at(position).map(|(cell, _)| cell);
        let (Some((first, last)), Some(at)) = (self.link_shown(), at) else {
            return false;
        };
        if at < first || at > last {
            return false;
        }
        let Some(pointed) = self.pointed.take() else {
            return false;
        };
        match (pointed.link.target, pointed.file) {
            (Target::Web(url), _) => cx.open_url(&url),
            (Target::File(_, line), Some(path)) => cx.emit(OpenMatch {
                path,
                place: line.map(|line| (line.saturating_sub(1), 0..0)),
            }),
            (Target::File(..), None) => {}
        }
        // Else the mouse, still down, would go on with it.
        if let Some(shell) = self.shell() {
            shell.term.lock().selection = None;
        }
        cx.notify();
        true
    }

    /// Tells the program of the mouse, if it asks for it; not with `Shift`,
    /// which selects as usual.
    fn tell(&mut self, mouse: Mouse, position: Point<Pixels>, mods: Modifiers) -> bool {
        let State::Running(shell, _) = &self.state else {
            return false;
        };
        let mode = self.mode();
        // A button it knows of: it must hear of the release.
        if mods.shift && self.pressed.is_none() || !mode.intersects(TermMode::MOUSE_MODE) {
            return false;
        }
        let Some((cell, _)) = self.cell_at(position) else {
            return false;
        };
        let offset = shell.term.lock().grid().display_offset() as i32;
        let at = (cell.column.0, (cell.line.0 + offset).max(0) as usize);
        let moves = matches!(mouse, Mouse::Move(_));
        if !(moves && self.told == Some(at))
            && let Some(bytes) = mouse::bytes(mouse, at, mods, mode)
        {
            shell.write(bytes);
        }
        self.told = Some(at);
        match mouse {
            Mouse::Press(button) => self.pressed = Some(button),
            Mouse::Release(_) => self.pressed = None,
            _ => {}
        }
        true
    }

    fn mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.button == MouseButton::Left && event.modifiers.secondary(cx) {
            // The text may have scrolled since the mouse moved.
            self.point_at(event.position, event.modifiers, cx);
            if self.open_link(event.position, cx) {
                return;
            }
        }
        window.focus(&self.focus, cx);
        if self.tell(Mouse::Press(event.button), event.position, event.modifiers) {
            return;
        }
        #[cfg(target_os = "linux")]
        if event.button == MouseButton::Middle {
            let item = cx.read_from_primary();
            return self.paste_item(item, cx);
        }
        if event.button == MouseButton::Right {
            // The menu keeps the keyboard.
            window.prevent_default();
            NativeMenu::new()
                .menu_with_disabled("Copy", self.selected().is_none(), Box::new(Copy))
                .menu("Paste", Box::new(Paste))
                .show(event.position, window, cx);
        }
        if event.button != MouseButton::Left {
            return;
        }
        let kind = match event.click_count {
            1 => SelectionType::Simple,
            2 => SelectionType::Semantic,
            _ => SelectionType::Lines,
        };
        if let Some((cell, side)) = self.cell_at(event.position)
            && let Some(shell) = self.shell()
        {
            shell.term.lock().selection = Some(Selection::new(kind, cell, side));
            self.selecting = true;
            cx.notify();
        }
    }

    fn mouse_move(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        if event.pressed_button.is_none() {
            self.selecting = false;
            self.point_at(event.position, event.modifiers, cx);
        }
        let mouse = Mouse::Move(event.pressed_button);
        // Selecting goes on, here or where it began.
        let elsewhere = event.pressed_button.is_some() && self.pressed.is_none();
        if !elsewhere && self.tell(mouse, event.position, event.modifiers) {
            return;
        }
        if self.selecting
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
    fn mouse_up(&mut self, event: &MouseUpEvent, _: &mut Window, _cx: &mut Context<Self>) {
        if self.pressed == Some(event.button) {
            let release = Mouse::Release(event.button);
            self.tell(release, event.position, event.modifiers);
            self.pressed = None;
            return;
        }
        // Any click in the window is told here.
        let _selected = event.button == MouseButton::Left && std::mem::take(&mut self.selecting);
        #[cfg(target_os = "linux")]
        if _selected && let Some(text) = self.selected() {
            _cx.write_to_primary(ClipboardItem::new_string(text));
        }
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

    /// A phrase dictated, as if pasted. On one line and with no control
    /// character: it never runs anything.
    pub fn put_phrase(&mut self, text: &str, cx: &mut Context<Self>) {
        let text = text.replace(char::is_control, " ") + " ";
        self.send(keys::pasted(&text, self.mode()), cx);
    }

    fn paste_item(&mut self, item: Option<ClipboardItem>, cx: &mut Context<Self>) {
        if let Some(text) = item.and_then(|item| item.text()) {
            let text = keys::pasted(&text, self.mode());
            self.send(text, cx);
        }
    }
}

/// The text typed. The shell has the text: none is told here.
impl EntityInputHandler for Terminal {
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

impl Render for Terminal {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let message = match &self.state {
            State::Ended(_) => Some("The shell has ended. Enter: start another.".into()),
            State::Failed(message) => Some(message.clone()),
            State::Waiting | State::Running(..) => None,
        };
        let muted = cx.theme().muted_foreground;
        let root = div()
            .id("terminal")
            .debug_selector(|| "terminal".into())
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
            .on_mouse_move(cx.listener(Self::mouse_move))
            .on_modifiers_changed(
                cx.listener(|this, event: &ModifiersChangedEvent, window, cx| {
                    this.point_at(window.mouse_position(), event.modifiers, cx)
                }),
            )
            .on_hover(cx.listener(|this, inside: &bool, _, cx| {
                if !inside && this.pointed.take().is_some() {
                    cx.notify();
                }
            }));
        let buttons = [MouseButton::Left, MouseButton::Middle, MouseButton::Right];
        let root = buttons.into_iter().fold(root, |root, button| {
            root.on_mouse_down(button, cx.listener(Self::mouse_down))
                .on_mouse_up(button, cx.listener(Self::mouse_up))
                .on_mouse_up_out(button, cx.listener(Self::mouse_up))
        });
        let cells = paint::cells(cx.entity()).flex_1().min_h_0();
        let cells = match self.link_shown() {
            Some(_) => cells.cursor_pointer(),
            None => cells.cursor_text(),
        };
        root.child(cells).children(message.map(|m: SharedString| {
            let row = div().flex_shrink_0().py_1().text_sm();
            row.text_color(muted).child(m)
        }))
    }
}
