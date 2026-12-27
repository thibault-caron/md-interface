//! Keyboard tests on the real app: a headless window with the real
//! `Workspace` and keymap, a markdown file in a temp folder, simulated key
//! presses, then `Ctrl+S` and the file read back. So they check that each
//! key is bound and reaches its command, which the pure command tests in
//! `mdi_markdown` don't.
//!
//! `^` is the cursor (`|` is a table pipe).
//! The cursor is placed with real keys (`ctrl-home`, `down`, `right`).

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use gpui_kit::base::Root;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AppContext as _, TestAppContext, WindowHandle};
use mdi_core::Settings;

use crate::workspace::Workspace;

#[derive(Clone, Copy)]
/// One step: press a key (GPUI syntax, e.g. `"ctrl-b"`), or type text.
enum Step<'a> {
    Key(&'a str),
    Type(&'a str),
    /// Let background work (lint) finish.
    Park,
    /// Change the settings.
    Set(fn(&mut Settings)),
}
use Step::{Key, Park, Set, Type};

/// A markdown file in its own temp folder, removed on drop.
struct TempFile(PathBuf);

impl TempFile {
    fn new(text: &str) -> Self {
        Self::named("test.md", text)
    }

    fn named(name: &str, text: &str) -> Self {
        static N: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "mdi-ui-test-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join(name);
        std::fs::write(&file, text).unwrap();
        Self(file)
    }
}

impl Drop for TempFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(self.0.parent().unwrap());
    }
}

/// The real app (settings, keymap, `Workspace`) in a headless window,
/// with `file` open.
fn open(cx: &mut TestAppContext, file: &TempFile) -> WindowHandle<Root> {
    cx.update(|cx| {
        gpui_kit::init(cx);
        cx.set_global(Settings::default());
        crate::keymap::bind(cx);
    });
    let (root, path) = (file.0.parent().unwrap().to_path_buf(), file.0.clone());
    cx.add_window(|window, cx| {
        let view = cx.new(|cx| Workspace::new(root, Some(path), window, cx));
        Root::new(view, window, cx)
    })
}

/// Opens `input` (with `^` for the cursor) in Source mode, runs `steps`,
/// saves, and returns the file's text with `^` where the cursor is.
fn run(cx: &mut TestAppContext, input: &str, steps: &[Step]) -> String {
    let cursor = input.find('^').expect("no cursor in input");
    let file = TempFile::new(&input.replacen('^', "", 1));
    let window = open(cx, &file);

    let press = |key: &str, cx: &mut TestAppContext| {
        cx.update_window(window.into(), |_, window, cx| window.press(key, cx))
            .unwrap();
    };
    press("ctrl-2", cx); // Source mode
    // Put the cursor at `cursor`: row by row, then column by column.
    press("ctrl-home", cx);
    let before = &input[..cursor];
    for _ in 0..before.matches('\n').count() {
        press("down", cx);
    }
    press("home", cx);
    let column = before.rsplit('\n').next().unwrap();
    for _ in column.chars() {
        press("right", cx);
    }
    for step in steps {
        match step {
            Key(key) => press(key, cx),
            Type(text) => cx
                .update_window(window.into(), |_, window, cx| window.input(text, cx))
                .unwrap(),
            Park => cx.run_until_parked(),
            Set(change) => cx.update(|cx| change(cx.global_mut::<Settings>())),
        }
    }
    // Type `^` at the cursor so the saved file shows where it is.
    cx.update_window(window.into(), |_, window, cx| window.input("^", cx))
        .unwrap();
    press("ctrl-s", cx);
    cx.run_until_parked();
    std::fs::read_to_string(&file.0).unwrap()
}

#[gpui_kit::test]
fn enter_continues_a_list(cx: &mut TestAppContext) {
    assert_eq!(run(cx, "- a^", &[Key("enter")]), "- a\n- ^");
}

#[gpui_kit::test]
fn enter_on_an_empty_item_ends_the_list(cx: &mut TestAppContext) {
    assert_eq!(run(cx, "- a\n- ^", &[Key("enter")]), "- a\n^");
}

#[gpui_kit::test]
fn enter_outside_a_list_is_a_line_break(cx: &mut TestAppContext) {
    assert_eq!(run(cx, "plain^", &[Key("enter")]), "plain\n^");
}

#[gpui_kit::test]
fn enter_renumbers(cx: &mut TestAppContext) {
    assert_eq!(
        run(cx, "1. a^\n2. b", &[Key("enter"), Type("x")]),
        "1. a\n2. x^\n3. b"
    );
}

#[gpui_kit::test]
fn tab_and_shift_tab_move_list_items(cx: &mut TestAppContext) {
    assert_eq!(run(cx, "- a\n- b^", &[Key("tab")]), "- a\n  - b^");
    assert_eq!(run(cx, "- a\n  - b^", &[Key("shift-tab")]), "- a\n- b^");
}

#[gpui_kit::test]
fn emphasis_keys(cx: &mut TestAppContext) {
    assert_eq!(run(cx, "wo^rd", &[Key("ctrl-b")]), "**wo^rd**");
    assert_eq!(run(cx, "wo^rd", &[Key("ctrl-i")]), "*wo^rd*");
    assert_eq!(run(cx, "wo^rd", &[Key("alt-s")]), "~~wo^rd~~");
    assert_eq!(run(cx, "wo^rd", &[Key("ctrl-e")]), "`wo^rd`");
}

#[gpui_kit::test]
fn help_palette_runs_a_command_on_the_editor(cx: &mut TestAppContext) {
    let pick = [Key("f1"), Park, Type("bold"), Park, Key("enter"), Park];
    assert_eq!(run(cx, "wo^rd", &pick), "**wo^rd**");
    // Escape closes without running; typed text went to the filter.
    let close = [Key("f1"), Park, Type("bold"), Key("escape"), Park];
    assert_eq!(run(cx, "wo^rd", &close), "wo^rd");
}

#[gpui_kit::test]
fn f1_twice_gives_the_keyboard_back(cx: &mut TestAppContext) {
    let steps = [Key("f1"), Park, Key("f1"), Park, Type("x")];
    assert_eq!(run(cx, "a^", &steps), "ax^");
}

#[gpui_kit::test]
fn task_and_heading_keys(cx: &mut TestAppContext) {
    assert_eq!(run(cx, "a^", &[Key("alt-c")]), "- [ ] a^");
    assert_eq!(run(cx, "a^", &[Key("ctrl-shift-]")]), "# a^");
    assert_eq!(run(cx, "## a^", &[Key("ctrl-shift-[")]), "# a^");
}

#[gpui_kit::test]
fn table_keys(cx: &mut TestAppContext) {
    let table = "a^|b\n-|-";
    assert_eq!(
        run(cx, table, &[Key("alt-shift-f")]),
        "| a^   | b   |\n| --- | --- |"
    );
    assert_eq!(
        run(cx, table, &[Key("tab")]),
        "| a   | b^   |\n| --- | --- |"
    );
    assert_eq!(
        run(cx, "| a   | b^   |\n| --- | --- |", &[Key("shift-tab")]),
        "| a^   | b   |\n| --- | --- |"
    );
}

#[gpui_kit::test]
fn toc_key(cx: &mut TestAppContext) {
    assert_eq!(
        run(cx, "# A\n^", &[Key("alt-shift-t")]),
        "# A\n\n<!-- toc -->\n\n- [A](#a)\n\n<!-- tocstop -->\n^"
    );
}

#[gpui_kit::test]
fn footnote_key(cx: &mut TestAppContext) {
    assert_eq!(
        run(cx, "A word^ here.\n", &[Key("ctrl-alt-f"), Type("note")]),
        "A word[^1] here.\n\n[^1]: note^\n"
    );
}

#[gpui_kit::test]
fn quit_asks_about_unsaved_changes(cx: &mut TestAppContext) {
    let file = TempFile::new("a");
    let window = open(cx, &file);
    let press = |key: &str, cx: &mut TestAppContext| {
        cx.update_window(window.into(), |_, window, cx| window.press(key, cx))
            .unwrap();
    };
    press("ctrl-2", cx); // Source mode
    cx.update_window(window.into(), |_, window, cx| window.input("b", cx))
        .unwrap();
    press("ctrl-q", cx);
    cx.run_until_parked();
    assert!(cx.has_pending_prompt(), "Ctrl+Q must ask before quitting");
    cx.simulate_prompt_answer("Cancel");
    cx.run_until_parked();
    assert_eq!(std::fs::read_to_string(&file.0).unwrap(), "a");
}

/// A file given on the command line gets the keyboard focus (a text file
/// opens in Source mode: typing goes straight to it).
#[gpui_kit::test]
fn opened_file_has_focus(cx: &mut TestAppContext) {
    let file = TempFile::named("notes.txt", "a");
    let window = open(cx, &file);
    cx.update_window(window.into(), |_, window, cx| {
        window.input("b", cx);
        window.press("ctrl-s", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(std::fs::read_to_string(&file.0).unwrap(), "ba");
}

#[gpui_kit::test]
fn ctrl_dot_fixes_the_lint_problem_on_the_line(cx: &mut TestAppContext) {
    let fixed = run(cx, "# Title\n\nSome text^   \n", &[Park, Key("ctrl-.")]);
    assert_eq!(fixed, "# Title\n\nSome text^\n");
}

#[gpui_kit::test]
fn alt_shift_l_fixes_all_lint_problems(cx: &mut TestAppContext) {
    let fixed = run(
        cx,
        "# Title\nSome text^   \n\n\n- a",
        &[Key("alt-shift-l"), Park],
    );
    assert_eq!(fixed, "# Title\n\nSome text^\n\n- a\n");
}

/// `"lint": false`: no fix applies, even with problems found before.
#[gpui_kit::test]
fn lint_off_fixes_nothing(cx: &mut TestAppContext) {
    let off = Set(|s| s.lint.enabled = false);
    let steps = [Park, off, Key("ctrl-."), Key("alt-shift-l"), Park];
    let text = run(cx, "# Title\nSome text^   \n", &steps);
    assert_eq!(text, "# Title\nSome text^   \n");
}

/// `"fix_on_save"`: `Ctrl+S` right after typing (`run` types `^` before
/// it) lints the new text, fixes, then saves.
#[gpui_kit::test]
fn fix_on_save(cx: &mut TestAppContext) {
    let on = Set(|s| s.lint.fix_on_save = true);
    let text = run(cx, "# Title\nSome text^   \n", &[on, Park]);
    assert_eq!(text, "# Title\n\nSome text^\n");
}

/// `"fix_on_save"` with fresh diagnostics: fixes at once, then saves.
#[gpui_kit::test]
fn fix_on_save_with_fresh_diagnostics(cx: &mut TestAppContext) {
    let on = Set(|s| s.lint.fix_on_save = true);
    let text = run(cx, "#Title^\n", &[on, Park, Key("ctrl-s"), Park]);
    assert_eq!(text, "# Title^\n");
}

/// No `.markdownlint.json` up the folder tree: the user's `"rules"` apply.
#[gpui_kit::test]
fn user_rules_without_a_project_config(cx: &mut TestAppContext) {
    let set = Set(|s| {
        s.lint.fix_on_save = true;
        s.lint.rules = vec![("no-trailing-spaces".into(), false.into())];
    });
    let text = run(cx, "# Title\nSome text^   \n", &[set, Park]);
    assert_eq!(text, "# Title\n\nSome text^   \n");
}

/// Lint already ran: the fixes apply at once, from its diagnostics.
#[gpui_kit::test]
fn alt_shift_l_uses_current_diagnostics(cx: &mut TestAppContext) {
    let fixed = run(cx, "# Title\nSome text^   \n", &[Park, Key("alt-shift-l")]);
    assert_eq!(fixed, "# Title\n\nSome text^\n");
}

/// Right after typing: lints the new text first, then fixes.
#[gpui_kit::test]
fn alt_shift_l_right_after_typing(cx: &mut TestAppContext) {
    let steps = [Park, Type("   \n\n\nmore"), Key("alt-shift-l"), Park];
    let fixed = run(cx, "# Title\n\ntext^\n", &steps);
    assert_eq!(fixed, "# Title\n\ntext\n\nmore^\n");
}

/// Every fix after the cursor: used to panic ("offset below 0").
#[gpui_kit::test]
fn alt_shift_l_with_cursor_before_all_fixes(cx: &mut TestAppContext) {
    let fixed = run(
        cx,
        "# Title^\n\ntext\n\n\n\nmore\n",
        &[Key("alt-shift-l"), Park],
    );
    assert_eq!(fixed, "# Title^\n\ntext\n\nmore\n");
}

/// `Ctrl+=` / `Ctrl+-` / `Ctrl+0` change the Source text size (the theme's
/// mono size), this session only.
#[gpui_kit::test]
fn ctrl_equal_and_minus_zoom_the_content(cx: &mut TestAppContext) {
    let file = TempFile::new("text");
    let window = open(cx, &file);
    let press = |key: &str, cx: &mut TestAppContext| {
        cx.update_window(window.into(), |_, window, cx| window.press(key, cx))
            .unwrap();
    };
    let mono = |cx: &mut TestAppContext| {
        cx.update(|cx| gpui_kit::component::Theme::global(cx).mono_font_size)
    };
    press("ctrl-2", cx); // Source mode
    let start = mono(cx);
    press("ctrl-=", cx);
    press("ctrl-=", cx);
    press("ctrl--", cx);
    assert_eq!(mono(cx), start + gpui_kit::px(1.0));
    press("ctrl-0", cx);
    assert_eq!(mono(cx), start);
}

/// A file with a problem on each of 5000 lines: the editor gets only
/// those near the rows on screen, and those near the end after `Ctrl+End`.
#[gpui_kit::test]
fn lint_gives_the_editor_only_the_problems_on_screen(cx: &mut TestAppContext) {
    let mut text = String::from("# Title\n\n");
    for i in 0..5000 {
        text.push_str(&format!("line {i}   \n\n"));
    }
    let file = TempFile::new(&text);
    let window = open(cx, &file);
    let press = |key: &str, cx: &mut TestAppContext| {
        cx.update_window(window.into(), |_, window, cx| window.press(key, cx))
            .unwrap();
    };
    // (count, last row) of the editor's diagnostics.
    let shown = |cx: &mut TestAppContext| {
        cx.update_window(window.into(), |root, window, cx| {
            window.refresh();
            let view = workspace_in(root, cx);
            let main = view.read(cx).main.clone();
            let state = main.read(cx).active_editor().unwrap().read(cx);
            let set = state.diagnostics().unwrap();
            let last = set.iter().map(|d| d.range.start).max().unwrap_or(0);
            (
                set.len(),
                gpui_kit::component::input::RopeExt::offset_to_point(state.text(), last).row,
            )
        })
        .unwrap()
    };
    press("ctrl-2", cx); // Source mode
    cx.run_until_parked();
    let (count, _) = shown(cx);
    assert!(0 < count && count < 1000, "{count} problems given");
    press("ctrl-end", cx);
    cx.run_until_parked();
    let (count, last) = shown(cx);
    assert!(0 < count && count < 1000, "{count} problems given");
    assert!(last > 9000, "last problem given on row {last}");
}

/// Each panel's key shows or hides it (the keys come from the panels).
#[cfg(all(feature = "outline", feature = "terminal"))]
#[gpui_kit::test]
fn panel_keys_toggle_their_panels(cx: &mut TestAppContext) {
    let file = TempFile::new("# Title\n");
    let window = open(cx, &file);
    // (outline shown, terminal shown)
    let shown = |key: Option<&str>, cx: &mut TestAppContext| {
        cx.update_window(window.into(), |root, window, cx| {
            if let Some(key) = key {
                window.press(key, cx);
            }
            let ws = workspace_in(root, cx).read(cx);
            (
                ws.right
                    .read(cx)
                    .is_panel_visible(panel_outline::PANEL_ID, cx),
                ws.bottom
                    .read(cx)
                    .is_panel_visible(panel_terminal::PANEL_ID, cx),
            )
        })
        .unwrap()
    };
    assert_eq!(shown(None, cx), (true, false));
    assert_eq!(shown(Some("ctrl-shift-o"), cx), (false, false));
    assert_eq!(shown(Some("ctrl-`"), cx), (false, true));
    assert_eq!(shown(Some("ctrl-shift-o"), cx), (true, true));
}

/// The workspace in `window`.
fn workspace(window: WindowHandle<Root>, cx: &mut TestAppContext) -> gpui_kit::Entity<Workspace> {
    cx.update_window(window.into(), |root, _, cx| workspace_in(root, cx))
        .unwrap()
}

/// The same, inside an `update_window`.
fn workspace_in(root: gpui_kit::AnyView, cx: &gpui_kit::App) -> gpui_kit::Entity<Workspace> {
    let root = root.downcast::<Root>().unwrap();
    let view = root.read(cx).view().clone();
    view.downcast::<Workspace>().unwrap()
}

/// Every outline the main area sends from now on, as heading texts.
#[cfg(feature = "outline")]
fn watch_outline(
    window: WindowHandle<Root>,
    cx: &mut TestAppContext,
) -> std::rc::Rc<std::cell::RefCell<Vec<Vec<String>>>> {
    let seen = std::rc::Rc::<std::cell::RefCell<Vec<Vec<String>>>>::default();
    let main = workspace(window, cx).read_with(cx, |ws, _| ws.main.clone());
    let sink = seen.clone();
    cx.update(|cx| {
        cx.subscribe(&main, move |_, event: &mdi_core::OutlineChanged, _| {
            let texts = event.headings.iter().map(|h| h.text.to_string()).collect();
            sink.borrow_mut().push(texts);
        })
        .detach()
    });
    seen
}

/// The outline follows the active tab: none for a `.txt` file, the
/// headings again when going back.
#[cfg(feature = "outline")]
#[gpui_kit::test]
fn outline_lists_the_active_tabs_headings(cx: &mut TestAppContext) {
    let file = TempFile::new("# A\n\n## B\n");
    let other = TempFile::named("notes.txt", "# not a heading\n");
    let window = open(cx, &file);
    let seen = watch_outline(window, cx);
    let main = workspace(window, cx).read_with(cx, |ws, _| ws.main.clone());
    cx.update_window(window.into(), |_, window, cx| {
        main.update(cx, |m, cx| m.open(other.0.clone(), window, cx));
        main.update(cx, |m, cx| m.activate(0, window, cx));
    })
    .unwrap();
    cx.run_until_parked();
    let seen = seen.borrow();
    assert_eq!(seen.first(), Some(&Vec::<String>::new()), "the .txt tab");
    assert_eq!(seen.last(), Some(&vec!["A".to_string(), "B".to_string()]));
}

/// A heading typed in Source shows in the outline once typing stops.
#[cfg(feature = "outline")]
#[gpui_kit::test]
fn outline_updates_after_an_edit(cx: &mut TestAppContext) {
    let file = TempFile::new("# A\n");
    let window = open(cx, &file);
    let seen = watch_outline(window, cx);
    for key in ["ctrl-2", "ctrl-end"] {
        cx.update_window(window.into(), |_, window, cx| window.press(key, cx))
            .unwrap();
    }
    cx.update_window(window.into(), |_, window, cx| window.input("\n# C\n", cx))
        .unwrap();
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
    assert_eq!(
        seen.borrow().last(),
        Some(&vec!["A".to_string(), "C".to_string()])
    );
}

/// B12: revealing a heading in Source puts the cursor there and gives the
/// editor the keyboard.
#[gpui_kit::test]
fn reveal_in_source_moves_the_cursor_and_focuses(cx: &mut TestAppContext) {
    let file = TempFile::new("# A\n\n## B\n");
    let window = open(cx, &file);
    let main = workspace(window, cx).read_with(cx, |ws, _| ws.main.clone());
    cx.update_window(window.into(), |_, window, cx| {
        window.press("ctrl-2", cx);
        // Keyboard elsewhere first: the reveal must bring it back.
        window.blur(cx);
        main.update(cx, |m, cx| m.reveal(5, window, cx));
        window.input("^", cx);
        window.press("ctrl-s", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(std::fs::read_to_string(&file.0).unwrap(), "# A\n\n^## B\n");
}

/// `Ctrl+Shift+G` switches the right dock to the git panel, and
/// `Ctrl+Alt+B` hides the whole dock.
#[cfg(all(feature = "outline", feature = "git"))]
#[gpui_kit::test]
fn right_dock_keys(cx: &mut TestAppContext) {
    let file = TempFile::new("# A\n");
    let window = open(cx, &file);
    let ws = workspace(window, cx);
    let shown = |key: &str, cx: &mut TestAppContext| {
        cx.update_window(window.into(), |_, window, cx| window.press(key, cx))
            .unwrap();
        ws.read_with(cx, |ws, cx| {
            let dock = ws.right.read(cx);
            (
                dock.is_panel_visible(panel_outline::PANEL_ID, cx),
                dock.is_panel_visible(panel_git::PANEL_ID, cx),
            )
        })
    };
    assert_eq!(shown("ctrl-shift-g", cx), (false, true));
    assert_eq!(shown("ctrl-alt-b", cx), (false, false));
    assert_eq!(shown("ctrl-alt-b", cx), (false, true), "reopens on git");
}

/// Fix 5: typing in a paragraph keeps the outline (no rebuild, nothing
/// sent), and its now stale offsets still reveal the right heading.
#[cfg(feature = "outline")]
#[gpui_kit::test]
fn typing_in_a_paragraph_keeps_the_outline(cx: &mut TestAppContext) {
    let text = "# A\n\npara\n\n## B\n";
    let b = text.find("## B").unwrap();
    let file = TempFile::new(text);
    let window = open(cx, &file);
    let main = workspace(window, cx).read_with(cx, |ws, _| ws.main.clone());
    cx.update_window(window.into(), |_, window, cx| {
        for key in ["ctrl-2", "ctrl-home", "down", "down"] {
            window.press(key, cx);
        }
    })
    .unwrap();
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
    let seen = watch_outline(window, cx);
    cx.update_window(window.into(), |_, window, cx| window.input("xxx", cx))
        .unwrap();
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
    assert!(
        seen.borrow().is_empty(),
        "outline resent: {:?}",
        seen.borrow()
    );
    cx.update_window(window.into(), |_, window, cx| {
        main.update(cx, |m, cx| m.reveal_heading(b, window, cx));
        window.input("^", cx);
        window.press("ctrl-s", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(
        std::fs::read_to_string(&file.0).unwrap(),
        "# A\n\nxxxpara\n\n^## B\n"
    );
}

/// F8 / Shift+F8 go to the next / previous lint problem, wrapping around
/// (the status bar's problem count does the same on click).
#[gpui_kit::test]
fn f8_goes_to_the_next_problem(cx: &mut TestAppContext) {
    let text = "^Line one\ntwo   \n# Head\n";
    assert_eq!(
        run(cx, text, &[Park, Key("f8")]),
        "Line one\ntwo^   \n# Head\n"
    );
    assert_eq!(
        run(cx, text, &[Park, Key("f8"), Key("f8")]),
        "Line one\ntwo   \n^# Head\n"
    );
    // Before the first: back to the last.
    assert_eq!(
        run(cx, text, &[Park, Key("shift-f8")]),
        "Line one\ntwo   \n^# Head\n"
    );
}

/// The status bar counts the active file's problems once linted.
#[gpui_kit::test]
fn status_bar_counts_the_problems(cx: &mut TestAppContext) {
    let file = TempFile::new("Line one\ntwo   \n# Head\n");
    let window = open(cx, &file);
    cx.run_until_parked();
    let count = cx
        .update_window(window.into(), |root, window, cx| {
            window.press("ctrl-2", cx); // Source: the file is linted there
            let ws = workspace_in(root, cx).read(cx);
            ws.main.read(cx).problem_count()
        })
        .unwrap();
    cx.run_until_parked();
    // No title first, trailing spaces, no blank line above the heading.
    assert_eq!(count.read_with(cx, |c, _| c.count()), Some(3));
}

/// After F8 the editor's pop-up shows the message of the problem jumped
/// to, not one a hover left; moving the cursor closes it.
#[gpui_kit::test]
fn f8_shows_the_message_of_the_problem(cx: &mut TestAppContext) {
    let file = TempFile::new("Line one\ntwo   \n# Head\n");
    let window = open(cx, &file);
    let press = |key: &str, cx: &mut TestAppContext| {
        cx.update_window(window.into(), |_, window, cx| window.press(key, cx))
            .unwrap();
    };
    press("ctrl-2", cx);
    cx.run_until_parked();
    let popup = |cx: &mut TestAppContext| {
        cx.update_window(window.into(), |root, _, cx| {
            let ws = workspace_in(root, cx).read(cx);
            let main = ws.main.read(cx);
            let editor = main.active_editor().unwrap().read(cx);
            editor
                .diagnostic_popover()
                .and_then(|d| d.code.clone())
                .map(|c| c.to_string())
        })
        .unwrap()
    };
    press("f8", cx);
    assert_eq!(popup(cx).as_deref(), Some("MD009/no-trailing-spaces"));
    press("f8", cx);
    cx.run_until_parked();
    assert_eq!(popup(cx).as_deref(), Some("MD022/blanks-around-headings"));
    // Moving the cursor closes it.
    press("right", cx);
    cx.run_until_parked();
    assert_eq!(popup(cx), None);
}

/// Switching modes shows the same place; back and forth, it does not move.
#[gpui_kit::test]
fn switching_modes_keeps_the_place(cx: &mut TestAppContext) {
    let mut text = String::from("# Title\n\n");
    // Lines that wrap, by different amounts.
    for i in 0..400 {
        let long = "word ".repeat(i % 7 * 30);
        text.push_str(&format!("- item {i}\n- next {i}\n\npara {i} {long}\n\n"));
    }
    let file = TempFile::new(&text);
    let window = open(cx, &file);
    let press = |key: &str, cx: &mut TestAppContext| {
        cx.update_window(window.into(), |_, window, cx| window.press(key, cx))
            .unwrap();
        // The frame that places the view, and the one after.
        for _ in 0..3 {
            cx.run_until_parked();
            cx.update_window(window.into(), |_, window, _| window.refresh())
                .unwrap();
        }
        cx.run_until_parked();
    };
    let main = workspace(window, cx).read_with(cx, |ws, _| ws.main.clone());
    // Source's first line on screen, and its cursor.
    let source = |cx: &mut TestAppContext| {
        main.read_with(cx, |main, cx| {
            let state = main.active_editor().unwrap().read(cx);
            (state.visible_row_range().unwrap().start, state.cursor())
        })
    };
    cx.run_until_parked();
    // Preview (never seen Source) -> Source.
    let target = text.find("para 200").unwrap();
    let line = text[..target].matches('\n').count();
    cx.update_window(window.into(), |_, window, cx| {
        main.update(cx, |m, cx| m.reveal(target, window, cx))
    })
    .unwrap();
    press("ctrl-2", cx);
    assert_eq!(source(cx), (line, 0));
    for _ in 0..3 {
        press("ctrl-1", cx);
        press("ctrl-2", cx);
        assert_eq!(source(cx), (line, 0));
    }
    // Bigger text, asked for in the Preview: Source's rows move.
    press("ctrl-1", cx);
    press("ctrl-=", cx);
    press("ctrl-=", cx);
    press("ctrl-2", cx);
    let (row, cursor) = source(cx);
    assert!(row.abs_diff(line) <= 2 && cursor == 0, "{row}, not {line}");
    // Source -> Preview -> Source, from the end: still at the end.
    press("ctrl-end", cx);
    let end = source(cx);
    assert!(end.0 > line);
    press("ctrl-1", cx);
    press("ctrl-2", cx);
    assert_eq!(source(cx), end);
    // The Preview moved: Source follows, the cursor does not.
    press("ctrl-1", cx);
    press("ctrl-home", cx);
    press("ctrl-2", cx);
    assert_eq!(source(cx), (0, end.1));
}

/// Presses the left button at `from` and releases it at `to`.
#[cfg(any(feature = "file-tree", feature = "git", feature = "terminal"))]
fn drag(
    from: gpui_kit::Point<gpui_kit::Pixels>,
    to: gpui_kit::Point<gpui_kit::Pixels>,
    cx: &mut gpui_kit::VisualTestContext,
) {
    use gpui_kit::{Modifiers, MouseButton};
    let none = Modifiers::none();
    cx.simulate_mouse_down(from, MouseButton::Left, none);
    // The first move starts the drag.
    for position in [from + (to - from) * 0.5, to] {
        cx.simulate_mouse_move(position, MouseButton::Left, none);
    }
    cx.simulate_mouse_up(to, MouseButton::Left, none);
    cx.run_until_parked();
}

/// The middle of a dock's resize strip: 2 px and the border inside its edge.
#[cfg(any(feature = "file-tree", feature = "git", feature = "terminal"))]
fn dock_edge(
    dock: &'static str,
    cx: &mut gpui_kit::VisualTestContext,
) -> gpui_kit::Point<gpui_kit::Pixels> {
    cx.run_until_parked();
    cx.debug_bounds(dock).unwrap().center()
}

/// Dragging a dock's edge resizes it, within limits; a double click on the
/// edge gives the default size back.
#[cfg(feature = "file-tree")]
#[gpui_kit::test]
fn dock_edges_resize(cx: &mut TestAppContext) {
    use gpui_kit::{MouseButton, VisualTestContext, point, px, size};
    let file = TempFile::new("# A\n");
    let window = open(cx, &file);
    let mut cx = VisualTestContext::from_window(window.into(), cx);
    cx.simulate_resize(size(px(1000.), px(600.)));
    let mut drag_to = |x: f32| {
        let from = dock_edge("resize-Left", &mut cx);
        drag(from, point(px(x), from.y), &mut cx);
        dock_edge("resize-Left", &mut cx).x
    };
    assert_eq!(drag_to(330.), px(327.));
    assert_eq!(drag_to(900.), px(397.), "at most 40% of the window");
    assert_eq!(drag_to(5.), px(137.), "at least 140 px");
    let at = dock_edge("resize-Left", &mut cx);
    cx.simulate_event(gpui_kit::MouseDownEvent {
        position: at,
        click_count: 2,
        button: MouseButton::Left,
        ..Default::default()
    });
    cx.simulate_event(gpui_kit::MouseUpEvent {
        position: at,
        click_count: 2,
        button: MouseButton::Left,
        ..Default::default()
    });
    assert_eq!(dock_edge("resize-Left", &mut cx).x, px(257.));
}

/// The right and bottom docks resize too; sizes are saved soon after, or
/// when quitting before that, and used at the next start.
#[cfg(all(feature = "git", feature = "terminal"))]
#[gpui_kit::test]
fn dock_sizes_are_saved(cx: &mut TestAppContext) {
    use gpui_kit::{VisualTestContext, point, px, size};
    let file = TempFile::new("# A\n");
    let state = file.0.with_file_name("state.json");
    let saved = |key: &str| {
        let text = std::fs::read_to_string(&state).unwrap_or_default();
        text.lines().find(|l| l.contains(key)).map(|l| {
            l.split(": ")
                .nth(1)
                .unwrap()
                .trim_end_matches([',', ' ', '}'])
                .to_string()
        })
    };
    std::fs::write(&state, "{ \"right_dock_size\": 300 }").unwrap();
    cx.update(|cx| cx.set_global(mdi_core::UiState::at(state.clone())));
    let window = open(cx, &file);
    let mut vcx = VisualTestContext::from_window(window.into(), cx);
    vcx.simulate_resize(size(px(1000.), px(600.)));

    let right = dock_edge("resize-Right", &mut vcx);
    assert_eq!(right.x, px(703.), "300 px, as saved");
    drag(right, point(px(750.), right.y), &mut vcx);
    assert_eq!(dock_edge("resize-Right", &mut vcx).x, px(753.));
    assert_eq!(saved("right").as_deref(), Some("300"), "not at each move");
    vcx.executor()
        .advance_clock(std::time::Duration::from_secs(1));
    vcx.run_until_parked();
    assert_eq!(saved("right").as_deref(), Some("250.0"));

    vcx.simulate_keystrokes("ctrl-j");
    let bottom = dock_edge("resize-Bottom", &mut vcx);
    // Up 60 px, from the default 240.
    drag(bottom, point(bottom.x, bottom.y - px(63.)), &mut vcx);
    let moved = bottom.y - dock_edge("resize-Bottom", &mut vcx).y;
    assert_eq!(moved, px(60.));
    assert_eq!(saved("bottom"), None);
    cx.quit();
    assert_eq!(saved("bottom").as_deref(), Some("300.0"));
    assert_eq!(saved("right").as_deref(), Some("250.0"));
}

/// Live mode shows the editor's cursor: a click there moves it, and Source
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
    let main = workspace(window, cx).read_with(cx, |ws, _| ws.main.clone());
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

/// The arrow keys move Live mode's cursor, and Source's with it; in the
/// Preview they only scroll.
#[gpui_kit::test]
fn live_keys_move_the_cursor(cx: &mut TestAppContext) {
    let file = TempFile::new("one **two**\n\n> a\n> b\n");
    let window = open(cx, &file);
    let main = workspace(window, cx).read_with(cx, |ws, _| ws.main.clone());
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

/// Live mode on `text`, with keys to press and text to type; then the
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
        let main = workspace(self.window, self.cx).read_with(self.cx, |ws, _| ws.main.clone());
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

/// `Alt+T`, then a key: the table's rows and columns, in Live and in Source.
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
        workspace(self.window, self.cx).read_with(self.cx, |ws, _| ws.main.clone())
    }

    /// What an input method does: `text` being composed, or `done`.
    fn compose(&mut self, text: &str, done: bool) {
        use gpui_kit::InputHandler as _;
        let main = self.main();
        self.cx
            .update_window(self.window.into(), |_, window, cx| {
                let input = main.update(cx, |main, cx| main.live_input(Default::default(), cx));
                let mut input = input.expect("Live takes text");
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
        main.read_with(self.cx, |m, _| m.shown_view().expect("Live is shown"))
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
            let mut input = input.expect("Live takes text");
            main.update(cx, |main, cx| main.toggle_live_lock(cx));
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

/// What Source selects is not what Live's typing replaces.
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

/// Locked, Live takes no edit, by any way; unlocked, it goes on where it was.
#[gpui_kit::test]
fn live_lock(cx: &mut TestAppContext) {
    let mut live = LiveMode::new("one **b**\n\n| a |\n|---|\n", cx);
    live.keys("end left left backspace");
    let text = live.text();
    live.keys("ctrl-shift-l");
    live.keys("backspace delete enter tab ctrl-z ctrl-y ctrl-x ctrl-v ctrl-b alt-t down");
    live.keys("alt-shift-f alt-shift-l ctrl-shift-] right");
    assert_eq!(live.typed("x"), text);
    // Of this tab's Live mode: the lock stays, Source is edited.
    live.keys("ctrl-2 ctrl-shift-l");
    let edited = live.typed("y");
    assert_ne!(edited, text);
    live.keys("ctrl-3");
    assert_eq!(live.typed("x"), edited);
    live.keys("ctrl-shift-l");
    assert_ne!(live.typed("x"), edited);
    // Typed at one place, in Source then here: one step.
    assert_eq!(live.keys("ctrl-z").replace('|', ""), text.replace('|', ""));
    // The edit from before the lock.
    let first = live.keys("ctrl-z").replace('|', "");
    assert_eq!(first, "one **b**\n\n a \n---\n");
}

/// The sections the main area tells the outline, the last one told first.
#[cfg(feature = "outline")]
fn watch_section(
    window: WindowHandle<Root>,
    cx: &mut TestAppContext,
) -> std::rc::Rc<std::cell::Cell<Option<usize>>> {
    let main = workspace(window, cx).read_with(cx, |ws, _| ws.main.clone());
    let seen = std::rc::Rc::<std::cell::Cell<Option<usize>>>::default();
    let (moved, listed) = (seen.clone(), seen.clone());
    cx.update(|cx| {
        cx.subscribe(&main, move |_, event: &mdi_core::SectionChanged, _| {
            moved.set(event.0)
        })
        .detach();
        cx.subscribe(&main, move |_, event: &mdi_core::OutlineChanged, _| {
            listed.set(event.section)
        })
        .detach();
    });
    seen
}

/// The outline is told the section of the cursor (Source) or of the scroll
/// position (Preview), also when the heading can't get to the top. (Real
/// keystrokes: `window.press` draws a frame first, which hides what is told
/// before the layout.)
#[cfg(feature = "outline")]
#[gpui_kit::test]
fn outline_follows_the_section(cx: &mut TestAppContext) {
    let para = "text\n\n".repeat(80);
    let text = format!("intro\n\n# A\n\n{para}# B\n\n{para}# C\n\nend\n");
    let file = TempFile::new(&text);
    let window = open(cx, &file);
    let main = workspace(window, cx).read_with(cx, |ws, _| ws.main.clone());
    let seen = watch_section(window, cx);
    let reveal = |heading: &str, cx: &mut TestAppContext| {
        let at = text.find(heading).unwrap();
        cx.update_window(window.into(), |_, window, cx| {
            main.update(cx, |m, cx| m.reveal(at, window, cx));
        })
        .unwrap();
        cx.run_until_parked();
        seen.get()
    };
    let press = |keys: &str, cx: &mut TestAppContext| {
        cx.simulate_keystrokes(window.into(), keys);
        cx.run_until_parked();
        seen.get()
    };
    cx.run_until_parked();
    // Preview.
    assert_eq!(reveal("# B", cx), Some(1));
    assert_eq!(reveal("# C", cx), Some(2), "too near the end for the top");
    assert_eq!(press("home", cx), None, "before the first heading");
    assert_eq!(press("end", cx), Some(1), "B is at the top");
    assert_eq!(press("up pagedown", cx), Some(1), "past the end and back");
    assert_eq!(reveal("# C", cx), Some(2));
    assert_eq!(press("pageup end", cx), Some(1), "C is not remembered");
    // Source.
    press("ctrl-2", cx);
    assert_eq!(press("ctrl-end", cx), Some(2));
    assert_eq!(reveal("# A", cx), Some(0));
    assert_eq!(press("up", cx), None);
}

/// All of it is on screen: a clicked heading, then `Home`.
#[cfg(feature = "outline")]
#[gpui_kit::test]
fn outline_section_of_a_short_file(cx: &mut TestAppContext) {
    let file = TempFile::new("# A\n\n# B\n");
    let window = open(cx, &file);
    let main = workspace(window, cx).read_with(cx, |ws, _| ws.main.clone());
    let seen = watch_section(window, cx);
    cx.run_until_parked();
    assert_eq!(seen.get(), Some(0));
    cx.update_window(window.into(), |_, window, cx| {
        main.update(cx, |m, cx| m.reveal(5, window, cx));
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(seen.get(), Some(1));
    cx.simulate_keystrokes(window.into(), "home");
    cx.run_until_parked();
    assert_eq!(seen.get(), Some(0));
}

/// Headings just typed: the section waits for the list it points into.
#[cfg(feature = "outline")]
#[gpui_kit::test]
fn outline_section_waits_for_the_list(cx: &mut TestAppContext) {
    let file = TempFile::new("# A\n\n# B\n");
    let window = open(cx, &file);
    let seen = watch_section(window, cx);
    cx.run_until_parked();
    cx.simulate_keystrokes(window.into(), "ctrl-2 ctrl-end");
    cx.run_until_parked();
    assert_eq!(seen.get(), Some(1));
    cx.update_window(window.into(), |_, window, cx| {
        window.press("ctrl-home", cx);
        window.input("# New\n\n", cx);
        window.press("ctrl-end", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert_ne!(seen.get(), Some(2), "the list has no third heading yet");
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
    assert_eq!(seen.get(), Some(2));
}

/// `"preview_colors"`: which markup the Preview colors.
#[gpui_kit::test]
fn preview_colors_follow_the_setting(cx: &mut TestAppContext) {
    use mdi_core::PreviewColors;
    let file = TempFile::new("# A\n");
    open(cx, &file);
    let shown = |setting, cx: &mut TestAppContext| {
        cx.update(|cx| {
            cx.global_mut::<Settings>().preview_colors = setting;
            main_area::preview_colors(cx)
        })
    };
    let all = shown(PreviewColors::All, cx);
    let each = [
        all.heading,
        all.bold,
        all.italic,
        all.strike,
        all.code,
        all.link,
        all.list_marker,
        all.table_header,
    ];
    assert!(each.iter().all(Option::is_some), "{all:?}");
    let headings = shown(PreviewColors::Headings, cx);
    assert_eq!(headings.heading, all.heading);
    assert_eq!((headings.bold, headings.link), (None, None));
    assert_eq!(shown(PreviewColors::None, cx), Default::default());
}

/// Opens `test.md` next to a second file, for the folder search.
#[cfg(feature = "search")]
fn open_with_second(
    cx: &mut TestAppContext,
    file: &TempFile,
    name: &str,
    text: &str,
) -> (WindowHandle<Root>, PathBuf) {
    let second = file.0.with_file_name(name);
    std::fs::write(&second, text).unwrap();
    (open(cx, file), second)
}

/// Presses keys and types text in `window`, letting timers and background
/// work finish after each step.
#[cfg(feature = "search")]
fn steps(window: WindowHandle<Root>, cx: &mut TestAppContext, steps: &[Step]) {
    for step in steps {
        cx.update_window(window.into(), |_, window, cx| match step {
            Key(key) => window.press(key, cx),
            Type(text) => window.input(text, cx),
            _ => {}
        })
        .unwrap();
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(200));
        cx.run_until_parked();
    }
}

/// `Ctrl+Shift+F`, words, `Enter`: the file opens with the match selected,
/// scrolled into view, and the editor has the keyboard.
#[cfg(feature = "search")]
#[gpui_kit::test]
fn folder_search_opens_the_match(cx: &mut TestAppContext) {
    let file = TempFile::new("# Title\n");
    let text = format!("{}a Needle b\r\n", "line\r\n".repeat(500));
    let (window, second) = open_with_second(cx, &file, "second.txt", &text);
    let keys = [Key("ctrl-shift-f"), Type("needle"), Key("enter")];
    steps(window, cx, &keys);
    let main = workspace(window, cx).read_with(cx, |ws, _| ws.main.clone());
    let rows = main.read_with(cx, |m, cx| {
        m.active_editor().unwrap().read(cx).visible_row_range()
    });
    assert!(rows.as_ref().unwrap().contains(&500), "{rows:?}");
    steps(window, cx, &[Type("^"), Key("ctrl-s")]);
    let saved = std::fs::read_to_string(second).unwrap();
    assert_eq!(saved, text.replace("Needle", "^"));
}

/// Another program changed an open file: the result is found, and opens, in
/// the text of its tab.
#[cfg(feature = "search")]
#[gpui_kit::test]
fn folder_search_in_a_file_changed_on_disk(cx: &mut TestAppContext) {
    let file = TempFile::new("one\ntwo needle\n");
    let (window, _) = open_with_second(cx, &file, "second.txt", "none\n");
    std::fs::write(&file.0, "new\nnew\nnew\none\ntwo needle\n").unwrap();
    let find = [
        Key("ctrl-2"),
        Key("ctrl-shift-f"),
        Type("needle"),
        Key("enter"),
        Type("^"),
    ];
    steps(window, cx, &find);
    let main = workspace(window, cx).read_with(cx, |ws, _| ws.main.clone());
    let text = main.read_with(cx, |m, cx| {
        m.active_editor().unwrap().read(cx).text().to_string()
    });
    assert_eq!(text, "one\ntwo ^\n");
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

/// The open file's unsaved text is searched, not what is on disk.
#[cfg(feature = "search")]
#[gpui_kit::test]
fn folder_search_reads_unsaved_text(cx: &mut TestAppContext) {
    let file = TempFile::new("old\n");
    let (window, second) = open_with_second(cx, &file, "second.txt", "none\n");
    let find = [
        Key("ctrl-2"),
        Key("ctrl-home"),
        Type("needle "),
        Key("ctrl-shift-f"),
        Type("needle"),
        Key("enter"),
        Type("^"),
        Key("ctrl-s"),
    ];
    steps(window, cx, &find);
    assert_eq!(std::fs::read_to_string(&file.0).unwrap(), "^ old\n");
    assert_eq!(std::fs::read_to_string(second).unwrap(), "none\n");
}

/// The key gives the panel the keyboard, then hides it; `Escape` and
/// `Ctrl+B` hide it too. The editor gets the keyboard back each time.
#[cfg(feature = "search")]
#[gpui_kit::test]
fn folder_search_gives_the_keyboard_back(cx: &mut TestAppContext) {
    for hide in ["ctrl-shift-f", "escape", "ctrl-b"] {
        let file = TempFile::new("a\n");
        let window = open(cx, &file);
        let keys = [
            Key("ctrl-2"),
            Key("ctrl-home"),
            Key("ctrl-shift-f"),
            Type("zz"),
            Key(hide),
            Type("^"),
            Key("ctrl-s"),
        ];
        steps(window, cx, &keys);
        assert_eq!(std::fs::read_to_string(&file.0).unwrap(), "^a\n", "{hide}");
    }
}

/// gpui-kit's own search in the Source: `Ctrl+F` finds, `Ctrl+H` shows the
/// replace field, and what is typed goes to the search, not the file.
#[gpui_kit::test]
fn find_and_replace_in_the_file(cx: &mut TestAppContext) {
    let file = TempFile::new("one two Two\n");
    let window = open(cx, &file);
    for (key, replace) in [("ctrl-f", false), ("ctrl-h", true)] {
        for step in [Key("ctrl-2"), Key(key), Type("two")] {
            cx.update_window(window.into(), |_, window, cx| match step {
                Key(key) => window.press(key, cx),
                Type(text) => window.input(text, cx),
                _ => {}
            })
            .unwrap();
            cx.run_until_parked();
        }
        let main = workspace(window, cx).read_with(cx, |ws, _| ws.main.clone());
        main.read_with(cx, |m, cx| {
            let editor = m.active_editor().unwrap().read(cx);
            let session = editor.search_session();
            assert_eq!(session.matcher.matched_ranges().len(), 2, "{key}");
            assert_eq!(session.replace_mode, replace, "{key}");
            assert_eq!(editor.text().to_string(), "one two Two\n");
        });
    }
}
