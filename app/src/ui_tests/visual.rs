//! Visual mode. Also moving by table rows and columns, which works there and
//! in Source.

use super::*;

/// Visual mode shows the editor's cursor: a click there moves it, and Source
/// goes on from the same place.
#[gpui_kit::test]
fn visual_click_moves_the_cursor(cx: &mut TestAppContext) {
    let file = TempFile::new("a **b**");
    let window = open(cx, &file);
    let press = |key: &str, cx: &mut TestAppContext| {
        cx.update_window(window.into(), |_, window, cx| window.press(key, cx))
            .unwrap();
        cx.run_until_parked();
    };
    let main = main_area(window, cx);
    let cursor = |cx: &mut TestAppContext| {
        main.read_with(cx, |m, cx| m.active_editor().unwrap().read(cx).cursor())
    };
    // Right of the only line: its end.
    let click = |cx: &mut TestAppContext| {
        // The frame of the new mode.
        cx.update_window(window.into(), |_, window, cx| window.draw(cx).clear(cx))
            .unwrap();
        let mut cx = gpui_kit::VisualTestContext::from_window(window.into(), cx);
        let place = gpui_kit::point(gpui_kit::px(900.), gpui_kit::px(110.));
        cx.simulate_click(place, gpui_kit::Modifiers::none());
        cx.run_until_parked();
    };
    press("ctrl-1", cx);
    click(cx);
    assert_eq!(cursor(cx), 0, "locked: read-only");
    press("ctrl-3", cx);
    click(cx);
    assert_eq!(cursor(cx), 5);
    press("ctrl-2", cx);
    cx.update_window(window.into(), |_, window, cx| window.input("^", cx))
        .unwrap();
    press("ctrl-s", cx);
    assert_eq!(std::fs::read_to_string(&file.0).unwrap(), "a **b^**");
}

/// The arrow keys move Visual mode's cursor, and Source's with it; when
/// locked they only scroll.
#[gpui_kit::test]
fn visual_keys_move_the_cursor(cx: &mut TestAppContext) {
    let file = TempFile::new("one **two**\n\n> a\n> b\n");
    let window = open(cx, &file);
    let main = main_area(window, cx);
    let press = |key: &str, cx: &mut TestAppContext| {
        cx.update_window(window.into(), |_, window, cx| window.press(key, cx))
            .unwrap();
        cx.run_until_parked();
        main.read_with(cx, |m, cx| m.active_editor().unwrap().read(cx).cursor())
    };
    press("ctrl-1", cx);
    assert_eq!(press("right", cx), 0);
    press("ctrl-3", cx);
    assert_eq!(press("right", cx), 1);
    assert_eq!(press("ctrl-right", cx), 3);
    // After the `**`, which shows there.
    assert_eq!(press("end", cx), 11);
    // After the `> ` of the second line.
    press("ctrl-end", cx);
    assert_eq!(press("left", cx), 19);
    // The quote is indented: a character further.
    assert_eq!(press("up", cx), 3);
    assert_eq!(press("home", cx), 0);
    press("shift-end", cx);
    assert_eq!(press("ctrl-home", cx), 0);
}

/// Visual mode on `text`, with keys to press and text to type; then the
/// source, `|` where the cursor is.
struct VisualMode<'a> {
    window: WindowHandle<Root>,
    _file: TempFile,
    cx: &'a mut TestAppContext,
}

impl<'a> VisualMode<'a> {
    fn new(text: &str, cx: &'a mut TestAppContext) -> Self {
        let file = TempFile::new(text);
        let window = open(cx, &file);
        let mut visual = Self {
            window,
            _file: file,
            cx,
        };
        visual.keys("ctrl-3");
        visual
    }

    fn draw(&mut self) {
        self.cx.run_until_parked();
        self.cx
            .update_window(self.window.into(), |_, window, cx| {
                window.draw(cx).clear(cx)
            })
            .unwrap();
        self.cx.run_until_parked();
    }

    /// Each key in a frame of its own.
    fn keys(&mut self, keys: &str) -> String {
        for key in keys.split(' ') {
            self.cx
                .update_window(self.window.into(), |_, window, cx| window.press(key, cx))
                .unwrap();
            self.draw();
        }
        self.text()
    }

    fn typed(&mut self, text: &str) -> String {
        for c in text.chars() {
            self.cx
                .update_window(self.window.into(), |_, window, cx| {
                    window.input(&c.to_string(), cx)
                })
                .unwrap();
            self.draw();
        }
        self.text()
    }

    /// As when the user is in it: a field left is told so.
    fn activate(&mut self) {
        self.cx
            .update_window(self.window.into(), |_, window, _| window.activate_window())
            .unwrap();
        self.draw();
    }

    /// A click on what has this debug name, the mouse there first.
    fn click(&mut self, name: &'static str) -> String {
        let mut cx = gpui_kit::VisualTestContext::from_window(self.window.into(), self.cx);
        let at = cx.debug_bounds(name).expect(name).center();
        cx.simulate_mouse_move(at, None, gpui_kit::Modifiers::none());
        self.draw();
        let mut cx = gpui_kit::VisualTestContext::from_window(self.window.into(), self.cx);
        cx.simulate_click(at, gpui_kit::Modifiers::none());
        self.draw();
        self.text()
    }

    fn text(&mut self) -> String {
        let main = self.main();
        main.read_with(self.cx, |m, cx| {
            let state = m.active_editor().unwrap().read(cx);
            let mut text = state.text().to_string();
            text.insert(state.cursor(), '|');
            text
        })
    }
}

#[gpui_kit::test]
fn visual_typing(cx: &mut TestAppContext) {
    let mut visual = VisualMode::new("a **b** c\n", cx);
    assert_eq!(visual.typed("xy"), "xy|a **b** c\n");
    // Typed in one go: undone in one go.
    assert_eq!(visual.keys("ctrl-z"), "|a **b** c\n");
    assert_eq!(visual.keys("ctrl-y"), "xy|a **b** c\n");
    assert_eq!(visual.keys("end backspace"), "xya **b** |\n");
    assert_eq!(visual.typed("d e"), "xya **b** d e|\n");
    assert_eq!(visual.keys("ctrl-backspace"), "xya **b** d |\n");
    // Over a selection, which is `b d` here; the bold goes with its text.
    assert_eq!(visual.keys("left"), "xya **b** d| \n");
    visual.keys("shift-left shift-left shift-left");
    assert_eq!(visual.typed("é"), "xya é| \n");
    // The selection is back with the text, and the next key replaces it.
    visual.keys("ctrl-z");
    assert_eq!(visual.typed("z"), "xya z| \n");
}

#[gpui_kit::test]
fn visual_enter(cx: &mut TestAppContext) {
    let mut visual = VisualMode::new("a\n", cx);
    assert_eq!(visual.keys("end enter"), "a\n\n|");
    assert_eq!(visual.typed("- b"), "a\n\n- b|\n");
    assert_eq!(visual.keys("enter"), "a\n\n- b\n- |\n");
    assert_eq!(visual.typed("c"), "a\n\n- b\n- c|\n");
    // Out of the list; the text typed then is not the item's.
    assert_eq!(visual.keys("enter enter"), "a\n\n- b\n- c\n|\n");
    assert_eq!(visual.typed("d"), "a\n\n- b\n- c\n\nd|\n");
    assert_eq!(visual.keys("home backspace"), "a\n\n- b\n- c|d\n");
    assert_eq!(visual.keys("shift-enter"), "a\n\n- b\n- c\\\n  |d\n");
    // To the texts around the new line.
    let mut visual = VisualMode::new("a\n\nb\n", visual.cx);
    visual.keys("end enter");
    assert_eq!(visual.text(), "a\n\n|\nb\n");
    assert_eq!(visual.keys("left"), "a|\n\n\nb\n");
    assert_eq!(visual.keys("right right"), "a\n\n\n|b\n");
}

/// A last row without its cells: the markup shown is in the one it has.
#[gpui_kit::test]
fn visual_deletes_from_a_short_row(cx: &mut TestAppContext) {
    let text = "a|b\n-|-\nx **y**";
    let mut visual = VisualMode::new(text, cx);
    for select in ["shift-up", "shift-left shift-left shift-left shift-left"] {
        visual = VisualMode::new(text, visual.cx);
        visual.keys("ctrl-end");
        visual.keys(select);
        let left = visual.keys("delete");
        assert!(
            left.starts_with("a|") && left.len() < text.len(),
            "{left:?}"
        );
    }
}

/// Typed in a cell its row does not have: the row gets it.
#[gpui_kit::test]
fn visual_types_in_a_missing_cell(cx: &mut TestAppContext) {
    let mut visual = VisualMode::new("| a | b |\n|---|---|\n| x |\n| y | z |\n", cx);
    visual.keys("down end right");
    let row = |text: String| text.lines().nth(2).unwrap().to_string();
    assert_eq!(row(visual.typed("cd")), "| x | cd| |");
    assert_eq!(row(visual.keys("backspace")), "| x | c| |");
    assert!(visual.text().ends_with("\n| y | z |\n"));
}

/// What closes a heading stays with it, or goes when a text joins.
#[gpui_kit::test]
fn visual_closed_headings(cx: &mut TestAppContext) {
    let mut visual = VisualMode::new("Tit\n===\n\nb\n", cx);
    assert_eq!(visual.keys("end left enter"), "Ti\n===\n\n|t\n\nb\n");
    assert_eq!(visual.keys("backspace"), "# Ti|t\n\nb\n");
    let mut visual = VisualMode::new("a\n\n## T ##\n", visual.cx);
    assert_eq!(visual.keys("end delete"), "a|T\n");
    let undone = visual.keys("ctrl-z");
    assert_eq!(undone.replace('|', ""), "a\n\n## T ##\n");
}

#[gpui_kit::test]
fn visual_empty_file(cx: &mut TestAppContext) {
    let mut visual = VisualMode::new("", cx);
    assert_eq!(visual.typed("# T"), "# T|");
    assert_eq!(visual.keys("enter"), "# T\n\n|");
    assert_eq!(visual.typed("x"), "# T\n\nx|\n");
    visual.keys("ctrl-a");
    assert_eq!(visual.keys("delete"), "|");
}

#[gpui_kit::test]
fn visual_tables_and_commands(cx: &mut TestAppContext) {
    let mut visual = VisualMode::new("| a | b |\n| - | - |\n| c | d |\n", cx);
    visual.keys("end");
    assert_eq!(visual.typed("|"), "| a\\|| | b |\n| - | - |\n| c | d |\n");
    // A row down.
    let row = |text: String| text.lines().nth(2).unwrap().to_string();
    assert_eq!(row(visual.keys("enter")), "| c| | d |");
    visual.keys("tab");
    assert_eq!(row(visual.typed("e")), "| c   | de|   |");

    let mut visual = VisualMode::new("one two\n", visual.cx);
    visual.keys("ctrl-shift-right");
    assert_eq!(visual.keys("ctrl-b").replace('|', ""), "**one** two\n");
    assert_eq!(visual.keys("ctrl-b").replace('|', ""), "one two\n");
    visual.keys("ctrl-x");
    assert_eq!(visual.text(), "| two\n");
    assert_eq!(visual.keys("ctrl-v"), "one| two\n");
}

/// Every blank line but the first is a row, that the arrows and clicks reach
/// and the keys add or take one at a time.
#[gpui_kit::test]
fn visual_empty_lines(cx: &mut TestAppContext) {
    let mut visual = VisualMode::new("a\n\n\n\nb\n", cx);
    assert_eq!(visual.keys("down"), "a\n\n|\n\nb\n");
    assert_eq!(visual.keys("down"), "a\n\n\n|\nb\n");
    assert_eq!(visual.keys("down"), "a\n\n\n\n|b\n");
    assert_eq!(visual.keys("up up up"), "|a\n\n\n\nb\n");
    assert_eq!(visual.keys("right right"), "a\n\n|\n\nb\n");
    assert_eq!(visual.keys("right right left"), "a\n\n\n|\nb\n");
    assert_eq!(visual.keys("backspace"), "a\n\n|\nb\n");
    assert_eq!(visual.typed("cd"), "a\n\ncd|\n\nb\n");
    assert_eq!(visual.keys("enter enter"), "a\n\ncd\n\n\n|\nb\n");
    assert_eq!(visual.keys("backspace backspace"), "a\n\ncd|\n\nb\n");
    // A click on a row.
    visual.keys("enter up");
    visual
        .cx
        .update_window(visual.window.into(), |_, window, _| window.refresh())
        .unwrap();
    visual.draw();
    let mut cx = gpui_kit::VisualTestContext::from_window(visual.window.into(), visual.cx);
    let row = cx.debug_bounds("empty-line-7").expect("the row is drawn");
    cx.simulate_click(row.center(), gpui_kit::Modifiers::none());
    cx.run_until_parked();
    assert_eq!(visual.text(), "a\n\ncd\n\n|\nb\n");
    assert_eq!(visual.typed("e"), "a\n\ncd\n\ne|\n\nb\n");
}

/// Code typed from its fence on; then out of it, below.
#[gpui_kit::test]
fn visual_typing_code(cx: &mut TestAppContext) {
    let mut visual = VisualMode::new("", cx);
    visual.typed("```");
    visual.keys("enter");
    assert_eq!(visual.typed("x"), "```\nx|");
    visual.keys("enter");
    assert_eq!(visual.typed("y"), "```\nx\ny|");
    assert_eq!(visual.keys("enter backspace"), "```\nx\ny|");
    visual.keys("enter");
    visual.typed("```");
    assert_eq!(visual.keys("enter"), "```\nx\ny\n```\n|");
    assert_eq!(visual.typed("z"), "```\nx\ny\n```\n\nz|\n");
}

/// The markup the cursor touches is text: the arrows stop in it, the keys
/// change it. Away from it, it is hidden again.
#[gpui_kit::test]
fn visual_shows_the_markup_at_the_cursor(cx: &mut TestAppContext) {
    let mut visual = VisualMode::new("a **b** c\n\n[d](u)\n", cx);
    assert_eq!(visual.keys("right right"), "a |**b** c\n\n[d](u)\n");
    assert_eq!(visual.keys("right"), "a *|*b** c\n\n[d](u)\n");
    assert_eq!(visual.keys("end left left"), "a **b**| c\n\n[d](u)\n");
    // Bold to italic, by hand.
    visual.keys("backspace");
    assert_eq!(
        visual.keys("home right right delete"),
        "a |*b* c\n\n[d](u)\n"
    );
    // A link's url.
    visual.keys("down end");
    assert_eq!(visual.keys("left"), "a *b* c\n\n[d](u|)\n");
    assert_eq!(visual.typed("rl"), "a *b* c\n\n[d](url|)\n");
    // Emptied, a word can be typed again in the same markup.
    let mut visual = VisualMode::new("- **b**\n- c\n", visual.cx);
    visual.keys("end left left");
    assert_eq!(visual.keys("backspace"), "- **|**\n- c\n");
    assert_eq!(visual.typed("x"), "- **x|**\n- c\n");
    assert_eq!(visual.keys("end"), "- **x**|\n- c\n");
    assert_eq!(visual.typed(" y"), "- **x** y|\n- c\n");
}

/// A run of `Backspace` or of `Delete` is undone in one go, and nothing else
/// with it.
#[gpui_kit::test]
fn visual_undoes_deletes_together(cx: &mut TestAppContext) {
    let mut visual = VisualMode::new("abcdef **g** hi\n", cx);
    visual.keys("end backspace backspace backspace");
    assert_eq!(visual.keys("backspace backspace"), "abcdef **g|\n");
    assert_eq!(visual.keys("ctrl-z"), "abcdef **g** hi|\n");
    assert_eq!(visual.keys("ctrl-y"), "abcdef **g|\n");
    assert_eq!(visual.keys("ctrl-z"), "abcdef **g** hi|\n");
    // Typing after, then deleting: three steps.
    visual.keys("backspace backspace");
    visual.typed("xyz");
    assert_eq!(visual.keys("backspace backspace"), "abcdef **g** x|\n");
    assert_eq!(visual.keys("ctrl-z"), "abcdef **g** xyz|\n");
    assert_eq!(visual.keys("ctrl-z"), "abcdef **g** |\n");
    assert_eq!(visual.keys("ctrl-z"), "abcdef **g** hi|\n");
    // Elsewhere, or the other way: another step.
    visual.keys("home delete delete");
    assert_eq!(visual.keys("right backspace backspace"), "|def **g** hi\n");
    assert_eq!(visual.keys("ctrl-z"), "c|def **g** hi\n");
    assert_eq!(visual.keys("ctrl-z"), "|abcdef **g** hi\n");
    // A command after, a word, a paste.
    visual.keys("delete ctrl-shift-]");
    assert_eq!(visual.keys("ctrl-z").replace('|', ""), "bcdef **g** hi\n");
    visual.keys("ctrl-z end backspace ctrl-backspace");
    assert_eq!(visual.keys("ctrl-z").replace('|', ""), "abcdef **g** h\n");
    // Edited in Source after.
    visual.keys("ctrl-z end backspace ctrl-2 end");
    visual.typed("s");
    assert_eq!(visual.keys("ctrl-z").replace('|', ""), "abcdef **g** h\n");
    assert_eq!(visual.keys("ctrl-z").replace('|', ""), "abcdef **g** hi\n");
}

/// Copied and cut as markdown; locked, as plain text.
#[gpui_kit::test]
fn visual_copies_markdown(cx: &mut TestAppContext) {
    let mut visual = VisualMode::new("a **b** c\n\nd\n", cx);
    visual.keys("shift-end ctrl-c down down end");
    assert_eq!(visual.keys("ctrl-v"), "a **b** c\n\nda **b** c|\n");
    // A list, cut and put back.
    let list = "- one *i*\n- two\n\nx\n";
    let mut visual = VisualMode::new(list, visual.cx);
    visual.keys("shift-down shift-end ctrl-x");
    assert_eq!(visual.keys("ctrl-v").replace('|', ""), list);
    let mut visual = VisualMode::new("a **b** c\n", visual.cx);
    visual.keys("ctrl-1 ctrl-a ctrl-c");
    let copied = visual.cx.read_from_clipboard().and_then(|item| item.text());
    assert_eq!(copied.as_deref(), Some("a b c"));
}

/// `Alt+T`, then a key: the table's rows and columns, in Visual and in Source.
#[gpui_kit::test]
fn table_rows_and_columns(cx: &mut TestAppContext) {
    let text = "| a | b |\n| - | - |\n| c | d |\n\nx\n";
    for mode in ["ctrl-3", "ctrl-2"] {
        let mut visual = VisualMode::new(text, cx);
        let head = "| a   | b   |\n| --- | --- |\n";
        visual.keys(mode);
        visual.keys("alt-t down");
        assert_eq!(
            visual.typed("e"),
            format!("{head}| e|    |     |\n| c   | d   |\n\nx\n"),
            "{mode}"
        );
        visual.keys("alt-t backspace");
        assert_eq!(visual.typed("f"), format!("{head}| cf|   | d   |\n\nx\n"));
        visual.keys("backspace alt-t right");
        assert_eq!(
            visual.typed("g"),
            "| a   |     | b   |\n| --- | --- | --- |\n| c   | g|    | d   |\n\nx\n"
        );
        visual.keys("alt-t shift-backspace");
        assert_eq!(visual.text(), format!("{head}| c   | d|   |\n\nx\n"));
        // One undo step each.
        assert!(visual.keys("ctrl-z").contains("g"));
    }
}

/// The `+` next to a table: a row below the one clicked, a column at the
/// right of the one clicked, wherever the cursor was.
#[gpui_kit::test]
fn visual_table_buttons(cx: &mut TestAppContext) {
    /// With the mouse at this part of the table's width and height, clicks
    /// the button, if it is there.
    fn click(visual: &mut VisualMode, at: (f32, f32), button: &'static str) -> bool {
        let redraw = |visual: &mut VisualMode| {
            visual
                .cx
                .update_window(visual.window.into(), |_, window, _| window.refresh())
                .unwrap();
            visual.draw();
        };
        redraw(visual);
        let table = if button.contains("-0-") {
            "table-0"
        } else {
            "table-1"
        };
        let mut cx = gpui_kit::VisualTestContext::from_window(visual.window.into(), visual.cx);
        let table = cx.debug_bounds(table).unwrap();
        let mouse =
            table.origin + gpui_kit::point(table.size.width * at.0, table.size.height * at.1);
        cx.simulate_mouse_move(mouse, None, gpui_kit::Modifiers::none());
        redraw(visual);
        let mut cx = gpui_kit::VisualTestContext::from_window(visual.window.into(), visual.cx);
        let Some(at) = cx.debug_bounds(button) else {
            return false;
        };
        // It stays while the mouse goes to it.
        cx.simulate_mouse_move(at.center(), None, gpui_kit::Modifiers::none());
        redraw(visual);
        let mut cx = gpui_kit::VisualTestContext::from_window(visual.window.into(), visual.cx);
        assert_eq!(cx.debug_bounds(button), Some(at));
        cx.simulate_click(at.center(), gpui_kit::Modifiers::none());
        cx.run_until_parked();
        true
    }
    let text = "x\n\n|     | **b** |\n| --- | ----- |\n| `c` | d     |\n| e   | f     |\n";
    let mut visual = VisualMode::new(text, cx);
    // With something selected, which stays.
    visual.keys("shift-right");
    assert!(click(&mut visual, (0.7, 0.5), "add-row-1-2"));
    let row = text.replace("| e ", "|     |       |\n| e ");
    assert_eq!(visual.typed("n"), row.replace("|     |  ", "| n|    |  "));
    // Two undo steps: the letter, the row.
    assert_eq!(visual.keys("ctrl-z ctrl-z").len(), text.len() + 1);
    // The title row's: the first one of the body.
    assert!(click(&mut visual, (0.7, 0.1), "add-row-1-0"));
    assert!(
        visual
            .typed("n")
            .contains("-- |\n| n|    |       |\n| `c` |")
    );
    visual.keys("ctrl-z ctrl-z");
    // A column after one with no title; after the last one.
    assert!(click(&mut visual, (0.2, 0.9), "add-column-1-0"));
    let new = visual.typed("n");
    assert!(new.contains("|     | n|    | **b** |\n"), "{new:?}");
    visual.keys("ctrl-z ctrl-z");
    assert!(click(&mut visual, (0.9, 0.1), "add-column-1-1"));
    let new = visual.typed("n");
    assert!(new.contains("| **b** | n|    |\n"), "{new:?}");
    // Not when it can't be edited: locked, by either key.
    visual.keys("ctrl-shift-l");
    assert!(!click(&mut visual, (0.7, 0.1), "add-row-1-0"));
    visual.keys("ctrl-shift-l");
    assert!(click(&mut visual, (0.7, 0.1), "add-row-1-0"));
    visual.keys("ctrl-1");
    assert!(!click(&mut visual, (0.7, 0.1), "add-row-1-0"));

    // In an item, in a quote, on the line of a list marker.
    for (first, next, button) in [
        ("- x\n\n  ", "  ", "add-row-1-1"),
        ("> ", "> ", "add-row-0-1"),
        ("- ", "  ", "add-row-1-1"),
    ] {
        let text = format!("{first}| a |\n{next}|---|\n{next}| b |\n");
        let mut visual = VisualMode::new(&text, visual.cx);
        assert!(click(&mut visual, (0.5, 0.8), button), "{text:?}");
        assert_eq!(
            visual.typed("n"),
            format!("{first}| a   |\n{next}| --- |\n{next}| b   |\n{next}| n|    |\n")
        );
    }
}

/// More rows than the other commands look at: all of them change.
#[gpui_kit::test]
fn a_column_in_a_long_table(cx: &mut TestAppContext) {
    let text = "| a |\n| - |\n".to_string() + &"| b |\n".repeat(600);
    let mut visual = VisualMode::new(&text, cx);
    let text = visual.keys("alt-t right");
    let cells = |line: &str| line.matches('|').count();
    // The cursor is a `|` too, in the first line.
    assert_eq!(text.lines().map(cells).max(), Some(4));
    assert!(text.lines().skip(1).all(|line| cells(line) == 3));
    assert_eq!(text.lines().count(), 602);
}

/// With the cursor in a cell that its row does not have, the commands act on
/// that row, not on the next one.
#[gpui_kit::test]
fn visual_table_commands_in_a_missing_cell(cx: &mut TestAppContext) {
    let text = "|a|b|\n|-|-|\n|1|\n|3|4|\n";
    let head = "| a   | b   |\n| --- | --- |\n";
    for (key, expected) in [
        ("alt-t backspace", format!("{head}| 3   | 4|   |\n")),
        ("tab", format!("{head}| 1   |     |\n| 3|   | 4   |\n")),
        (
            "alt-shift-f",
            format!("{head}| 1   | |    |\n| 3   | 4   |\n"),
        ),
    ] {
        let mut visual = VisualMode::new(text, cx);
        visual.keys("down right right");
        assert_eq!(visual.keys(key), expected, "{key}");
    }
}

/// Before a cell's markup is in that cell, not at the end of the one before.
#[gpui_kit::test]
fn visual_types_before_the_markup_of_a_cell(cx: &mut TestAppContext) {
    let mut visual = VisualMode::new("| a | `d` |\n|---|---|\n", cx);
    // The cursor is a `|` too: here, before the backtick.
    assert_eq!(visual.keys("end right"), "| a | |`d` |\n|---|---|\n");
    assert_eq!(visual.keys("right left"), "| a | |`d` |\n|---|---|\n");
    assert_eq!(visual.typed("x"), "| a | x|`d` |\n|---|---|\n");
}

#[gpui_kit::test]
fn visual_shows_heading_marks_and_fences(cx: &mut TestAppContext) {
    let mut visual = VisualMode::new("## a\n\n```\nx\n```\n", cx);
    // `##` to `###`.
    assert_eq!(visual.keys("home"), "|## a\n\n```\nx\n```\n");
    assert_eq!(visual.typed("#"), "#|## a\n\n```\nx\n```\n");
    // Into the code, then up to its fence, for its language.
    visual.keys("down up end");
    let text = visual.keys("down home up end");
    assert_eq!(text, "### a\n\n```|\nx\n```\n");
    assert_eq!(visual.typed("rs"), "### a\n\n```rs|\nx\n```\n");
}

/// Keys faster than frames: each acts on the text the one before left.
#[gpui_kit::test]
fn visual_keys_between_two_frames(cx: &mut TestAppContext) {
    let mut visual = VisualMode::new("- one\n- two\n", cx);
    visual.keys("end shift-left");
    visual
        .cx
        .update_window(visual.window.into(), |_, window, cx| window.input("x", cx))
        .unwrap();
    visual.cx.run_until_parked();
    visual
        .cx
        .update_window(visual.window.into(), |_, window, cx| window.input("y", cx))
        .unwrap();
    visual.cx.run_until_parked();
    assert_eq!(visual.text(), "- onxy|\n- two\n");
    for key in ["backspace", "left", "backspace"] {
        visual
            .cx
            .update_window(visual.window.into(), |_, window, cx| window.press(key, cx))
            .unwrap();
        visual.cx.run_until_parked();
    }
    assert_eq!(visual.text(), "- o|x\n- two\n");
}

/// An input method's text, first marked then final, replaces the selection
/// once.
impl VisualMode<'_> {
    fn main(&mut self) -> gpui_kit::Entity<main_area::MainArea> {
        main_area(self.window, self.cx)
    }

    /// What an input method does: `text` being composed, or `done`.
    fn compose(&mut self, text: &str, done: bool) {
        use gpui_kit::InputHandler as _;
        let main = self.main();
        self.cx
            .update_window(self.window.into(), |_, window, cx| {
                let input = main.update(cx, |main, cx| main.visual_input(Default::default(), cx));
                let mut input = input.expect("Visual takes text");
                assert!(input.bounds_for_range(0..0, window, cx).is_some());
                match done {
                    false => input.replace_and_mark_text_in_range(None, text, None, window, cx),
                    true => input.replace_text_in_range(None, text, window, cx),
                }
            })
            .unwrap();
        self.draw();
    }

    fn view(&mut self) -> gpui_kit::Entity<main_area::markdown_view::MarkdownView> {
        let main = self.main();
        main.read_with(self.cx, |m, _| m.shown_view().expect("Visual is shown"))
    }

    /// The text drawn, all of it.
    fn drawn(&mut self) -> String {
        self.view().update(self.cx, |view, _| {
            let parsed = view.drawn();
            parsed.text_between(Default::default(), parsed.end_pos())
        })
    }

    /// `count` clicks at `x` px from the cursor drawn.
    fn clicks(&mut self, x: f32, count: usize, shift: bool) -> String {
        use gpui_kit::{Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, point, px};
        let bounds = self.view().read_with(self.cx, |v, _| v.cursor_bounds());
        let position = bounds.expect("a cursor").center() + point(px(x), px(0.));
        let modifiers = match shift {
            true => Modifiers::shift(),
            false => Modifiers::none(),
        };
        for click_count in 1..=count {
            let mut cx = gpui_kit::VisualTestContext::from_window(self.window.into(), self.cx);
            cx.simulate_event(MouseDownEvent {
                position,
                click_count,
                modifiers,
                button: MouseButton::Left,
                ..Default::default()
            });
            cx.simulate_event(MouseUpEvent {
                position,
                click_count,
                modifiers,
                button: MouseButton::Left,
            });
            self.draw();
        }
        let view = self.view();
        view.read_with(self.cx, |v, _| v.selected_text())
            .unwrap_or_default()
    }
}

#[gpui_kit::test]
fn visual_input_method(cx: &mut TestAppContext) {
    let mut visual = VisualMode::new("- one\n", cx);
    visual.keys("end shift-left");
    for (text, last) in [("k", false), ("ka", false), ("か", true)] {
        visual.compose(text, last);
        assert_eq!(visual.drawn(), format!("on{text}"), "drawn while composed");
        let view = visual.view();
        let composed = view.read_with(visual.cx, |v, _| v.composed());
        assert_eq!(composed, (!last).then(|| 4..4 + text.len()), "underlined");
    }
    let editor = visual
        .main()
        .read_with(visual.cx, |m, _| m.active_editor().unwrap().clone());
    assert!(!editor.read_with(visual.cx, |e, _| e.is_composing()));
    assert_eq!(visual.text(), "- onか|\n");
    // Given up: nothing is left of it.
    visual.compose("k", false);
    visual.compose("", false);
    assert_eq!(visual.text(), "- onか|\n");
    assert_eq!(visual.drawn(), "onか");
    assert_eq!(visual.typed("x"), "- onかx|\n");
    assert_eq!(visual.drawn(), "onかx");
}

/// A dead key (`^`, then `e`) far down: the view stays there.
#[gpui_kit::test]
fn visual_composing_does_not_scroll(cx: &mut TestAppContext) {
    let mut visual = VisualMode::new(&"text\n\n".repeat(300), cx);
    visual.keys("ctrl-end left");
    visual.draw();
    let bounds = |visual: &mut VisualMode| {
        let view = visual.view();
        let offset = view.read_with(visual.cx, |v, _| v.current_offset());
        (
            offset,
            view.read_with(visual.cx, |v, _| v.cursor_bounds().map(|b| b.top())),
        )
    };
    let before = bounds(&mut visual);
    assert!(before.0 > Some(500));
    visual.compose("^", false);
    assert_eq!(bounds(&mut visual), before);
    visual.compose("ê", true);
    assert_eq!(bounds(&mut visual), before);
    assert!(visual.text().contains("ê|"));
}

/// Selected, then the cursor moved from elsewhere: the selection is not
/// what the next key replaces.
#[gpui_kit::test]
fn visual_forgets_an_old_selection(cx: &mut TestAppContext) {
    let mut visual = VisualMode::new("one two\n", cx);
    visual.keys("ctrl-shift-right ctrl-2 end ctrl-3");
    assert_eq!(visual.typed("x"), "one twox|\n");
    visual.keys("home ctrl-shift-right");
    let (main, window) = (visual.main(), visual.window);
    visual
        .cx
        .update_window(window.into(), |_, window, cx| {
            main.update(cx, |m, cx| m.reveal(4, window, cx))
        })
        .unwrap();
    visual.draw();
    assert_eq!(visual.typed("y"), "one y|twox\n");
    // Selected when locked.
    visual.keys("ctrl-1 ctrl-a ctrl-3");
    assert_eq!(visual.typed("z"), "one yz|twox\n");
}

#[gpui_kit::test]
fn visual_shift_click_selects(cx: &mut TestAppContext) {
    // `Shift`: from the cursor, also right after an edit.
    let mut visual = VisualMode::new("one two three\n", cx);
    visual.typed("x");
    assert_eq!(visual.clicks(900., 1, true), "one two three");
}

#[gpui_kit::test]
fn visual_double_click_where_markup_shows(cx: &mut TestAppContext) {
    let mut visual = VisualMode::new("one **bold** two\n", cx);
    visual.keys("end");
    // On `bold`, whose `**` the first click shows.
    let words: Vec<String> = (-100..-20)
        .step_by(4)
        .map(|x| {
            visual.keys("end");
            visual.clicks(x as f32, 2, false)
        })
        .collect();
    assert!(words.contains(&"bold".to_string()), "{words:?}");
    assert!(!words.iter().any(|w| w.contains('*')), "{words:?}");
}

#[gpui_kit::test]
fn visual_select_all_goes_on(cx: &mut TestAppContext) {
    let mut visual = VisualMode::new("one\n\ntwo\n", cx);
    visual.keys("ctrl-a shift-left delete");
    assert_eq!(visual.text(), "|o\n");
}

/// One undo step.
#[gpui_kit::test]
fn visual_enter_over_a_selection(cx: &mut TestAppContext) {
    for (text, after) in [("one two\n", "\n|two\n"), ("- one two\n", "- \n- |two\n")] {
        let mut visual = VisualMode::new(text, &mut *cx);
        visual.keys("home ctrl-shift-right");
        let entered = visual.keys("enter");
        assert_eq!(
            entered.replace('|', "").lines().count(),
            after.lines().count()
        );
        assert_eq!(visual.keys("ctrl-z").replace('|', ""), text);
        assert_eq!(visual.keys("ctrl-y"), entered);
    }
}

/// `Ctrl+Z`, then another tab or mode before the next frame: the undo does
/// not wait to be done there.
#[gpui_kit::test]
fn visual_undo_does_not_wait(cx: &mut TestAppContext) {
    let mut visual = VisualMode::new("one\n", cx);
    visual.typed("x");
    let window = visual.window;
    visual
        .cx
        .update_window(window.into(), |_, window, cx| {
            window.press("ctrl-z", cx);
            window.press("ctrl-2", cx);
        })
        .unwrap();
    visual.draw();
    assert_eq!(visual.keys("ctrl-3"), "x|one\n");
}

/// The lock holds when saving with `"fix_on_save"`.
#[gpui_kit::test]
fn visual_lock_and_fix_on_save(cx: &mut TestAppContext) {
    let mut visual = VisualMode::new("# Title\nSome text   \n", cx);
    visual
        .cx
        .update(|cx| cx.global_mut::<Settings>().lint.fix_on_save = true);
    visual.typed("x");
    visual.keys("ctrl-shift-l");
    let text = visual.text();
    assert_eq!(visual.keys("ctrl-s"), text);
    let saved = std::fs::read_to_string(&visual._file.0).unwrap();
    assert_eq!(saved, text.replace('|', ""), "saved all the same");
}

/// Typed right after the lock: the input is still that of the last frame.
#[gpui_kit::test]
fn visual_lock_before_a_frame(cx: &mut TestAppContext) {
    use gpui_kit::InputHandler as _;
    let mut visual = VisualMode::new("one\n", cx);
    let (main, window) = (visual.main(), visual.window);
    visual
        .cx
        .update_window(window.into(), |_, window, cx| {
            let input = main.update(cx, |main, cx| main.visual_input(Default::default(), cx));
            let mut input = input.expect("Visual takes text");
            main.update(cx, |main, cx| main.toggle_lock(window, cx));
            input.replace_text_in_range(None, "y", window, cx);
            input.replace_and_mark_text_in_range(None, "z", None, window, cx);
        })
        .unwrap();
    visual.draw();
    assert_eq!(visual.text(), "|one\n");
}

/// The lint that "fix all" waits for ends after the lock.
#[gpui_kit::test]
fn visual_lock_while_fixing(cx: &mut TestAppContext) {
    let mut visual = VisualMode::new("# Title\nSome text   \n", cx);
    let window = visual.window;
    for key in ["x", "alt-shift-l", "ctrl-shift-l"] {
        visual
            .cx
            .update_window(window.into(), |_, window, cx| match key {
                "x" => window.input(key, cx),
                _ => window.press(key, cx),
            })
            .unwrap();
    }
    visual.draw();
    assert_eq!(visual.text(), "x|# Title\nSome text   \n");
}

/// What Source selects is not what Visual's typing replaces.
#[gpui_kit::test]
fn visual_ignores_the_selection_of_source(cx: &mut TestAppContext) {
    let mut visual = VisualMode::new("one two\n", cx);
    visual.keys("ctrl-2 ctrl-a ctrl-3");
    let text = visual.typed("x").replace('|', "");
    assert!(text.contains("one two"), "{text:?}");
}

/// Behind an open palette or locked, nothing is typed.
#[gpui_kit::test]
fn locked_takes_no_text(cx: &mut TestAppContext) {
    let mut visual = VisualMode::new("one\n", cx);
    visual.keys("ctrl-1");
    visual.keys("backspace delete enter ctrl-z");
    assert_eq!(visual.typed("x"), "|one\n");
}

/// Locked, Visual takes no edit, by any way; unlocked, it goes on where it was.
#[gpui_kit::test]
fn visual_lock(cx: &mut TestAppContext) {
    let mut visual = VisualMode::new("one **b**\n\n| a |\n|---|\n", cx);
    visual.keys("end left left backspace");
    let text = visual.text();
    visual.keys("ctrl-shift-l");
    visual.keys("backspace delete enter tab ctrl-z ctrl-y ctrl-x ctrl-v ctrl-b alt-t down");
    visual.keys("alt-shift-f alt-shift-l ctrl-shift-] right");
    assert_eq!(visual.typed("x"), text);
    // Of Visual mode only: the lock stays, Source is edited.
    visual.keys("ctrl-2 ctrl-shift-l");
    let edited = visual.typed("y");
    assert_ne!(edited, text);
    visual.keys("ctrl-shift-v");
    assert_eq!(visual.typed("x"), edited);
    visual.keys("ctrl-shift-l");
    assert_ne!(visual.typed("x"), edited);
    // Typed at one place, in Source then here: one step.
    assert_eq!(
        visual.keys("ctrl-z").replace('|', ""),
        text.replace('|', "")
    );
    // The edit from before the lock.
    let first = visual.keys("ctrl-z").replace('|', "");
    assert_eq!(first, "one **b**\n\n a \n---\n");
}

/// A place that was a heading's when the outline was last made: only the
/// outline means that heading.
#[cfg(feature = "outline")]
#[gpui_kit::test]
fn a_match_is_not_taken_for_an_old_heading(cx: &mut TestAppContext) {
    let mut visual = VisualMode::new("a\n\n# B\n\nend\n", cx);
    visual.typed("some words ");
    let (main, window) = (visual.main(), visual.window);
    let mut go = |heading: bool| {
        visual
            .cx
            .update_window(window.into(), |_, window, cx| {
                main.update(cx, |m, cx| match heading {
                    true => m.reveal_heading(3, window, cx),
                    false => m.reveal(3, window, cx),
                })
            })
            .unwrap();
        visual.text()
    };
    assert_eq!(go(false), "som|e words a\n\n# B\n\nend\n");
    assert_eq!(go(true), "some words a\n\n|# B\n\nend\n");
}

/// A rule and an image without a caption: the cursor goes in, their markup
/// shows there and is edited like a text.
#[gpui_kit::test]
fn visual_edits_rules_and_images(cx: &mut TestAppContext) {
    let text = "a\n\n---\n\n![](x.png)\n\nb\n";
    let mut visual = VisualMode::new(text, cx);
    assert_eq!(visual.keys("end right"), text.replace("---", "|---"));
    assert_eq!(visual.keys("end"), text.replace("---", "---|"));
    assert_eq!(visual.keys("right"), text.replace("![]", "|![]"));
    assert_eq!(visual.keys("left"), text.replace("---", "---|"));
    assert_eq!(visual.keys("down down"), text.replace("b\n", "b|\n"));
    // `Backspace` after one goes into it, then deletes.
    let image = text.replace(".png)", ".png)|");
    assert_eq!(visual.keys("home backspace"), image);
    assert_eq!(
        visual.keys("left backspace"),
        text.replace(".png)", ".pn|)"),
        "the url is a text"
    );
    visual.keys("up home");
    assert_eq!(visual.typed("x"), "a\n\nx|---\n\n![](x.pn)\n\nb\n");
}

/// An alert's title: the cursor goes in, its markup shows there; `Enter`
/// goes on in the alert.
#[gpui_kit::test]
fn visual_edits_alerts(cx: &mut TestAppContext) {
    let text = "a\n\n> [!TIP]\n> b\n";
    let mut visual = VisualMode::new(text, cx);
    assert_eq!(visual.keys("end right"), text.replace("[!", "|[!"));
    assert_eq!(visual.keys("end"), text.replace("TIP]", "TIP]|"));
    assert_eq!(visual.keys("right"), text.replace("b", "|b"));
    assert_eq!(visual.keys("left"), text.replace("TIP]", "TIP]|"));
    // Another kind.
    visual.keys("left backspace backspace backspace");
    let note = text.replace("TIP", "NOTE");
    assert_eq!(visual.typed("NOTE"), note.replace("NOTE", "NOTE|"));
    visual.keys("end enter");
    assert_eq!(visual.typed("x"), note.replace("> b", "> x|\n>\n> b"));
}

/// The same, all typed.
#[gpui_kit::test]
fn visual_types_an_alert(cx: &mut TestAppContext) {
    let mut visual = VisualMode::new("", cx);
    visual.typed("> [!NOTE]");
    visual.keys("enter");
    assert_eq!(visual.typed("hi"), "> [!NOTE]\n> hi|\n");
}

/// A comment and a link definition are drawn while the cursor is in them;
/// the arrows go through, `Backspace` after one goes into it.
#[gpui_kit::test]
fn visual_edits_comments_and_definitions(cx: &mut TestAppContext) {
    let text = "a\n\n<!-- c -->\n\n[r]: u\n[s]: v\n\nb\n";
    let mut visual = VisualMode::new(text, cx);
    assert_eq!(visual.keys("end right"), text.replace("<!--", "|<!--"));
    assert_eq!(visual.keys("end"), text.replace("-->", "-->|"));
    assert_eq!(visual.keys("right right"), text.replace("[r]", "[|r]"));
    assert_eq!(visual.keys("down"), text.replace("[s]", "|[s]"));
    assert_eq!(visual.keys("down end"), text.replace("b\n", "b|\n"));
    assert_eq!(visual.keys("up"), text.replace("v\n", "v|\n"));
    assert_eq!(visual.keys("up up"), text.replace("-->", "-->|"));
    assert_eq!(visual.keys("up"), text.replace("a\n", "a|\n"));
    assert_eq!(
        visual.keys("down down down down home"),
        text.replace("b\n", "|b\n")
    );
    assert_eq!(visual.keys("backspace"), text.replace("v\n", "v|\n"));
    visual.keys("backspace");
    assert_eq!(visual.typed("w"), text.replace("v\n", "w|\n"));
    assert_eq!(
        visual.keys("ctrl-home right right right"),
        text.replace("v\n", "w\n").replace("<!--", "<|!--")
    );
}

/// A selection with the keys goes over them, and they stay.
#[gpui_kit::test]
fn visual_selects_over_a_comment(cx: &mut TestAppContext) {
    for select in ["end shift-right", "end shift-down shift-home"] {
        let mut visual = VisualMode::new("a\n\n<!-- c -->\n\n[r]: u\n\nbc\n", cx);
        visual.keys(select);
        let left = visual.keys("shift-right backspace").replace('|', "");
        assert_eq!(left, "a\n\n<!-- c -->\n\n[r]: u\n\nc\n", "{select}");
    }
}

/// Typed letter by letter, both stay under the cursor.
#[gpui_kit::test]
fn visual_types_a_comment_and_a_definition(cx: &mut TestAppContext) {
    let mut visual = VisualMode::new("a\n", cx);
    visual.keys("end enter");
    visual.typed("<!-- b");
    visual.keys("enter");
    visual.typed("c -->");
    visual.keys("enter");
    visual.typed("[r]: u");
    let text = visual.keys("enter");
    assert_eq!(
        text.trim_end().trim_end_matches('|').trim_end(),
        "a\n\n<!-- b\nc -->\n\n[r]: u"
    );
    assert_eq!(
        visual.typed("d").trim_end(),
        "a\n\n<!-- b\nc -->\n\n[r]: u\n\nd|"
    );
}

/// Selected with the keys, a rule goes whole; in one undo step.
#[gpui_kit::test]
fn visual_deletes_a_selected_rule(cx: &mut TestAppContext) {
    let mut visual = VisualMode::new("a\n\n---\n\nb\n", cx);
    visual.keys("end shift-right");
    let left = visual.keys("backspace").replace('|', "");
    assert!(!left.contains('-'), "{left:?}");
    assert!(left.starts_with("a\n") && left.ends_with("\nb\n"));
    assert_eq!(visual.keys("ctrl-z").replace('|', ""), "a\n\n---\n\nb\n");
}

/// Typed, a rule is one from its third dash; the cursor stays in it, and
/// `Enter` goes on below.
#[gpui_kit::test]
fn visual_types_a_rule(cx: &mut TestAppContext) {
    let mut visual = VisualMode::new("a\n", cx);
    visual.keys("end enter");
    visual.typed("---");
    visual.keys("enter");
    let text = visual.typed("b");
    assert_eq!(text.trim_end(), "a\n\n---\n\nb|");
}

/// `Ctrl+S` right after `Ctrl+Z`, before the undo is done: what is saved is
/// the text after it. Saved too if another mode comes first.
#[gpui_kit::test]
fn visual_saves_after_the_undo(cx: &mut TestAppContext) {
    let mut visual = VisualMode::new("one\n", cx);
    for (keys, saved) in [
        (&["ctrl-z", "ctrl-s"][..], "one\n"),
        (&["ctrl-z", "ctrl-s", "ctrl-2"], "xone\n"),
    ] {
        visual.keys("ctrl-home");
        visual.typed("x");
        let window = visual.window;
        visual
            .cx
            .update_window(window.into(), |_, window, cx| {
                keys.iter().for_each(|key| window.press(key, cx))
            })
            .unwrap();
        visual.draw();
        assert_eq!(std::fs::read_to_string(&visual._file.0).unwrap(), saved);
        assert_eq!(visual.text().replace('|', ""), saved);
    }
}

/// From the end, where nothing above was drawn yet: one screen up and no
/// more, and back.
#[gpui_kit::test]
fn a_page_up_from_the_end(cx: &mut TestAppContext) {
    use super::session::{keys, window};
    let file = TempFile::named("a.md", &"para\n\n".repeat(400));
    let window = window(cx, &file, true);
    let top = |cx: &mut TestAppContext| {
        main_area(window, cx).read_with(cx, |m, cx| m.session(cx).0[0].top)
    };
    for mode in ["ctrl-1", "ctrl-3"] {
        keys(window, cx, mode);
        keys(window, cx, "ctrl-end");
        let end = top(cx);
        let screen = 800 - end;
        keys(window, cx, "pageup");
        let up = end - top(cx);
        assert!(
            (screen / 2..=screen).contains(&up),
            "{mode}: {up} of {screen}"
        );
        keys(window, cx, "pageup");
        let up = end - top(cx);
        assert!((screen..=2 * screen).contains(&up), "{mode}: {up}, twice");
        keys(window, cx, "pagedown pagedown");
        assert!(top(cx).abs_diff(end) <= 4, "{mode}: {} {end}", top(cx));
    }
}

/// On a tall window a page up takes several frames: a page down before the
/// last one starts from there, and two in a row go up two pages.
#[gpui_kit::test]
fn pages_faster_than_frames(cx: &mut TestAppContext) {
    use super::session::{draw, keys, window};
    let file = TempFile::named("a.md", &"para\n\n".repeat(400));
    let window = window(cx, &file, true);
    let visual = gpui_kit::VisualTestContext::from_window(window.into(), cx);
    visual.simulate_resize(gpui_kit::size(gpui_kit::px(1200.), gpui_kit::px(1800.)));
    let top = |cx: &mut TestAppContext| {
        main_area(window, cx).read_with(cx, |m, cx| m.session(cx).0[0].top)
    };
    let at_once = |cx: &mut TestAppContext, up_twice: bool| {
        keys(window, cx, "ctrl-1 ctrl-end");
        let end = top(cx);
        cx.update_window(window.into(), |_, window, cx| {
            // The app does not know the view's crate.
            for name in ["PageUp", if up_twice { "PageUp" } else { "PageDown" }] {
                let action = cx.build_action(&format!("markdown_view::{name}"), None);
                window.dispatch_action(action.unwrap(), cx);
            }
        })
        .unwrap();
        for _ in 0..5 {
            draw(window, cx);
        }
        end - top(cx)
    };
    keys(window, cx, "ctrl-1 ctrl-end");
    let end = top(cx);
    keys(window, cx, "pageup");
    let page = end - top(cx);
    let twice = at_once(cx, true);
    assert!(twice > page * 3 / 2, "{twice}, a page is {page}");
    let back = at_once(cx, false);
    assert!(back <= page / 4, "{back}, a page is {page}");
}

/// A file opens locked; switching modes keeps the lock, `Ctrl+3` opens it.
#[gpui_kit::test]
fn a_file_opens_locked(cx: &mut TestAppContext) {
    let mut visual = VisualMode::new("one\n", cx);
    let file = TempFile::named("b.md", "two\n");
    let (main, window) = (visual.main(), visual.window);
    visual
        .cx
        .update_window(window.into(), |_, window, cx| {
            main.update(cx, |m, cx| m.open(file.0.clone(), window, cx))
        })
        .unwrap();
    visual.draw();
    assert_eq!(visual.typed("x"), "|two\n");
    visual.keys("ctrl-shift-v");
    assert_eq!(visual.typed("x"), "x|two\n");
    visual.keys("ctrl-shift-v");
    assert_eq!(visual.typed("y"), "x|two\n");
    visual.keys("ctrl-3");
    assert_eq!(visual.typed("y"), "xy|two\n");
}

/// Front matter is drawn as rows; the keys reach its source, and edit it.
#[gpui_kit::test]
fn visual_front_matter(cx: &mut TestAppContext) {
    let text = "---\ntitle: My note\ntags: [one, two]\n---\n\nafter\n";
    let mut visual = VisualMode::new(text, cx);
    visual.keys("ctrl-end");
    let written = visual.keys("up up up");
    let at = written.find('|').unwrap();
    assert!(at < written.find("\n\nafter").unwrap() + 1, "{written}");
    visual.keys("ctrl-home down down");
    visual.keys("end left");
    assert_eq!(
        visual.typed(", x"),
        "---\ntitle: My note\ntags: [one, two, x|]\n---\n\nafter\n"
    );
    visual.keys("up home");
    assert_eq!(
        visual.typed("a: 1\n"),
        "---\na: 1\n|title: My note\ntags: [one, two, x]\n---\n\nafter\n"
    );
    // All of it, over the rows.
    visual.keys("ctrl-a");
    assert_eq!(visual.typed("z"), "z|");
}

/// Tags are added and removed in the rows: the cursor stays in the text.
#[gpui_kit::test]
fn visual_front_matter_lists(cx: &mut TestAppContext) {
    let text = "---\ntitle: T\ntags: [one, two]\naliases:\n---\n\nafter\n";
    let mut visual = VisualMode::new(text, cx);
    visual.keys("ctrl-end");
    visual.activate();
    let front = |text: String| {
        assert!(text.ends_with("---\n\nafter|\n"), "{text}");
        text.split("\n---").next().unwrap()["---\ntitle: T\n".len()..].to_string()
    };
    // Cells: title, T, tags, one, two, aliases.
    assert_eq!(
        front(visual.click("remove-item-3")),
        "tags: [two]\naliases:"
    );
    visual.click("add-item-tags");
    // `Enter` adds, and waits for another; the page's keys do nothing.
    visual.typed("a b");
    assert_eq!(
        front(visual.keys("ctrl-b left backspace")),
        "tags: [two]\naliases:"
    );
    assert_eq!(front(visual.keys("enter")), "tags: [two, ab]\naliases:");
    visual.typed("c");
    assert_eq!(front(visual.keys("enter")), "tags: [two, ab, c]\naliases:");
    // Left by a click on another one: added too.
    visual.typed("d");
    visual.click("add-item-aliases");
    visual.typed("x");
    visual.keys("escape");
    assert_eq!(front(visual.text()), "tags: [two, ab, c, d]\naliases:");
    // The keys are the page's again, and each item an undo step.
    assert_eq!(visual.typed("!").matches("after!|").count(), 1);
    visual.keys("ctrl-z");
    let undone = visual.keys("ctrl-z").replace('|', "");
    assert!(undone.contains("tags: [two, ab, c]\n"), "{undone}");
}

/// One-line values are edited in their row, `true` and `false` by a click.
#[gpui_kit::test]
fn visual_front_matter_values(cx: &mut TestAppContext) {
    let text = "---\ntitle: My note # c\ndraft: true\nsub:\n---\n\nafter\n";
    let mut visual = VisualMode::new(text, cx);
    visual.keys("ctrl-end");
    visual.activate();
    let front = |text: String| {
        assert!(text.ends_with("---\n\nafter|\n"), "{text}");
        text.split("\n---").next().unwrap()["---\n".len()..].to_string()
    };
    visual.click("value-title");
    visual.keys("end");
    visual.typed(": 2");
    // `Escape` leaves it as it was.
    assert_eq!(
        front(visual.keys("escape")),
        "title: My note # c\ndraft: true\nsub:"
    );
    visual.click("value-title");
    visual.keys("end");
    visual.typed(": 2");
    let titled = "title: \"My note: 2\" # c\n";
    assert_eq!(
        front(visual.keys("enter")),
        format!("{titled}draft: true\nsub:")
    );
    assert_eq!(
        front(visual.click("check-draft")),
        format!("{titled}draft: false\nsub:")
    );
    // Empty, and left by a click on another.
    visual.click("value-sub");
    visual.typed("3");
    assert_eq!(
        front(visual.click("value-title")),
        format!("{titled}draft: false\nsub: 3")
    );
    visual.keys("escape");
    // One undo step each; the keys are the page's again.
    for left in ["draft: false\nsub:", "draft: true\nsub:"] {
        let undone = visual.keys("ctrl-z").replace('|', "");
        assert!(undone.contains(&format!("{titled}{left}\n")), "{undone}");
    }
    let undone = visual.keys("ctrl-z").replace('|', "");
    assert_eq!(undone, text);
}

/// Saved with the field open: what is typed is in the file, and only once.
#[gpui_kit::test]
fn visual_front_matter_value_saved(cx: &mut TestAppContext) {
    let mut visual = VisualMode::new("---\ntitle: a\n---\n\nx\n", cx);
    visual.activate();
    visual.click("value-title");
    visual.keys("end");
    visual.typed("b");
    visual.keys("ctrl-s");
    let saved = std::fs::read_to_string(&visual._file.0).unwrap();
    assert_eq!(saved, "---\ntitle: ab\n---\n\nx\n");
    visual.typed("c");
    let text = visual.keys("enter").replace('|', "");
    assert_eq!(text, "---\ntitle: abc\n---\n\nx\n");
}

/// What is typed goes to its file, even left by going to another one; locked,
/// there is nothing to click.
#[gpui_kit::test]
fn visual_front_matter_list_of_another_tab(cx: &mut TestAppContext) {
    let mut visual = VisualMode::new("---\ntags: [a]\n---\n\nx\n", cx);
    visual.activate();
    visual.click("add-item-tags");
    visual.typed("b");
    let other = TempFile::new("---\ntags: [z]\n---\n");
    open_file(visual.window, visual.cx, &other.0);
    visual.draw();
    visual.draw();
    let open = visual.main().read_with(visual.cx, |m, cx| m.open_texts(cx));
    let texts: Vec<_> = open.iter().map(|(_, text)| text.to_string()).collect();
    assert_eq!(
        texts,
        ["---\ntags: [a, b]\n---\n\nx\n", "---\ntags: [z]\n---\n"]
    );
}

/// Typed in the field and not added with `Enter`: not lost, whatever comes
/// next.
#[gpui_kit::test]
fn visual_front_matter_typed_then_left(cx: &mut TestAppContext) {
    let text = "---\ntags: [a]\n---\n\nx\n";
    let added = "---\ntags: [a, b]\n---\n\nx\n";
    for keys in ["ctrl-s", "ctrl-1", "ctrl-2", "ctrl-w"] {
        let mut visual = VisualMode::new(text, cx);
        visual.activate();
        visual.click("add-item-tags");
        visual.typed("b");
        assert_eq!(visual.keys(keys).replace('|', ""), added, "{keys}");
        match keys {
            "ctrl-s" => {
                let saved = std::fs::read_to_string(&visual._file.0).unwrap();
                assert_eq!(saved, added);
                // Still open, for another.
                visual.typed("c");
                let text = visual.keys("enter").replace('|', "");
                assert!(text.contains("[a, b, c]"), "{text}");
            }
            "ctrl-w" => {
                assert!(visual.cx.has_pending_prompt(), "not closed without asking");
                visual.cx.simulate_prompt_answer("Cancel");
                visual.draw();
            }
            _ => {}
        }
    }
}

/// Its right-click menu pastes in it.
#[gpui_kit::test]
#[cfg_attr(not(target_os = "linux"), ignore = "the system draws this menu")]
fn visual_front_matter_field_menu(cx: &mut TestAppContext) {
    let mut visual = VisualMode::new("---\ntags: [a]\n---\n\nx\n", cx);
    visual.activate();
    visual.click("add-item-tags");
    visual.typed("b");
    let mut window = gpui_kit::VisualTestContext::from_window(visual.window.into(), visual.cx);
    let at = window.debug_bounds("new-item").unwrap().center();
    let (right, none) = (gpui_kit::MouseButton::Right, gpui_kit::Modifiers::none());
    window.simulate_mouse_down(at, right, none);
    window.simulate_mouse_up(at, right, none);
    visual.draw();
    // Nothing chosen.
    visual.keys("escape");
    visual.typed("c");
    let text = visual.keys("enter");
    assert!(text.contains("[a, bc]"), "{text}");
}

/// Scrolled out of view, the field keeps what is typed.
#[gpui_kit::test]
fn visual_front_matter_field_scrolled_away(cx: &mut TestAppContext) {
    let text = format!("---\ntags: [a]\n---\n{}", "\npara\n".repeat(300));
    let mut visual = VisualMode::new(&text, cx);
    visual.activate();
    visual.click("add-item-tags");
    visual.typed("b");
    let view = visual
        .main()
        .read_with(visual.cx, |m, _| m.shown_view().unwrap());
    let scroll = |visual: &mut VisualMode, to: usize| {
        view.update(visual.cx, |v, cx| {
            v.scroll_to_offset(to);
            cx.notify();
        });
        visual.draw();
        visual.draw();
    };
    scroll(&mut visual, text.len() - 2);
    assert!(visual.text().contains("[a]"));
    scroll(&mut visual, 0);
    let text = visual.keys("enter");
    assert!(text.contains("[a, b]"), "{text}");
}

/// Values of the folder's other files are offered under an open field, most
/// used first.
#[gpui_kit::test]
fn visual_front_matter_suggestions(cx: &mut TestAppContext) {
    let text = "---\ntags: [rust]\nstatus: draft\ntitle: T\n---\n\nx\n";
    let mut visual = VisualMode::new(text, cx);
    let folder = visual._file.0.parent().unwrap().to_path_buf();
    for (name, front) in [
        (
            "1.md",
            "tags: [rust, gpui, old-gpui]\nstatus: done\ntitle: U",
        ),
        ("2.md", "tags: [gpui, \"#parser\"]\nstatus: done\ntitle: V"),
        ("3.md", "tags: [gpui, parser]\nstatus: alone\ntitle: W"),
    ] {
        std::fs::write(folder.join(name), format!("---\n{front}\n---\n")).unwrap();
    }
    visual.activate();
    let front = |text: String| {
        let text = text.replace('|', "");
        text.split("\ntitle").next().unwrap()["---\n".len()..].to_string()
    };
    let shown = |visual: &mut VisualMode| {
        let mut cx = gpui_kit::VisualTestContext::from_window(visual.window.into(), visual.cx);
        let rows = [
            "suggestion-0",
            "suggestion-1",
            "suggestion-2",
            "suggestion-3",
        ];
        rows.iter()
            .filter(|row| cx.debug_bounds(row).is_some())
            .count()
    };

    // Shown at once, without the tag that is there: gpui, parser, old-gpui.
    visual.click("add-item-tags");
    visual.draw();
    assert_eq!(shown(&mut visual), 3);
    visual.keys("down down");
    assert_eq!(
        front(visual.keys("enter")),
        "tags: [rust, parser]\nstatus: draft"
    );
    // Nothing chosen: what is typed, as it is.
    visual.typed("GP");
    assert_eq!(shown(&mut visual), 2);
    assert_eq!(
        front(visual.keys("enter")),
        "tags: [rust, parser, GP]\nstatus: draft"
    );
    // By a click, after another one typed.
    visual.typed("a, gp");
    assert_eq!(
        front(visual.click("suggestion-0")),
        "tags: [rust, parser, GP, a, gpui]\nstatus: draft"
    );
    // `Escape` closes the list, then the field.
    visual.typed("o");
    assert_eq!(shown(&mut visual), 1);
    visual.keys("escape");
    assert_eq!(shown(&mut visual), 0);
    visual.keys("escape");

    // One value: those of two files or more. It takes its place.
    visual.click("value-status");
    visual.draw();
    assert_eq!(shown(&mut visual), 1);
    assert_eq!(
        front(visual.keys("down enter")),
        "tags: [rust, parser, GP, a, gpui]\nstatus: done"
    );
    visual.click("value-title");
    visual.draw();
    assert_eq!(shown(&mut visual), 0);
}

/// `+ key`: the name, then its value, a list if it is one elsewhere.
#[gpui_kit::test]
fn visual_front_matter_new_key(cx: &mut TestAppContext) {
    let mut visual = VisualMode::new("---\ntitle: T\n---\n\nx\n", cx);
    let folder = visual._file.0.parent().unwrap().to_path_buf();
    std::fs::write(folder.join("1.md"), "---\ntitle: U\nsubject: [s]\n---\n").unwrap();
    visual.keys("ctrl-end");
    visual.activate();
    let front = |text: String| {
        assert!(
            text.ends_with("---\n\nx|\n") || text.ends_with("x\n|"),
            "{text}"
        );
        text.split("\n---").next().unwrap()["---\n".len()..].to_string()
    };
    visual.click("add-key");
    visual.typed("status");
    assert_eq!(front(visual.keys("enter")), "title: T\nstatus:");
    visual.typed("draft");
    assert_eq!(front(visual.keys("enter")), "title: T\nstatus: draft");
    // Suggested, as a list.
    visual.click("add-key");
    visual.draw();
    assert_eq!(
        front(visual.keys("down enter")),
        "title: T\nstatus: draft\nsubject: []"
    );
    visual.typed("a");
    visual.keys("enter");
    // Nothing chosen nor typed (the first closes what is suggested).
    visual.keys("escape escape");
    let all = "title: T\nstatus: draft\nsubject: [a]";
    assert_eq!(front(visual.text()), all);
    // There already: its value.
    visual.click("add-key");
    visual.typed("Title");
    assert_eq!(front(visual.keys("enter")), all);
    visual.keys("end");
    visual.typed("2");
    let all = all.replace("T", "T2");
    assert_eq!(front(visual.keys("enter")), all);
    // Left by a click elsewhere: added.
    visual.click("add-key");
    visual.typed("tags");
    assert_eq!(front(visual.click("value-title")), format!("{all}\ntags:"));
    visual.keys("escape");
    let undone = visual.keys("ctrl-z").replace('|', "");
    assert_eq!(undone, format!("---\n{all}\n---\n\nx\n"));
}

/// Names that can't be keys, or can't be told apart; values a field would spoil.
#[gpui_kit::test]
fn visual_front_matter_no_field(cx: &mut TestAppContext) {
    let text = "---\na: 1\na: 2\nb: \"x\\ny\"\nc: u\tv\n---\n\nx\n";
    let mut visual = VisualMode::new(text, cx);
    visual.keys("ctrl-end");
    visual.activate();
    // No field for these, and the page has the keyboard again.
    for key in ["a", "b", "c"] {
        visual.click("add-key");
        visual.typed(key);
        visual.keys("enter ctrl-end");
        let typed = visual.typed("!").replace('|', "");
        assert_eq!(typed, text.replace("x\n", "x!\n"), "{key}");
        visual.keys("ctrl-z");
    }
    // No quotes typed; the colon is not in the name.
    visual.click("add-key");
    visual.typed("d");
    visual.typed("\"");
    visual.typed(":");
    let added = visual.keys("enter").replace('|', "");
    assert_eq!(added, text.replace("\n---\n\n", "\nd:\n---\n\n"));
}

/// The command makes a front matter where there is none, even with the cursor
/// at the top.
#[gpui_kit::test]
fn visual_front_matter_from_nothing(cx: &mut TestAppContext) {
    for (text, rest) in [("", ""), ("a\n", "a\n"), ("\na\n", "a\n")] {
        let mut visual = VisualMode::new(text, cx);
        visual.activate();
        visual.keys("alt-shift-p");
        // Given up: an empty one, whose row still takes a key.
        let empty = visual.keys("escape").replace('|', "");
        assert_eq!(empty, format!("---\n---\n\n{rest}"));
        visual.click("add-key");
        visual.typed("due");
        visual.keys("enter");
        visual.typed("2027-01-05");
        let written = visual.keys("enter").replace('|', "");
        assert_eq!(written, format!("---\ndue: 2027-01-05\n---\n\n{rest}"));
        // Again, in it: the cursor leaves it, and the rows show.
        visual.keys("ctrl-home down alt-shift-p");
        visual.draw();
        visual.typed("b");
        let written = visual.keys("enter");
        assert!(
            written.starts_with("---\ndue: 2027-01-05\nb:\n---\n"),
            "{written}"
        );
        visual.keys("escape escape");
    }
}

/// In Source: a line to write it in.
#[gpui_kit::test]
fn source_front_matter_key(cx: &mut TestAppContext) {
    let mut visual = VisualMode::new("a\n", cx);
    visual.keys("ctrl-2 alt-shift-p");
    assert_eq!(visual.typed("k: 1"), "---\nk: 1|\n---\n\na\n");
}
