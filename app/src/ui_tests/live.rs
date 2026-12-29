//! Visual mode. Also moving by table rows and columns, which works there and
//! in Source.

use super::*;

/// Visual mode shows the editor's cursor: a click there moves it, and Source
/// goes on from the same place.
#[gpui_kit::test]
fn live_click_moves_the_cursor(cx: &mut TestAppContext) {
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
    assert_eq!(cursor(cx), 0, "the Preview is read-only");
    press("ctrl-3", cx);
    click(cx);
    assert_eq!(cursor(cx), 5);
    press("ctrl-2", cx);
    cx.update_window(window.into(), |_, window, cx| window.input("^", cx))
        .unwrap();
    press("ctrl-s", cx);
    assert_eq!(std::fs::read_to_string(&file.0).unwrap(), "a **b^**");
}

/// The arrow keys move Visual mode's cursor, and Source's with it; in the
/// Preview they only scroll.
#[gpui_kit::test]
fn live_keys_move_the_cursor(cx: &mut TestAppContext) {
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
struct LiveMode<'a> {
    window: WindowHandle<Root>,
    _file: TempFile,
    cx: &'a mut TestAppContext,
}

impl<'a> LiveMode<'a> {
    fn new(text: &str, cx: &'a mut TestAppContext) -> Self {
        let file = TempFile::new(text);
        let window = open(cx, &file);
        let mut live = Self {
            window,
            _file: file,
            cx,
        };
        live.keys("ctrl-3");
        live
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
fn live_typing(cx: &mut TestAppContext) {
    let mut live = LiveMode::new("a **b** c\n", cx);
    assert_eq!(live.typed("xy"), "xy|a **b** c\n");
    // Typed in one go: undone in one go.
    assert_eq!(live.keys("ctrl-z"), "|a **b** c\n");
    assert_eq!(live.keys("ctrl-y"), "xy|a **b** c\n");
    assert_eq!(live.keys("end backspace"), "xya **b** |\n");
    assert_eq!(live.typed("d e"), "xya **b** d e|\n");
    assert_eq!(live.keys("ctrl-backspace"), "xya **b** d |\n");
    // Over a selection, which is `b d` here; the bold goes with its text.
    assert_eq!(live.keys("left"), "xya **b** d| \n");
    live.keys("shift-left shift-left shift-left");
    assert_eq!(live.typed("é"), "xya é| \n");
    // The selection is back with the text, and the next key replaces it.
    live.keys("ctrl-z");
    assert_eq!(live.typed("z"), "xya z| \n");
}

#[gpui_kit::test]
fn live_enter(cx: &mut TestAppContext) {
    let mut live = LiveMode::new("a\n", cx);
    assert_eq!(live.keys("end enter"), "a\n\n|");
    assert_eq!(live.typed("- b"), "a\n\n- b|\n");
    assert_eq!(live.keys("enter"), "a\n\n- b\n- |\n");
    assert_eq!(live.typed("c"), "a\n\n- b\n- c|\n");
    // Out of the list; the text typed then is not the item's.
    assert_eq!(live.keys("enter enter"), "a\n\n- b\n- c\n|\n");
    assert_eq!(live.typed("d"), "a\n\n- b\n- c\n\nd|\n");
    assert_eq!(live.keys("home backspace"), "a\n\n- b\n- c|d\n");
    assert_eq!(live.keys("shift-enter"), "a\n\n- b\n- c\\\n  |d\n");
    // To the texts around the new line.
    let mut live = LiveMode::new("a\n\nb\n", live.cx);
    live.keys("end enter");
    assert_eq!(live.text(), "a\n\n|\nb\n");
    assert_eq!(live.keys("left"), "a|\n\n\nb\n");
    assert_eq!(live.keys("right right"), "a\n\n\n|b\n");
}

/// A last row without its cells: the markup shown is in the one it has.
#[gpui_kit::test]
fn live_deletes_from_a_short_row(cx: &mut TestAppContext) {
    let text = "a|b\n-|-\nx **y**";
    let mut live = LiveMode::new(text, cx);
    for select in ["shift-up", "shift-left shift-left shift-left shift-left"] {
        live = LiveMode::new(text, live.cx);
        live.keys("ctrl-end");
        live.keys(select);
        let left = live.keys("delete");
        assert!(
            left.starts_with("a|") && left.len() < text.len(),
            "{left:?}"
        );
    }
}

/// Typed in a cell its row does not have: the row gets it.
#[gpui_kit::test]
fn live_types_in_a_missing_cell(cx: &mut TestAppContext) {
    let mut live = LiveMode::new("| a | b |\n|---|---|\n| x |\n| y | z |\n", cx);
    live.keys("down end right");
    let row = |text: String| text.lines().nth(2).unwrap().to_string();
    assert_eq!(row(live.typed("cd")), "| x | cd| |");
    assert_eq!(row(live.keys("backspace")), "| x | c| |");
    assert!(live.text().ends_with("\n| y | z |\n"));
}

/// What closes a heading stays with it, or goes when a text joins.
#[gpui_kit::test]
fn live_closed_headings(cx: &mut TestAppContext) {
    let mut live = LiveMode::new("Tit\n===\n\nb\n", cx);
    assert_eq!(live.keys("end left enter"), "Ti\n===\n\n|t\n\nb\n");
    assert_eq!(live.keys("backspace"), "# Ti|t\n\nb\n");
    let mut live = LiveMode::new("a\n\n## T ##\n", live.cx);
    assert_eq!(live.keys("end delete"), "a|T\n");
    let undone = live.keys("ctrl-z");
    assert_eq!(undone.replace('|', ""), "a\n\n## T ##\n");
}

#[gpui_kit::test]
fn live_empty_file(cx: &mut TestAppContext) {
    let mut live = LiveMode::new("", cx);
    assert_eq!(live.typed("# T"), "# T|");
    assert_eq!(live.keys("enter"), "# T\n\n|");
    assert_eq!(live.typed("x"), "# T\n\nx|\n");
    live.keys("ctrl-a");
    assert_eq!(live.keys("delete"), "|");
}

#[gpui_kit::test]
fn live_tables_and_commands(cx: &mut TestAppContext) {
    let mut live = LiveMode::new("| a | b |\n| - | - |\n| c | d |\n", cx);
    live.keys("end");
    assert_eq!(live.typed("|"), "| a\\|| | b |\n| - | - |\n| c | d |\n");
    // A row down.
    let row = |text: String| text.lines().nth(2).unwrap().to_string();
    assert_eq!(row(live.keys("enter")), "| c| | d |");
    live.keys("tab");
    assert_eq!(row(live.typed("e")), "| c   | de|   |");

    let mut live = LiveMode::new("one two\n", live.cx);
    live.keys("ctrl-shift-right");
    assert_eq!(live.keys("ctrl-b").replace('|', ""), "**one** two\n");
    assert_eq!(live.keys("ctrl-b").replace('|', ""), "one two\n");
    live.keys("ctrl-x");
    assert_eq!(live.text(), "| two\n");
    assert_eq!(live.keys("ctrl-v"), "one| two\n");
}

/// Every blank line but the first is a row, that the arrows and clicks reach
/// and the keys add or take one at a time.
#[gpui_kit::test]
fn live_empty_lines(cx: &mut TestAppContext) {
    let mut live = LiveMode::new("a\n\n\n\nb\n", cx);
    assert_eq!(live.keys("down"), "a\n\n|\n\nb\n");
    assert_eq!(live.keys("down"), "a\n\n\n|\nb\n");
    assert_eq!(live.keys("down"), "a\n\n\n\n|b\n");
    assert_eq!(live.keys("up up up"), "|a\n\n\n\nb\n");
    assert_eq!(live.keys("right right"), "a\n\n|\n\nb\n");
    assert_eq!(live.keys("right right left"), "a\n\n\n|\nb\n");
    assert_eq!(live.keys("backspace"), "a\n\n|\nb\n");
    assert_eq!(live.typed("cd"), "a\n\ncd|\n\nb\n");
    assert_eq!(live.keys("enter enter"), "a\n\ncd\n\n\n|\nb\n");
    assert_eq!(live.keys("backspace backspace"), "a\n\ncd|\n\nb\n");
    // A click on a row.
    live.keys("enter up");
    live.cx
        .update_window(live.window.into(), |_, window, _| window.refresh())
        .unwrap();
    live.draw();
    let mut cx = gpui_kit::VisualTestContext::from_window(live.window.into(), live.cx);
    let row = cx.debug_bounds("empty-line-7").expect("the row is drawn");
    cx.simulate_click(row.center(), gpui_kit::Modifiers::none());
    cx.run_until_parked();
    assert_eq!(live.text(), "a\n\ncd\n\n|\nb\n");
    assert_eq!(live.typed("e"), "a\n\ncd\n\ne|\n\nb\n");
}

/// Code typed from its fence on; then out of it, below.
#[gpui_kit::test]
fn live_typing_code(cx: &mut TestAppContext) {
    let mut live = LiveMode::new("", cx);
    live.typed("```");
    live.keys("enter");
    assert_eq!(live.typed("x"), "```\nx|");
    live.keys("enter");
    assert_eq!(live.typed("y"), "```\nx\ny|");
    assert_eq!(live.keys("enter backspace"), "```\nx\ny|");
    live.keys("enter");
    live.typed("```");
    assert_eq!(live.keys("enter"), "```\nx\ny\n```\n|");
    assert_eq!(live.typed("z"), "```\nx\ny\n```\n\nz|\n");
}

/// The markup the cursor touches is text: the arrows stop in it, the keys
/// change it. Away from it, it is hidden again.
#[gpui_kit::test]
fn live_shows_the_markup_at_the_cursor(cx: &mut TestAppContext) {
    let mut live = LiveMode::new("a **b** c\n\n[d](u)\n", cx);
    assert_eq!(live.keys("right right"), "a |**b** c\n\n[d](u)\n");
    assert_eq!(live.keys("right"), "a *|*b** c\n\n[d](u)\n");
    assert_eq!(live.keys("end left left"), "a **b**| c\n\n[d](u)\n");
    // Bold to italic, by hand.
    live.keys("backspace");
    assert_eq!(live.keys("home right right delete"), "a |*b* c\n\n[d](u)\n");
    // A link's url.
    live.keys("down end");
    assert_eq!(live.keys("left"), "a *b* c\n\n[d](u|)\n");
    assert_eq!(live.typed("rl"), "a *b* c\n\n[d](url|)\n");
    // Emptied, a word can be typed again in the same markup.
    let mut live = LiveMode::new("- **b**\n- c\n", live.cx);
    live.keys("end left left");
    assert_eq!(live.keys("backspace"), "- **|**\n- c\n");
    assert_eq!(live.typed("x"), "- **x|**\n- c\n");
    assert_eq!(live.keys("end"), "- **x**|\n- c\n");
    assert_eq!(live.typed(" y"), "- **x** y|\n- c\n");
}

/// A run of `Backspace` or of `Delete` is undone in one go, and nothing else
/// with it.
#[gpui_kit::test]
fn live_undoes_deletes_together(cx: &mut TestAppContext) {
    let mut live = LiveMode::new("abcdef **g** hi\n", cx);
    live.keys("end backspace backspace backspace");
    assert_eq!(live.keys("backspace backspace"), "abcdef **g|\n");
    assert_eq!(live.keys("ctrl-z"), "abcdef **g** hi|\n");
    assert_eq!(live.keys("ctrl-y"), "abcdef **g|\n");
    assert_eq!(live.keys("ctrl-z"), "abcdef **g** hi|\n");
    // Typing after, then deleting: three steps.
    live.keys("backspace backspace");
    live.typed("xyz");
    assert_eq!(live.keys("backspace backspace"), "abcdef **g** x|\n");
    assert_eq!(live.keys("ctrl-z"), "abcdef **g** xyz|\n");
    assert_eq!(live.keys("ctrl-z"), "abcdef **g** |\n");
    assert_eq!(live.keys("ctrl-z"), "abcdef **g** hi|\n");
    // Elsewhere, or the other way: another step.
    live.keys("home delete delete");
    assert_eq!(live.keys("right backspace backspace"), "|def **g** hi\n");
    assert_eq!(live.keys("ctrl-z"), "c|def **g** hi\n");
    assert_eq!(live.keys("ctrl-z"), "|abcdef **g** hi\n");
    // A command after, a word, a paste.
    live.keys("delete ctrl-shift-]");
    assert_eq!(live.keys("ctrl-z").replace('|', ""), "bcdef **g** hi\n");
    live.keys("ctrl-z end backspace ctrl-backspace");
    assert_eq!(live.keys("ctrl-z").replace('|', ""), "abcdef **g** h\n");
    // Edited in Source after.
    live.keys("ctrl-z end backspace ctrl-2 end");
    live.typed("s");
    assert_eq!(live.keys("ctrl-z").replace('|', ""), "abcdef **g** h\n");
    assert_eq!(live.keys("ctrl-z").replace('|', ""), "abcdef **g** hi\n");
}

/// Copied and cut as markdown; the Preview copies plain text.
#[gpui_kit::test]
fn live_copies_markdown(cx: &mut TestAppContext) {
    let mut live = LiveMode::new("a **b** c\n\nd\n", cx);
    live.keys("shift-end ctrl-c down down end");
    assert_eq!(live.keys("ctrl-v"), "a **b** c\n\nda **b** c|\n");
    // A list, cut and put back.
    let list = "- one *i*\n- two\n\nx\n";
    let mut live = LiveMode::new(list, live.cx);
    live.keys("shift-down shift-end ctrl-x");
    assert_eq!(live.keys("ctrl-v").replace('|', ""), list);
    let mut live = LiveMode::new("a **b** c\n", live.cx);
    live.keys("ctrl-1 ctrl-a ctrl-c");
    let copied = live.cx.read_from_clipboard().and_then(|item| item.text());
    assert_eq!(copied.as_deref(), Some("a b c"));
}

/// `Alt+T`, then a key: the table's rows and columns, in Visual and in Source.
#[gpui_kit::test]
fn table_rows_and_columns(cx: &mut TestAppContext) {
    let text = "| a | b |\n| - | - |\n| c | d |\n\nx\n";
    for mode in ["ctrl-3", "ctrl-2"] {
        let mut live = LiveMode::new(text, cx);
        let head = "| a   | b   |\n| --- | --- |\n";
        live.keys(mode);
        live.keys("alt-t down");
        assert_eq!(
            live.typed("e"),
            format!("{head}| e|    |     |\n| c   | d   |\n\nx\n"),
            "{mode}"
        );
        live.keys("alt-t backspace");
        assert_eq!(live.typed("f"), format!("{head}| cf|   | d   |\n\nx\n"));
        live.keys("backspace alt-t right");
        assert_eq!(
            live.typed("g"),
            "| a   |     | b   |\n| --- | --- | --- |\n| c   | g|    | d   |\n\nx\n"
        );
        live.keys("alt-t shift-backspace");
        assert_eq!(live.text(), format!("{head}| c   | d|   |\n\nx\n"));
        // One undo step each.
        assert!(live.keys("ctrl-z").contains("g"));
    }
}

/// The `+` next to a table: a row below the one clicked, a column at the
/// right of the one clicked, wherever the cursor was.
#[gpui_kit::test]
fn live_table_buttons(cx: &mut TestAppContext) {
    /// With the mouse at this part of the table's width and height, clicks
    /// the button, if it is there.
    fn click(live: &mut LiveMode, at: (f32, f32), button: &'static str) -> bool {
        let redraw = |live: &mut LiveMode| {
            live.cx
                .update_window(live.window.into(), |_, window, _| window.refresh())
                .unwrap();
            live.draw();
        };
        redraw(live);
        let table = if button.contains("-0-") {
            "table-0"
        } else {
            "table-1"
        };
        let mut cx = gpui_kit::VisualTestContext::from_window(live.window.into(), live.cx);
        let table = cx.debug_bounds(table).unwrap();
        let mouse =
            table.origin + gpui_kit::point(table.size.width * at.0, table.size.height * at.1);
        cx.simulate_mouse_move(mouse, None, gpui_kit::Modifiers::none());
        redraw(live);
        let mut cx = gpui_kit::VisualTestContext::from_window(live.window.into(), live.cx);
        let Some(at) = cx.debug_bounds(button) else {
            return false;
        };
        // It stays while the mouse goes to it.
        cx.simulate_mouse_move(at.center(), None, gpui_kit::Modifiers::none());
        redraw(live);
        let mut cx = gpui_kit::VisualTestContext::from_window(live.window.into(), live.cx);
        assert_eq!(cx.debug_bounds(button), Some(at));
        cx.simulate_click(at.center(), gpui_kit::Modifiers::none());
        cx.run_until_parked();
        true
    }
    let text = "x\n\n|     | **b** |\n| --- | ----- |\n| `c` | d     |\n| e   | f     |\n";
    let mut live = LiveMode::new(text, cx);
    // With something selected, which stays.
    live.keys("shift-right");
    assert!(click(&mut live, (0.7, 0.5), "add-row-1-2"));
    let row = text.replace("| e ", "|     |       |\n| e ");
    assert_eq!(live.typed("n"), row.replace("|     |  ", "| n|    |  "));
    // Two undo steps: the letter, the row.
    assert_eq!(live.keys("ctrl-z ctrl-z").len(), text.len() + 1);
    // The title row's: the first one of the body.
    assert!(click(&mut live, (0.7, 0.1), "add-row-1-0"));
    assert!(live.typed("n").contains("-- |\n| n|    |       |\n| `c` |"));
    live.keys("ctrl-z ctrl-z");
    // A column after one with no title; after the last one.
    assert!(click(&mut live, (0.2, 0.9), "add-column-1-0"));
    let new = live.typed("n");
    assert!(new.contains("|     | n|    | **b** |\n"), "{new:?}");
    live.keys("ctrl-z ctrl-z");
    assert!(click(&mut live, (0.9, 0.1), "add-column-1-1"));
    let new = live.typed("n");
    assert!(new.contains("| **b** | n|    |\n"), "{new:?}");
    // Not when it can't be edited: locked, by either key.
    live.keys("ctrl-shift-l");
    assert!(!click(&mut live, (0.7, 0.1), "add-row-1-0"));
    live.keys("ctrl-shift-l");
    assert!(click(&mut live, (0.7, 0.1), "add-row-1-0"));
    live.keys("ctrl-1");
    assert!(!click(&mut live, (0.7, 0.1), "add-row-1-0"));

    // In an item, in a quote, on the line of a list marker.
    for (first, next, button) in [
        ("- x\n\n  ", "  ", "add-row-1-1"),
        ("> ", "> ", "add-row-0-1"),
        ("- ", "  ", "add-row-1-1"),
    ] {
        let text = format!("{first}| a |\n{next}|---|\n{next}| b |\n");
        let mut live = LiveMode::new(&text, live.cx);
        assert!(click(&mut live, (0.5, 0.8), button), "{text:?}");
        assert_eq!(
            live.typed("n"),
            format!("{first}| a   |\n{next}| --- |\n{next}| b   |\n{next}| n|    |\n")
        );
    }
}

/// More rows than the other commands look at: all of them change.
#[gpui_kit::test]
fn a_column_in_a_long_table(cx: &mut TestAppContext) {
    let text = "| a |\n| - |\n".to_string() + &"| b |\n".repeat(600);
    let mut live = LiveMode::new(&text, cx);
    let text = live.keys("alt-t right");
    let cells = |line: &str| line.matches('|').count();
    // The cursor is a `|` too, in the first line.
    assert_eq!(text.lines().map(cells).max(), Some(4));
    assert!(text.lines().skip(1).all(|line| cells(line) == 3));
    assert_eq!(text.lines().count(), 602);
}

/// With the cursor in a cell that its row does not have, the commands act on
/// that row, not on the next one.
#[gpui_kit::test]
fn live_table_commands_in_a_missing_cell(cx: &mut TestAppContext) {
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
        let mut live = LiveMode::new(text, cx);
        live.keys("down right right");
        assert_eq!(live.keys(key), expected, "{key}");
    }
}

/// Before a cell's markup is in that cell, not at the end of the one before.
#[gpui_kit::test]
fn live_types_before_the_markup_of_a_cell(cx: &mut TestAppContext) {
    let mut live = LiveMode::new("| a | `d` |\n|---|---|\n", cx);
    // The cursor is a `|` too: here, before the backtick.
    assert_eq!(live.keys("end right"), "| a | |`d` |\n|---|---|\n");
    assert_eq!(live.keys("right left"), "| a | |`d` |\n|---|---|\n");
    assert_eq!(live.typed("x"), "| a | x|`d` |\n|---|---|\n");
}

#[gpui_kit::test]
fn live_shows_heading_marks_and_fences(cx: &mut TestAppContext) {
    let mut live = LiveMode::new("## a\n\n```\nx\n```\n", cx);
    // `##` to `###`.
    assert_eq!(live.keys("home"), "|## a\n\n```\nx\n```\n");
    assert_eq!(live.typed("#"), "#|## a\n\n```\nx\n```\n");
    // Into the code, then up to its fence, for its language.
    live.keys("down up end");
    let text = live.keys("down home up end");
    assert_eq!(text, "### a\n\n```|\nx\n```\n");
    assert_eq!(live.typed("rs"), "### a\n\n```rs|\nx\n```\n");
}

/// Keys faster than frames: each acts on the text the one before left.
#[gpui_kit::test]
fn live_keys_between_two_frames(cx: &mut TestAppContext) {
    let mut live = LiveMode::new("- one\n- two\n", cx);
    live.keys("end shift-left");
    live.cx
        .update_window(live.window.into(), |_, window, cx| window.input("x", cx))
        .unwrap();
    live.cx.run_until_parked();
    live.cx
        .update_window(live.window.into(), |_, window, cx| window.input("y", cx))
        .unwrap();
    live.cx.run_until_parked();
    assert_eq!(live.text(), "- onxy|\n- two\n");
    for key in ["backspace", "left", "backspace"] {
        live.cx
            .update_window(live.window.into(), |_, window, cx| window.press(key, cx))
            .unwrap();
        live.cx.run_until_parked();
    }
    assert_eq!(live.text(), "- o|x\n- two\n");
}

/// An input method's text, first marked then final, replaces the selection
/// once.
impl LiveMode<'_> {
    fn main(&mut self) -> gpui_kit::Entity<main_area::MainArea> {
        main_area(self.window, self.cx)
    }

    /// What an input method does: `text` being composed, or `done`.
    fn compose(&mut self, text: &str, done: bool) {
        use gpui_kit::InputHandler as _;
        let main = self.main();
        self.cx
            .update_window(self.window.into(), |_, window, cx| {
                let input = main.update(cx, |main, cx| main.live_input(Default::default(), cx));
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
            parsed.text_between(Default::default(), parsed.end_pos(), |_| true)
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
fn live_input_method(cx: &mut TestAppContext) {
    let mut live = LiveMode::new("- one\n", cx);
    live.keys("end shift-left");
    for (text, last) in [("k", false), ("ka", false), ("か", true)] {
        live.compose(text, last);
        assert_eq!(live.drawn(), format!("on{text}"), "drawn while composed");
        let view = live.view();
        let composed = view.read_with(live.cx, |v, _| v.composed());
        assert_eq!(composed, (!last).then(|| 4..4 + text.len()), "underlined");
    }
    let editor = live
        .main()
        .read_with(live.cx, |m, _| m.active_editor().unwrap().clone());
    assert!(!editor.read_with(live.cx, |e, _| e.is_composing()));
    assert_eq!(live.text(), "- onか|\n");
    // Given up: nothing is left of it.
    live.compose("k", false);
    live.compose("", false);
    assert_eq!(live.text(), "- onか|\n");
    assert_eq!(live.drawn(), "onか");
    assert_eq!(live.typed("x"), "- onかx|\n");
    assert_eq!(live.drawn(), "onかx");
}

/// A dead key (`^`, then `e`) far down: the view stays there.
#[gpui_kit::test]
fn live_composing_does_not_scroll(cx: &mut TestAppContext) {
    let mut live = LiveMode::new(&"text\n\n".repeat(300), cx);
    live.keys("ctrl-end left");
    live.draw();
    let bounds = |live: &mut LiveMode| {
        let view = live.view();
        let offset = view.read_with(live.cx, |v, _| v.current_offset());
        (
            offset,
            view.read_with(live.cx, |v, _| v.cursor_bounds().map(|b| b.top())),
        )
    };
    let before = bounds(&mut live);
    assert!(before.0 > Some(500));
    live.compose("^", false);
    assert_eq!(bounds(&mut live), before);
    live.compose("ê", true);
    assert_eq!(bounds(&mut live), before);
    assert!(live.text().contains("ê|"));
}

/// Selected, then the cursor moved from elsewhere: the selection is not
/// what the next key replaces.
#[gpui_kit::test]
fn live_forgets_an_old_selection(cx: &mut TestAppContext) {
    let mut live = LiveMode::new("one two\n", cx);
    live.keys("ctrl-shift-right ctrl-2 end ctrl-3");
    assert_eq!(live.typed("x"), "one twox|\n");
    live.keys("home ctrl-shift-right");
    let (main, window) = (live.main(), live.window);
    live.cx
        .update_window(window.into(), |_, window, cx| {
            main.update(cx, |m, cx| m.reveal(4, window, cx))
        })
        .unwrap();
    live.draw();
    assert_eq!(live.typed("y"), "one y|twox\n");
    // Selected in the Preview.
    live.keys("ctrl-1 ctrl-a ctrl-3");
    assert_eq!(live.typed("z"), "one yz|twox\n");
}

#[gpui_kit::test]
fn live_shift_click_selects(cx: &mut TestAppContext) {
    // `Shift`: from the cursor, also right after an edit.
    let mut live = LiveMode::new("one two three\n", cx);
    live.typed("x");
    assert_eq!(live.clicks(900., 1, true), "one two three");
}

#[gpui_kit::test]
fn live_double_click_where_markup_shows(cx: &mut TestAppContext) {
    let mut live = LiveMode::new("one **bold** two\n", cx);
    live.keys("end");
    // On `bold`, whose `**` the first click shows.
    let words: Vec<String> = (-100..-20)
        .step_by(4)
        .map(|x| {
            live.keys("end");
            live.clicks(x as f32, 2, false)
        })
        .collect();
    assert!(words.contains(&"bold".to_string()), "{words:?}");
    assert!(!words.iter().any(|w| w.contains('*')), "{words:?}");
}

#[gpui_kit::test]
fn live_select_all_goes_on(cx: &mut TestAppContext) {
    let mut live = LiveMode::new("one\n\ntwo\n", cx);
    live.keys("ctrl-a shift-left delete");
    assert_eq!(live.text(), "|o\n");
}

/// One undo step.
#[gpui_kit::test]
fn live_enter_over_a_selection(cx: &mut TestAppContext) {
    for (text, after) in [("one two\n", "\n|two\n"), ("- one two\n", "- \n- |two\n")] {
        let mut live = LiveMode::new(text, &mut *cx);
        live.keys("home ctrl-shift-right");
        let entered = live.keys("enter");
        assert_eq!(
            entered.replace('|', "").lines().count(),
            after.lines().count()
        );
        assert_eq!(live.keys("ctrl-z").replace('|', ""), text);
        assert_eq!(live.keys("ctrl-y"), entered);
    }
}

/// `Ctrl+Z`, then another tab or mode before the next frame: the undo does
/// not wait to be done there.
#[gpui_kit::test]
fn live_undo_does_not_wait(cx: &mut TestAppContext) {
    let mut live = LiveMode::new("one\n", cx);
    live.typed("x");
    let window = live.window;
    live.cx
        .update_window(window.into(), |_, window, cx| {
            window.press("ctrl-z", cx);
            window.press("ctrl-2", cx);
        })
        .unwrap();
    live.draw();
    assert_eq!(live.keys("ctrl-3"), "x|one\n");
}

/// The lock holds when saving with `"fix_on_save"`.
#[gpui_kit::test]
fn live_lock_and_fix_on_save(cx: &mut TestAppContext) {
    let mut live = LiveMode::new("# Title\nSome text   \n", cx);
    live.cx
        .update(|cx| cx.global_mut::<Settings>().lint.fix_on_save = true);
    live.typed("x");
    live.keys("ctrl-shift-l");
    let text = live.text();
    assert_eq!(live.keys("ctrl-s"), text);
    let saved = std::fs::read_to_string(&live._file.0).unwrap();
    assert_eq!(saved, text.replace('|', ""), "saved all the same");
}

/// Typed right after the lock: the input is still that of the last frame.
#[gpui_kit::test]
fn live_lock_before_a_frame(cx: &mut TestAppContext) {
    use gpui_kit::InputHandler as _;
    let mut live = LiveMode::new("one\n", cx);
    let (main, window) = (live.main(), live.window);
    live.cx
        .update_window(window.into(), |_, window, cx| {
            let input = main.update(cx, |main, cx| main.live_input(Default::default(), cx));
            let mut input = input.expect("Visual takes text");
            main.update(cx, |main, cx| main.toggle_lock(window, cx));
            input.replace_text_in_range(None, "y", window, cx);
            input.replace_and_mark_text_in_range(None, "z", None, window, cx);
        })
        .unwrap();
    live.draw();
    assert_eq!(live.text(), "|one\n");
}

/// The lint that "fix all" waits for ends after the lock.
#[gpui_kit::test]
fn live_lock_while_fixing(cx: &mut TestAppContext) {
    let mut live = LiveMode::new("# Title\nSome text   \n", cx);
    let window = live.window;
    for key in ["x", "alt-shift-l", "ctrl-shift-l"] {
        live.cx
            .update_window(window.into(), |_, window, cx| match key {
                "x" => window.input(key, cx),
                _ => window.press(key, cx),
            })
            .unwrap();
    }
    live.draw();
    assert_eq!(live.text(), "x|# Title\nSome text   \n");
}

/// What Source selects is not what Visual's typing replaces.
#[gpui_kit::test]
fn live_ignores_the_selection_of_source(cx: &mut TestAppContext) {
    let mut live = LiveMode::new("one two\n", cx);
    live.keys("ctrl-2 ctrl-a ctrl-3");
    let text = live.typed("x").replace('|', "");
    assert!(text.contains("one two"), "{text:?}");
}

/// Behind an open palette or with the Preview shown, nothing is typed.
#[gpui_kit::test]
fn preview_takes_no_text(cx: &mut TestAppContext) {
    let mut live = LiveMode::new("one\n", cx);
    live.keys("ctrl-1");
    live.keys("backspace delete enter ctrl-z");
    assert_eq!(live.typed("x"), "|one\n");
}

/// Locked, Visual takes no edit, by any way; unlocked, it goes on where it was.
#[gpui_kit::test]
fn live_lock(cx: &mut TestAppContext) {
    let mut live = LiveMode::new("one **b**\n\n| a |\n|---|\n", cx);
    live.keys("end left left backspace");
    let text = live.text();
    live.keys("ctrl-shift-l");
    live.keys("backspace delete enter tab ctrl-z ctrl-y ctrl-x ctrl-v ctrl-b alt-t down");
    live.keys("alt-shift-f alt-shift-l ctrl-shift-] right");
    assert_eq!(live.typed("x"), text);
    // Of Visual mode only: the lock stays, Source is edited.
    live.keys("ctrl-2 ctrl-shift-l");
    let edited = live.typed("y");
    assert_ne!(edited, text);
    live.keys("ctrl-shift-v");
    assert_eq!(live.typed("x"), edited);
    live.keys("ctrl-shift-l");
    assert_ne!(live.typed("x"), edited);
    // Typed at one place, in Source then here: one step.
    assert_eq!(live.keys("ctrl-z").replace('|', ""), text.replace('|', ""));
    // The edit from before the lock.
    let first = live.keys("ctrl-z").replace('|', "");
    assert_eq!(first, "one **b**\n\n a \n---\n");
}

/// A place that was a heading's when the outline was last made: only the
/// outline means that heading.
#[gpui_kit::test]
fn a_match_is_not_taken_for_an_old_heading(cx: &mut TestAppContext) {
    let mut live = LiveMode::new("a\n\n# B\n\nend\n", cx);
    live.typed("some words ");
    let (main, window) = (live.main(), live.window);
    let mut go = |heading: bool| {
        live.cx
            .update_window(window.into(), |_, window, cx| {
                main.update(cx, |m, cx| match heading {
                    true => m.reveal_heading(3, window, cx),
                    false => m.reveal(3, window, cx),
                })
            })
            .unwrap();
        live.text()
    };
    assert_eq!(go(false), "som|e words a\n\n# B\n\nend\n");
    assert_eq!(go(true), "some words a\n\n|# B\n\nend\n");
}

/// A rule and an image without a caption: the cursor goes in, their markup
/// shows there and is edited like a text.
#[gpui_kit::test]
fn live_edits_rules_and_images(cx: &mut TestAppContext) {
    let text = "a\n\n---\n\n![](x.png)\n\nb\n";
    let mut live = LiveMode::new(text, cx);
    assert_eq!(live.keys("end right"), text.replace("---", "|---"));
    assert_eq!(live.keys("end"), text.replace("---", "---|"));
    assert_eq!(live.keys("right"), text.replace("![]", "|![]"));
    assert_eq!(live.keys("left"), text.replace("---", "---|"));
    assert_eq!(live.keys("down down"), text.replace("b\n", "b|\n"));
    // `Backspace` after one goes into it, then deletes.
    let image = text.replace(".png)", ".png)|");
    assert_eq!(live.keys("home backspace"), image);
    assert_eq!(
        live.keys("left backspace"),
        text.replace(".png)", ".pn|)"),
        "the url is a text"
    );
    live.keys("up home");
    assert_eq!(live.typed("x"), "a\n\nx|---\n\n![](x.pn)\n\nb\n");
}

/// A comment and a link definition are drawn while the cursor is in them;
/// the arrows go through, `Backspace` after one goes into it.
#[gpui_kit::test]
fn live_edits_comments_and_definitions(cx: &mut TestAppContext) {
    let text = "a\n\n<!-- c -->\n\n[r]: u\n[s]: v\n\nb\n";
    let mut live = LiveMode::new(text, cx);
    assert_eq!(live.keys("end right"), text.replace("<!--", "|<!--"));
    assert_eq!(live.keys("end"), text.replace("-->", "-->|"));
    assert_eq!(live.keys("right right"), text.replace("[r]", "[|r]"));
    assert_eq!(live.keys("down"), text.replace("[s]", "|[s]"));
    assert_eq!(live.keys("down end"), text.replace("b\n", "b|\n"));
    assert_eq!(live.keys("up"), text.replace("v\n", "v|\n"));
    assert_eq!(live.keys("up up"), text.replace("-->", "-->|"));
    assert_eq!(live.keys("up"), text.replace("a\n", "a|\n"));
    assert_eq!(
        live.keys("down down down down home"),
        text.replace("b\n", "|b\n")
    );
    assert_eq!(live.keys("backspace"), text.replace("v\n", "v|\n"));
    live.keys("backspace");
    assert_eq!(live.typed("w"), text.replace("v\n", "w|\n"));
    assert_eq!(
        live.keys("ctrl-home right right right"),
        text.replace("v\n", "w\n").replace("<!--", "<|!--")
    );
}

/// A selection with the keys goes over them, and they stay.
#[gpui_kit::test]
fn live_selects_over_a_comment(cx: &mut TestAppContext) {
    for select in ["end shift-right", "end shift-down shift-home"] {
        let mut live = LiveMode::new("a\n\n<!-- c -->\n\n[r]: u\n\nbc\n", cx);
        live.keys(select);
        let left = live.keys("shift-right backspace").replace('|', "");
        assert_eq!(left, "a\n\n<!-- c -->\n\n[r]: u\n\nc\n", "{select}");
    }
}

/// Typed letter by letter, both stay under the cursor.
#[gpui_kit::test]
fn live_types_a_comment_and_a_definition(cx: &mut TestAppContext) {
    let mut live = LiveMode::new("a\n", cx);
    live.keys("end enter");
    live.typed("<!-- b");
    live.keys("enter");
    live.typed("c -->");
    live.keys("enter");
    live.typed("[r]: u");
    let text = live.keys("enter");
    assert_eq!(
        text.trim_end().trim_end_matches('|').trim_end(),
        "a\n\n<!-- b\nc -->\n\n[r]: u"
    );
    assert_eq!(
        live.typed("d").trim_end(),
        "a\n\n<!-- b\nc -->\n\n[r]: u\n\nd|"
    );
}

/// Selected with the keys, a rule goes whole; in one undo step.
#[gpui_kit::test]
fn live_deletes_a_selected_rule(cx: &mut TestAppContext) {
    let mut live = LiveMode::new("a\n\n---\n\nb\n", cx);
    live.keys("end shift-right");
    let left = live.keys("backspace").replace('|', "");
    assert!(!left.contains('-'), "{left:?}");
    assert!(left.starts_with("a\n") && left.ends_with("\nb\n"));
    assert_eq!(live.keys("ctrl-z").replace('|', ""), "a\n\n---\n\nb\n");
}

/// Typed, a rule is one from its third dash; the cursor stays in it, and
/// `Enter` goes on below.
#[gpui_kit::test]
fn live_types_a_rule(cx: &mut TestAppContext) {
    let mut live = LiveMode::new("a\n", cx);
    live.keys("end enter");
    live.typed("---");
    live.keys("enter");
    let text = live.typed("b");
    assert_eq!(text.trim_end(), "a\n\n---\n\nb|");
}

/// `Ctrl+S` right after `Ctrl+Z`, before the undo is done: what is saved is
/// the text after it. Saved too if another mode comes first.
#[gpui_kit::test]
fn live_saves_after_the_undo(cx: &mut TestAppContext) {
    let mut live = LiveMode::new("one\n", cx);
    for (keys, saved) in [
        (&["ctrl-z", "ctrl-s"][..], "one\n"),
        (&["ctrl-z", "ctrl-s", "ctrl-2"], "xone\n"),
    ] {
        live.keys("ctrl-home");
        live.typed("x");
        let window = live.window;
        live.cx
            .update_window(window.into(), |_, window, cx| {
                keys.iter().for_each(|key| window.press(key, cx))
            })
            .unwrap();
        live.draw();
        assert_eq!(std::fs::read_to_string(&live._file.0).unwrap(), saved);
        assert_eq!(live.text().replace('|', ""), saved);
    }
}

/// A file opens locked; switching modes keeps the lock, `Ctrl+3` opens it.
#[gpui_kit::test]
fn a_file_opens_locked(cx: &mut TestAppContext) {
    let mut live = LiveMode::new("one\n", cx);
    let file = TempFile::named("b.md", "two\n");
    let (main, window) = (live.main(), live.window);
    live.cx
        .update_window(window.into(), |_, window, cx| {
            main.update(cx, |m, cx| m.open(file.0.clone(), window, cx))
        })
        .unwrap();
    live.draw();
    assert_eq!(live.typed("x"), "|two\n");
    live.keys("ctrl-shift-v");
    assert_eq!(live.typed("x"), "x|two\n");
    live.keys("ctrl-shift-v");
    assert_eq!(live.typed("y"), "x|two\n");
    live.keys("ctrl-3");
    assert_eq!(live.typed("y"), "xy|two\n");
}
