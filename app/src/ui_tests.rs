//! Keyboard tests on the real app: a headless window with the real
//! `Workspace` and keymap, a markdown file in a temp folder, simulated key
//! presses, then `Ctrl+S` and the file read back. So they check that each
//! key is bound and reaches its command, which the pure command tests in
//! `mdi_markdown` don't.
//!
//! `^` is the cursor (`|` is a table pipe).
//! The cursor is placed with real keys (`ctrl-home`, `down`, `right`).

mod disk;
mod dropped;
#[cfg(feature = "file-tree")]
mod files;
mod find;
mod folding;
#[cfg(feature = "git")]
mod git;
mod menus;
#[cfg(feature = "outline")]
mod outline;
mod session;
mod settings;
mod speech;
mod spelling;
mod tabs;
mod templates;
#[cfg(all(unix, feature = "terminal"))]
mod terminal;
mod visual;
mod windows;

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
        // As the app does with what it opens: on Windows the temporary folder
        // can have a short name (`RUNNER~1`).
        let dir = shared::path::canonical(&std::env::temp_dir()).join(format!(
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
    let window = start_opening(cx, file);
    cx.run_until_parked();
    window
}

/// [`open`], with `file` still being read.
fn start_opening(cx: &mut TestAppContext, file: &TempFile) -> WindowHandle<Root> {
    cx.update(|cx| {
        gpui_kit::init(cx);
        cx.set_global(Settings::default());
        crate::keymap::bind(cx);
    });
    let (root, path) = (file.0.parent().unwrap().to_path_buf(), file.0.clone());
    add_window(cx, root, Some(path))
}

fn add_window(cx: &mut TestAppContext, root: PathBuf, file: Option<PathBuf>) -> WindowHandle<Root> {
    cx.add_window(|window, cx| {
        let view = cx.new(|cx| Workspace::new(root, file, window, cx));
        Root::new(view, window, cx)
    })
}

/// Opens `input` (with `^` for the cursor) in Source mode, runs `steps`,
/// saves, and returns the file's text with `^` where the cursor is.
fn run(cx: &mut TestAppContext, input: &str, steps: &[Step]) -> String {
    let cursor = input.find('^').expect("no cursor in input");
    let file = TempFile::new(&input.replacen('^', "", 1));
    let window = open(cx, &file);

    let press = |key: &str, cx: &mut TestAppContext| at_once(window, cx, &[Key(key)]);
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

/// The editor's own commands, with their keys and from the palette, where
/// some have no key.
#[gpui_kit::test]
fn line_and_occurrence_commands(cx: &mut TestAppContext) {
    let from_palette = |cx: &mut TestAppContext, text, name| {
        let pick = [Key("f1"), Park, Type(name), Park, Key("enter"), Park];
        run(cx, text, &pick)
    };
    let text = "one\ntw^o\nthree\n";
    for (key, name, expected) in [
        ("alt-up", "move line up", "tw^o\none\nthree\n"),
        ("alt-down", "move line down", "one\nthree\ntw^o\n"),
        ("ctrl-shift-k", "delete line", "one\nth^ree\n"),
        ("", "copy line up", "one\ntw^o\ntwo\nthree\n"),
        ("", "copy line down", "one\ntwo\ntw^o\nthree\n"),
        ("ctrl-]", "indent source", "one\n  tw^o\nthree\n"),
    ] {
        if !key.is_empty() {
            assert_eq!(run(cx, text, &[Key(key)]), expected, "{key}");
            let undone = run(cx, text, &[Key(key), Key("ctrl-z")]);
            assert_eq!(undone.replace('^', ""), text.replace('^', ""), "{key}");
        }
        assert_eq!(from_palette(cx, text, name), expected, "{name}");
    }
    // Every cursor types.
    let typed = |cx: &mut TestAppContext, keys: &[&'static str]| {
        let mut steps: Vec<Step> = keys.iter().map(|key| Key(key)).collect();
        steps.push(Type("x"));
        run(cx, "a^b\nab\nab\n", &steps).replace('^', "")
    };
    assert_eq!(typed(cx, &["ctrl-d", "ctrl-d"]), "x\nx\nab\n");
    assert_eq!(typed(cx, &["ctrl-shift-d"]), "x\nx\nx\n");
    #[cfg(target_os = "linux")]
    assert_eq!(typed(cx, &["alt-shift-down"]), "axb\naxb\nab\n");
    let fixed = from_palette(cx, "# Title\n\nSome text^   \n", "fix lint problem");
    assert_eq!(fixed, "# Title\n\nSome text^\n");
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
    let press = |key: &str, cx: &mut TestAppContext| at_once(window, cx, &[Key(key)]);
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

/// The active file's text; `None` without a file, or while it is read.
fn active_text(window: WindowHandle<Root>, cx: &mut TestAppContext) -> Option<String> {
    let main = main_area(window, cx);
    main.read_with(cx, |m, cx| {
        m.active_editor()
            .map(|editor| editor.read(cx).text().to_string())
    })
}

/// Opens `path` as a click in the file tree does.
fn open_file(window: WindowHandle<Root>, cx: &mut TestAppContext, path: &std::path::Path) {
    in_main(window, cx, |m, window, cx| {
        m.open(path.to_path_buf(), window, cx)
    });
}

/// What is typed while a file is read goes nowhere, and can't be saved over
/// it; once read, it has the keyboard.
#[gpui_kit::test]
fn typing_while_a_file_loads(cx: &mut TestAppContext) {
    let file = TempFile::named("notes.txt", "a");
    let window = start_opening(cx, &file);
    assert_eq!(active_text(window, cx), None, "read in the background");
    at_once(window, cx, &[Type("x"), Key("ctrl-s")]);
    cx.run_until_parked();
    assert_eq!(std::fs::read_to_string(&file.0).unwrap(), "a");
    at_once(window, cx, &[Type("b"), Key("ctrl-s")]);
    cx.run_until_parked();
    assert_eq!(std::fs::read_to_string(&file.0).unwrap(), "ba");
}

/// A tab closed while its file is read doesn't come back.
#[gpui_kit::test]
fn closing_while_a_file_loads(cx: &mut TestAppContext) {
    let file = TempFile::named("notes.txt", "a");
    let other = TempFile::named("other.txt", "b");
    let window = open(cx, &file);
    open_file(window, cx, &other.0);
    assert_eq!(active_text(window, cx), None);
    at_once(window, cx, &[Key("ctrl-w")]);
    assert_eq!(active_text(window, cx).as_deref(), Some("a"));
    cx.run_until_parked();
    at_once(window, cx, &[Key("ctrl-tab")]);
    assert_eq!(active_text(window, cx).as_deref(), Some("a"), "one tab");
}

/// Files loading together, in any order: the last one asked is shown. The
/// tab the user goes to meanwhile stays.
#[gpui_kit::test(iterations = 20)]
fn loading_keeps_the_active_tab(cx: &mut TestAppContext) {
    let [a, b, c] = ["a", "b", "c"].map(|t| TempFile::named("notes.txt", t));
    let window = open(cx, &a);
    open_file(window, cx, &b.0);
    open_file(window, cx, &c.0);
    cx.run_until_parked();
    assert_eq!(active_text(window, cx).as_deref(), Some("c"));

    let [d, e] = ["d", "e"].map(|t| TempFile::named("notes.txt", t));
    open_file(window, cx, &d.0);
    open_file(window, cx, &e.0);
    at_once(window, cx, &[Key("ctrl-tab")]); // Around, to the first.
    cx.run_until_parked();
    assert_eq!(active_text(window, cx).as_deref(), Some("a"));
}

/// A file that can't be read leaves the tab shown before.
#[gpui_kit::test]
fn a_file_that_does_not_load(cx: &mut TestAppContext) {
    let [a, b] = ["a", "b"].map(|t| TempFile::named("notes.txt", t));
    let window = open(cx, &a);
    open_file(window, cx, &b.0);
    cx.run_until_parked();
    open_file(window, cx, &a.0);
    open_file(window, cx, &a.0.with_file_name("none.txt"));
    cx.run_until_parked();
    assert_eq!(active_text(window, cx).as_deref(), Some("a"));
    at_once(window, cx, &[Type("x"), Key("ctrl-s")]);
    cx.run_until_parked();
    assert_eq!(
        std::fs::read_to_string(&a.0).unwrap(),
        "xa",
        "has the keyboard"
    );
}

/// A file that can't be read, opened over one still being read: goes back to
/// that one, in whatever order they end.
#[gpui_kit::test(iterations = 20)]
fn a_file_that_does_not_load_over_a_loading_one(cx: &mut TestAppContext) {
    let [a, b] = ["a", "b"].map(|t| TempFile::named("notes.txt", t));
    let window = open(cx, &a);
    open_file(window, cx, &b.0);
    open_file(window, cx, &a.0.with_file_name("none.txt"));
    cx.run_until_parked();
    assert_eq!(active_text(window, cx).as_deref(), Some("b"));
}

/// Another spelling of an open file's path: its tab, not a second one.
#[gpui_kit::test]
fn one_tab_for_two_spellings(cx: &mut TestAppContext) {
    let file = TempFile::named("notes.txt", "a");
    let window = open(cx, &file);
    at_once(window, cx, &[Type("x")]);
    let folder = file.0.parent().unwrap();
    let other = folder.join("..").join(folder.file_name().unwrap());
    open_file(window, cx, &other.join("notes.txt"));
    cx.run_until_parked();
    assert_eq!(active_text(window, cx).as_deref(), Some("xa"));
}

/// The help palette opened while a file is read gives it the keyboard.
#[gpui_kit::test]
fn help_palette_while_a_file_loads(cx: &mut TestAppContext) {
    let file = TempFile::named("notes.txt", "a");
    let window = start_opening(cx, &file);
    at_once(window, cx, &[Key("f1")]);
    cx.run_until_parked();
    at_once(window, cx, &[Key("f1")]);
    cx.run_until_parked();
    at_once(window, cx, &[Type("b"), Key("ctrl-s")]);
    cx.run_until_parked();
    assert_eq!(std::fs::read_to_string(&file.0).unwrap(), "ba");
}

/// Presses and types `steps` with no background work run in between.
fn at_once(window: WindowHandle<Root>, cx: &mut TestAppContext, steps: &[Step]) {
    cx.update_window(window.into(), |_, window, cx| {
        for step in steps {
            match step {
                Key(key) => window.press(key, cx),
                Type(text) => window.input(text, cx),
                Park | Set(_) => unreachable!("not at once"),
            }
        }
    })
    .unwrap();
}

/// What is typed while a save runs is not in it, and is still unsaved
/// after it.
#[gpui_kit::test]
fn typing_during_a_save(cx: &mut TestAppContext) {
    let file = TempFile::named("notes.txt", "a");
    let window = open(cx, &file);
    let on_disk = || std::fs::read_to_string(&file.0).unwrap();
    at_once(window, cx, &[Type("b"), Key("ctrl-s")]);
    assert_eq!(on_disk(), "a", "written in the background");
    at_once(window, cx, &[Type("c")]);
    cx.run_until_parked();
    assert_eq!(on_disk(), "ba");
    at_once(window, cx, &[Key("ctrl-w")]);
    cx.run_until_parked();
    assert!(cx.has_pending_prompt(), "`c` is not saved");
    cx.simulate_prompt_answer("Save");
    cx.run_until_parked();
    assert_eq!(on_disk(), "bca");
}

/// Saves of a file are written in the order asked.
#[gpui_kit::test(iterations = 20)]
fn saves_are_in_order(cx: &mut TestAppContext) {
    let file = TempFile::named("notes.txt", "");
    let window = open(cx, &file);
    let save = Key("ctrl-s");
    let steps = [Type("a"), save, Type("b"), save, Type("c"), save];
    at_once(window, cx, &steps);
    cx.run_until_parked();
    assert_eq!(std::fs::read_to_string(&file.0).unwrap(), "abc");
    at_once(window, cx, &[Key("ctrl-w")]);
    cx.run_until_parked();
    assert!(!cx.has_pending_prompt(), "all is saved");
}

/// `Ctrl+W` during a save waits for it, then closes without asking.
#[gpui_kit::test]
fn closing_during_a_save(cx: &mut TestAppContext) {
    let file = TempFile::named("notes.txt", "a");
    let window = open(cx, &file);
    let main = main_area(window, cx);
    at_once(window, cx, &[Type("b"), Key("ctrl-s"), Key("ctrl-w")]);
    assert!(main.read_with(cx, |m, _| m.active_editor().is_some()));
    cx.run_until_parked();
    assert!(!cx.has_pending_prompt());
    assert!(main.read_with(cx, |m, _| m.active_editor().is_none()));
    assert_eq!(std::fs::read_to_string(&file.0).unwrap(), "ba");
}

/// Quitting during a save waits for it, and asks about what was typed since.
#[gpui_kit::test]
fn quitting_during_a_save(cx: &mut TestAppContext) {
    let file = TempFile::named("notes.txt", "a");
    let window = open(cx, &file);
    let steps = [Type("b"), Key("ctrl-s"), Type("c"), Key("ctrl-q")];
    at_once(window, cx, &steps);
    cx.run_until_parked();
    assert_eq!(std::fs::read_to_string(&file.0).unwrap(), "ba");
    assert!(cx.has_pending_prompt());
    cx.simulate_prompt_answer("Cancel");
    cx.run_until_parked();
}

/// A file changed by another program since it was read is not overwritten
/// without asking, by `Ctrl+S` nor when closing.
#[gpui_kit::test]
fn saving_a_file_changed_on_disk(cx: &mut TestAppContext) {
    let file = TempFile::named("notes.txt", "a");
    let window = open(cx, &file);
    let on_disk = || std::fs::read_to_string(&file.0).unwrap();
    std::fs::write(&file.0, "theirs").unwrap();
    at_once(window, cx, &[Type("b"), Key("ctrl-s")]);
    cx.run_until_parked();
    assert_eq!(on_disk(), "theirs");
    cx.simulate_prompt_answer("Cancel");
    cx.run_until_parked();
    assert_eq!(on_disk(), "theirs");

    at_once(window, cx, &[Key("ctrl-w")]);
    cx.run_until_parked();
    cx.simulate_prompt_answer("Save");
    cx.run_until_parked();
    cx.simulate_prompt_answer("Cancel");
    cx.run_until_parked();
    assert_eq!(on_disk(), "theirs");
    assert_eq!(active_text(window, cx).as_deref(), Some("ba"), "still open");

    // Two saves: asks once, the second one is over our own text.
    let save = Key("ctrl-s");
    at_once(window, cx, &[Type("c"), save, Type("d"), save]);
    cx.run_until_parked();
    cx.simulate_prompt_answer("Overwrite");
    cx.run_until_parked();
    assert!(!cx.has_pending_prompt());
    assert_eq!(on_disk(), "bcda");
}

/// A file that opens late doesn't take the keyboard from the search field,
/// even to select the match.
#[cfg(feature = "search")]
#[gpui_kit::test]
fn a_late_search_result_leaves_the_keyboard(cx: &mut TestAppContext) {
    let [a, b] = ["a", "a needle"].map(|t| TempFile::named("notes.txt", t));
    let window = open(cx, &a);
    let main = main_area(window, cx);
    cx.update_window(window.into(), |_, window, cx| {
        let found = mdi_core::OpenMatch {
            path: b.0.clone(),
            place: Some((0, 2..8)),
        };
        main.update(cx, |m, cx| m.open_match(found, window, cx));
        window.press("ctrl-shift-f", cx);
    })
    .unwrap();
    cx.run_until_parked();
    at_once(window, cx, &[Type("X")]);
    assert_eq!(active_text(window, cx).as_deref(), Some("a needle"));
    at_once(window, cx, &[Key("escape")]);
    cx.run_until_parked();
    at_once(window, cx, &[Type("X")]);
    assert_eq!(active_text(window, cx).as_deref(), Some("a X"), "selected");
}

/// Nor does a tab that closes once its save is done.
#[cfg(feature = "search")]
#[gpui_kit::test]
fn a_late_close_leaves_the_keyboard(cx: &mut TestAppContext) {
    let [a, b] = ["a", "b"].map(|t| TempFile::named("notes.txt", t));
    let window = open(cx, &a);
    open_file(window, cx, &b.0);
    cx.run_until_parked();
    let search = Key("ctrl-shift-f");
    let steps = [Type("x"), Key("ctrl-s"), Key("ctrl-w"), search];
    at_once(window, cx, &steps);
    cx.run_until_parked();
    at_once(window, cx, &[Type("X")]);
    assert_eq!(active_text(window, cx).as_deref(), Some("a"));
}

/// An undo in Visual mode waits for the next frame: another file opened before
/// it can still be saved.
#[gpui_kit::test]
fn saving_after_an_undo_and_another_file(cx: &mut TestAppContext) {
    let a = TempFile::new("a\n");
    let b = TempFile::named("notes.txt", "b");
    let window = open(cx, &a);
    at_once(window, cx, &[Key("ctrl-3")]);
    cx.run_until_parked();
    let main = main_area(window, cx);
    cx.update_window(window.into(), |_, window, cx| {
        // Not `press`, which draws a frame.
        window.dispatch_keystroke(gpui_kit::Keystroke::parse("ctrl-z").unwrap(), cx);
        main.update(cx, |m, cx| m.open(b.0.clone(), window, cx));
    })
    .unwrap();
    cx.run_until_parked();
    at_once(window, cx, &[Type("X"), Key("ctrl-s")]);
    cx.run_until_parked();
    assert_eq!(std::fs::read_to_string(&b.0).unwrap(), "Xb");
}

/// "Don't Save" is about the files named: what is typed in another tab with
/// the prompt open is asked about too.
#[gpui_kit::test]
fn quitting_asks_about_each_file(cx: &mut TestAppContext) {
    let [a, b] = ["a", "b"].map(|t| TempFile::named("notes.txt", t));
    let window = open(cx, &a);
    open_file(window, cx, &b.0);
    cx.run_until_parked();
    at_once(window, cx, &[Type("x"), Key("ctrl-q")]);
    cx.run_until_parked();
    assert!(cx.has_pending_prompt());
    at_once(window, cx, &[Key("ctrl-tab"), Type("y")]);
    cx.simulate_prompt_answer("Don't Save");
    cx.run_until_parked();
    assert!(cx.has_pending_prompt(), "the other file");
    cx.simulate_prompt_answer("Cancel");
    cx.run_until_parked();
}

/// "Save All" with two files changed on disk: asks for each, and stops at the
/// one not overwritten.
#[gpui_kit::test]
fn save_all_with_files_changed_on_disk(cx: &mut TestAppContext) {
    let [a, b] = ["a", "b"].map(|t| TempFile::named("notes.txt", t));
    let window = open(cx, &a);
    at_once(window, cx, &[Type("x")]);
    open_file(window, cx, &b.0);
    cx.run_until_parked();
    at_once(window, cx, &[Type("y")]);
    for file in [&a, &b] {
        std::fs::write(&file.0, "theirs").unwrap();
    }
    at_once(window, cx, &[Key("ctrl-q")]);
    cx.run_until_parked();
    for answer in ["Save All", "Overwrite", "Cancel"] {
        assert!(cx.has_pending_prompt(), "{answer}");
        cx.simulate_prompt_answer(answer);
        cx.run_until_parked();
    }
    assert!(!cx.has_pending_prompt());
    assert_eq!(std::fs::read_to_string(&a.0).unwrap(), "xa");
    assert_eq!(std::fs::read_to_string(&b.0).unwrap(), "theirs");
    assert_eq!(active_text(window, cx).as_deref(), Some("yb"), "still open");
}

/// `Ctrl+W` right after a `Ctrl+S` that fixes first: nothing is lost.
#[gpui_kit::test]
fn closing_while_fixing_on_save(cx: &mut TestAppContext) {
    let file = TempFile::new("#Title\n");
    let window = open(cx, &file);
    cx.update(|cx| cx.global_mut::<Settings>().lint.fix_on_save = true);
    let steps = [Key("ctrl-2"), Key("ctrl-end"), Type("x"), Key("ctrl-s")];
    at_once(window, cx, &steps);
    at_once(window, cx, &[Key("ctrl-w")]);
    cx.run_until_parked();
    if cx.has_pending_prompt() {
        cx.simulate_prompt_answer("Save");
        cx.run_until_parked();
    }
    let saved = std::fs::read_to_string(&file.0).unwrap();
    assert!(saved.contains("Title\nx"), "{saved:?}");
    assert_eq!(active_text(window, cx), None, "closed");
}

/// A file written again with the same text, or deleted, is saved without
/// asking.
#[gpui_kit::test]
fn saving_a_file_touched_or_deleted(cx: &mut TestAppContext) {
    let file = TempFile::named("notes.txt", "a");
    let window = open(cx, &file);
    let touched = std::fs::File::options().write(true).open(&file.0);
    let touched = touched.unwrap().set_modified(std::time::UNIX_EPOCH);
    touched.unwrap();
    for (typed, expected) in [("b", "ba"), ("c", "bca")] {
        at_once(window, cx, &[Type(typed), Key("ctrl-s")]);
        cx.run_until_parked();
        // Deleted: a moment, in case it was renamed.
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(100));
        cx.run_until_parked();
        assert!(!cx.has_pending_prompt());
        assert_eq!(std::fs::read_to_string(&file.0).unwrap(), expected);
        std::fs::remove_file(&file.0).unwrap();
    }
}

/// A save that fails keeps the tab open, its text unsaved.
#[gpui_kit::test]
fn closing_after_a_failed_save(cx: &mut TestAppContext) {
    let file = TempFile::named("notes.txt", "a");
    let window = open(cx, &file);
    let main = main_area(window, cx);
    // A folder in the file's place: it can't be replaced.
    std::fs::remove_file(&file.0).unwrap();
    std::fs::create_dir(&file.0).unwrap();
    at_once(window, cx, &[Type("b"), Key("ctrl-s"), Key("ctrl-w")]);
    cx.run_until_parked();
    assert!(cx.has_pending_prompt(), "still unsaved");
    cx.simulate_prompt_answer("Save");
    cx.run_until_parked();
    assert!(main.read_with(cx, |m, _| m.active_editor().is_some()));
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
    let press = |key: &str, cx: &mut TestAppContext| at_once(window, cx, &[Key(key)]);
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
    let press = |key: &str, cx: &mut TestAppContext| at_once(window, cx, &[Key(key)]);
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
    // Shown already: the key goes to its field first.
    assert_eq!(shown(Some("ctrl-shift-o"), cx), (true, false));
    assert_eq!(shown(Some("ctrl-shift-o"), cx), (false, false));
    assert_eq!(shown(Some("ctrl-`"), cx), (false, true));
    assert_eq!(shown(Some("ctrl-shift-o"), cx), (true, true));
}

/// The workspace in `window`.
fn workspace(window: WindowHandle<Root>, cx: &mut TestAppContext) -> gpui_kit::Entity<Workspace> {
    cx.update_window(window.into(), |root, _, cx| workspace_in(root, cx))
        .unwrap()
}

fn main_area(
    window: WindowHandle<Root>,
    cx: &mut TestAppContext,
) -> gpui_kit::Entity<main_area::MainArea> {
    workspace(window, cx).read_with(cx, |ws, _| ws.main.clone())
}

/// Changes the main area, with its window.
fn in_main<R>(
    window: WindowHandle<Root>,
    cx: &mut TestAppContext,
    change: impl FnOnce(
        &mut main_area::MainArea,
        &mut gpui_kit::Window,
        &mut gpui_kit::Context<main_area::MainArea>,
    ) -> R,
) -> R {
    let main = main_area(window, cx);
    cx.update_window(window.into(), |_, window, cx| {
        main.update(cx, |main, cx| change(main, window, cx))
    })
    .unwrap()
}

/// The workspace, inside an `update_window`.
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
    let main = main_area(window, cx);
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
    let main = main_area(window, cx);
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
    let main = main_area(window, cx);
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
    let main = main_area(window, cx);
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

/// The status bar shows the cursor's place in Source only, and the words of
/// prose, counted again after an edit.
#[gpui_kit::test]
fn status_bar_shows_position_and_words(cx: &mut TestAppContext) {
    let shown = |file: &TempFile, cx: &mut TestAppContext, steps: &[Step]| {
        let window = open(cx, file);
        at_once(window, cx, steps);
        cx.executor()
            .advance_clock(std::time::Duration::from_secs(1));
        cx.run_until_parked();
        cx.update_window(window.into(), |root, _, cx| {
            let ws = workspace_in(root, cx).read(cx);
            let info = ws.main.read(cx).file_info().read(cx);
            (info.position(), info.counts().map(|c| c.words))
        })
        .unwrap()
    };
    let file = TempFile::new("# Été one\n\ntwo\n");
    assert_eq!(shown(&file, cx, &[]), (None, Some(3)), "Visual");
    let steps = [Key("ctrl-2"), Key("ctrl-home"), Key("end")];
    assert_eq!(shown(&file, cx, &steps), (Some((1, 10)), Some(3)));
    let steps = [Key("ctrl-2"), Key("ctrl-end"), Type("four five")];
    assert_eq!(shown(&file, cx, &steps), (Some((4, 10)), Some(5)));
    let file = TempFile::named("a.json", "{}");
    assert_eq!(shown(&file, cx, &[Key("ctrl-end")]), (Some((1, 3)), None));
}

/// Of what is selected, in both modes; the line endings of the file.
#[gpui_kit::test]
fn what_is_selected_is_counted(cx: &mut TestAppContext) {
    let file = TempFile::new("\u{feff}one **two**\r\n\r\nthree\r\n");
    let window = open(cx, &file);
    let mut shown = |steps: &str| {
        session::keys(window, cx, steps);
        main_area(window, cx).read_with(cx, |m, cx| {
            let info = m.file_info().read(cx);
            let format = info.format().unwrap();
            assert!(format.crlf && format.bom);
            info.selected().map(|c| (c.words, c.chars))
        })
    };
    assert_eq!(shown("ctrl-2 ctrl-home"), None);
    assert_eq!(shown("shift-end"), Some((2, 11)));
    assert_eq!(shown("ctrl-3 ctrl-home"), None);
    assert_eq!(shown("ctrl-shift-right"), Some((1, 3)));
    assert_eq!(shown("ctrl-a").unwrap().0, 3);
    assert_eq!(shown("ctrl-1 ctrl-a").unwrap().0, 3, "locked");
    assert_eq!(shown("ctrl-2 ctrl-home"), None);
}

/// After F8 the editor's pop-up shows the message of the problem jumped
/// to, not one a hover left; moving the cursor closes it.
#[gpui_kit::test]
fn f8_shows_the_message_of_the_problem(cx: &mut TestAppContext) {
    let file = TempFile::new("Line one\ntwo   \n# Head\n");
    let window = open(cx, &file);
    let press = |key: &str, cx: &mut TestAppContext| at_once(window, cx, &[Key(key)]);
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
    let main = main_area(window, cx);
    // Source's first line on screen, and its cursor.
    let source = |cx: &mut TestAppContext| {
        main.read_with(cx, |main, cx| {
            let state = main.active_editor().unwrap().read(cx);
            (state.visible_row_range().unwrap().start, state.cursor())
        })
    };
    cx.run_until_parked();
    // Visual (never seen Source) -> Source.
    let target = text.find("para 200").unwrap();
    let line = text[..target].matches('\n').count();
    in_main(window, cx, |m, window, cx| m.reveal(target, window, cx));
    press("ctrl-2", cx);
    assert_eq!(source(cx), (line, 0));
    for _ in 0..3 {
        press("ctrl-1", cx);
        press("ctrl-2", cx);
        assert_eq!(source(cx), (line, 0));
    }
    // Bigger text, asked for in Visual: Source's rows move.
    press("ctrl-1", cx);
    press("ctrl-=", cx);
    press("ctrl-=", cx);
    press("ctrl-2", cx);
    let (row, cursor) = source(cx);
    assert!(row.abs_diff(line) <= 2 && cursor == 0, "{row}, not {line}");
    // Source -> Visual -> Source, from the end: still at the end.
    press("ctrl-end", cx);
    let end = source(cx);
    assert!(end.0 > line);
    press("ctrl-1", cx);
    press("ctrl-2", cx);
    assert_eq!(source(cx), end);
    // The view moved: Source follows, the cursor does not.
    press("ctrl-1", cx);
    press("ctrl-home", cx);
    press("ctrl-2", cx);
    assert_eq!(source(cx), (0, end.1));
}

/// Presses the left button at `from` and releases it at `to`.
#[cfg(any(feature = "file-tree", all(feature = "git", feature = "terminal")))]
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
#[cfg(any(feature = "file-tree", all(feature = "git", feature = "terminal")))]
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

/// The sections the main area tells the outline, the last one told first.
#[cfg(feature = "outline")]
fn watch_section(
    window: WindowHandle<Root>,
    cx: &mut TestAppContext,
) -> std::rc::Rc<std::cell::Cell<Option<usize>>> {
    let main = main_area(window, cx);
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

/// A dock draws its panel again only when it changed: it must see that.
#[cfg(feature = "outline")]
#[gpui_kit::test]
fn a_panel_kept_from_the_last_frame_follows(cx: &mut TestAppContext) {
    let file = TempFile::new("# A\n");
    let window = open(cx, &file);
    let rows = |cx: &mut TestAppContext| {
        session::draw(window, cx);
        let mut cx = gpui_kit::VisualTestContext::from_window(window.into(), cx);
        let rows = ["outline-heading-0", "outline-heading-1"];
        rows.map(|row| cx.debug_bounds(row).is_some())
    };
    if rows(cx) == [false, false] {
        session::keys(window, cx, "ctrl-shift-o");
    }
    assert_eq!(rows(cx), [true, false]);
    session::keys(window, cx, "ctrl-2 ctrl-home");
    cx.simulate_input(window.into(), "# B\n\n");
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(1));
    assert_eq!(rows(cx), [true, true]);
}

/// The outline is told the section of the cursor (Source) or of the scroll
/// position (Visual), also when the heading can't get to the top. (Real
/// keystrokes: `window.press` draws a frame first, which hides what is told
/// before the layout.)
#[cfg(feature = "outline")]
#[gpui_kit::test]
fn outline_follows_the_section(cx: &mut TestAppContext) {
    let para = "text\n\n".repeat(80);
    let text = format!("intro\n\n# A\n\n{para}# B\n\n{para}# C\n\nend\n");
    let file = TempFile::new(&text);
    let window = open(cx, &file);
    let main = main_area(window, cx);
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
    // Visual.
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
    let window = start_opening(cx, &file);
    let main = main_area(window, cx);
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

/// `"visual_colors"`: which markup Visual colors.
#[gpui_kit::test]
fn visual_colors_follow_the_setting(cx: &mut TestAppContext) {
    use mdi_core::VisualColors;
    let file = TempFile::new("# A\n");
    open(cx, &file);
    let shown = |setting, cx: &mut TestAppContext| {
        cx.update(|cx| {
            cx.global_mut::<Settings>().visual_colors = setting;
            main_area::visual_colors(cx)
        })
    };
    let all = shown(VisualColors::All, cx);
    let each = [
        all.heading,
        all.bold,
        all.italic,
        all.strike,
        all.code,
        all.link,
        all.list_marker,
        all.table_header,
        all.alerts.map(|a| a.note),
    ];
    assert!(each.iter().all(Option::is_some), "{all:?}");
    let headings = shown(VisualColors::Headings, cx);
    assert_eq!(headings.heading, all.heading);
    assert_eq!((headings.bold, headings.link), (None, None));
    // Not markup: the block read aloud.
    let spoken = all.spoken;
    let none = main_area::markdown_view::MarkupColors {
        spoken,
        ..Default::default()
    };
    assert_eq!(shown(VisualColors::None, cx), none);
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
        at_once(window, cx, &[*step]);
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
    let main = main_area(window, cx);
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
    let main = main_area(window, cx);
    let text = main.read_with(cx, |m, cx| {
        m.active_editor().unwrap().read(cx).text().to_string()
    });
    assert_eq!(text, "one\ntwo ^\n");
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

/// `Ctrl+Shift+H`, the words, `Tab`, the new text, `Enter`: the open file
/// changes in its editor, not saved, and undo works; the other on disk, once
/// agreed to.
#[cfg(feature = "search")]
#[gpui_kit::test]
fn folder_replace(cx: &mut TestAppContext) {
    let file = TempFile::new("a needle, needle\n");
    let (window, second) = open_with_second(cx, &file, "second.txt", "Needle\r\nneedle\nb");
    let on_disk = |path: &PathBuf| std::fs::read_to_string(path).unwrap();
    let ask = [
        Key("ctrl-2"),
        Key("ctrl-shift-h"),
        Type("needle"),
        Key("tab"),
        Type("pin"),
        Key("enter"),
    ];
    steps(window, cx, &ask);
    assert!(cx.has_pending_prompt(), "no undo for the closed file");
    cx.simulate_prompt_answer("Cancel");
    cx.run_until_parked();
    assert_eq!(active_text(window, cx).unwrap(), "a needle, needle\n");
    assert_eq!(on_disk(&second), "Needle\r\nneedle\nb");

    steps(window, cx, &[Key("enter")]);
    cx.simulate_prompt_answer("Replace");
    cx.run_until_parked();
    assert_eq!(active_text(window, cx).unwrap(), "a pin, pin\n");
    assert_eq!(on_disk(&file.0), "a needle, needle\n", "not saved");
    assert_eq!(on_disk(&second), "Needle\r\npin\nb", "only that changes");

    // Nothing is left to replace, in particular not the new text.
    steps(window, cx, &[Key("enter")]);
    assert!(!cx.has_pending_prompt());
    // Out of replacing, then out of the panel: the editor has the keyboard.
    steps(window, cx, &[Key("escape"), Key("escape"), Key("ctrl-z")]);
    assert_eq!(active_text(window, cx).unwrap(), "a needle, needle\n");
}

/// Only open files: no question, as undo works. A match left out stays, and
/// so does a file edited since the search.
#[cfg(feature = "search")]
#[gpui_kit::test]
fn folder_replace_leaves_out(cx: &mut TestAppContext) {
    let file = TempFile::new("needle needle needle\n");
    let window = open(cx, &file);
    let keys = [
        Key("ctrl-2"),
        Key("ctrl-shift-h"),
        Type("needle"),
        Key("tab"),
    ];
    steps(window, cx, &keys);
    let click = |what: &'static str, cx: &mut TestAppContext| {
        let mut cx = gpui_kit::VisualTestContext::from_window(window.into(), cx);
        let at = cx.debug_bounds(what).expect(what).center();
        cx.simulate_click(at, gpui_kit::Modifiers::none());
        cx.run_until_parked();
    };
    click("include-0-Some(1)", cx);
    steps(window, cx, &[Key("ctrl-shift-h"), Type("x"), Key("enter")]);
    assert!(!cx.has_pending_prompt());
    assert_eq!(active_text(window, cx).unwrap(), "x needle x\n");

    // Searched again, then edited.
    let keys = [
        Key("ctrl-shift-f"),
        Key("end"),
        Key("backspace"),
        Type("e"),
        Key("tab"),
    ];
    steps(window, cx, &keys);
    let main = main_area(window, cx);
    let editor = main.read_with(cx, |m, _| m.active_editor().unwrap().clone());
    cx.update_window(window.into(), |_, window, cx| {
        editor.update(cx, |state, cx| state.replace("new ", window, cx))
    })
    .unwrap();
    let edited = active_text(window, cx).unwrap();
    steps(window, cx, &[Key("enter")]);
    assert_eq!(active_text(window, cx).unwrap(), edited);

    // Once more, now in its present text.
    let keys = [
        Key("ctrl-shift-f"),
        Key("backspace"),
        Type("e"),
        Key("tab"),
        Key("enter"),
    ];
    steps(window, cx, &keys);
    let replaced = edited.replace("needle", "x");
    assert_eq!(active_text(window, cx).unwrap(), replaced);
}

/// A closed file changed after the list was made is left alone.
#[cfg(feature = "search")]
#[gpui_kit::test]
fn folder_replace_skips_a_file_changed_since(cx: &mut TestAppContext) {
    let file = TempFile::new("none\n");
    let (window, second) = open_with_second(cx, &file, "second.txt", "a needle\n");
    let keys = [
        Key("ctrl-shift-h"),
        Type("needle"),
        Key("tab"),
        Key("enter"),
    ];
    steps(window, cx, &keys);
    std::fs::write(&second, "needle, changed\n").unwrap();
    cx.simulate_prompt_answer("Replace");
    cx.run_until_parked();
    let text = std::fs::read_to_string(second).unwrap();
    assert_eq!(text, "needle, changed\n");
}

/// Hidden from its second field, the search gives the keyboard back too.
#[cfg(feature = "search")]
#[gpui_kit::test]
fn hidden_from_the_replace_field(cx: &mut TestAppContext) {
    let file = TempFile::new("a\n");
    let window = open(cx, &file);
    let keys = [
        Key("ctrl-2"),
        Key("ctrl-home"),
        Key("ctrl-shift-h"),
        Type("zz"),
        Key("tab"),
        Type("yy"),
        Key("ctrl-b"),
        Type("^"),
    ];
    steps(window, cx, &keys);
    assert_eq!(active_text(window, cx).unwrap(), "^a\n");
}

/// Leaving while files are written: once they all are.
#[cfg(feature = "search")]
#[gpui_kit::test(iterations = 20)]
fn leaving_while_replacing(cx: &mut TestAppContext) {
    let file = TempFile::new("needle\n");
    let (window, second) = open_with_second(cx, &file, "second.txt", "a needle\n");
    let keys = [
        Key("ctrl-2"),
        Key("ctrl-shift-h"),
        Type("needle"),
        Key("tab"),
        Type("pin"),
        Key("enter"),
    ];
    steps(window, cx, &keys);
    cx.simulate_prompt_answer("Replace");
    // The open file first, then the other.
    while active_text(window, cx).unwrap() != "pin\n" {
        assert!(cx.executor().tick());
    }
    in_main(window, cx, |main, window, cx| {
        main.before_leaving(window, cx, |_, _, _| {})
    });
    while !cx.has_pending_prompt() {
        assert!(cx.executor().tick());
    }
    assert_eq!(std::fs::read_to_string(second).unwrap(), "a pin\n");
}

/// The second key of a shortcut can come long after the first (which has a
/// character, as from a real keyboard: only then does GPUI give up).
#[gpui_kit::test]
fn the_second_key_can_wait(cx: &mut TestAppContext) {
    let file = TempFile::new("| a |\n|---|\n| b |\n");
    let window = open(cx, &file);
    let keys = ["ctrl-2", "ctrl-home", "alt-t->t"].map(Key);
    for key in keys {
        at_once(window, cx, &[key]);
        cx.run_until_parked();
    }
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(20));
    cx.run_until_parked();
    at_once(window, cx, &[Key("right")]);
    cx.run_until_parked();
    let text = active_text(window, cx).unwrap();
    assert!(text.lines().all(|l| l.matches('|').count() == 3), "{text}");
}

/// gpui-kit's own search in the Source: `Ctrl+F` finds, `Ctrl+H` shows the
/// replace field, and what is typed goes to the search, not the file.
#[gpui_kit::test]
fn find_and_replace_in_the_file(cx: &mut TestAppContext) {
    let file = TempFile::new("one two Two\n");
    let window = open(cx, &file);
    for (key, replace) in [("ctrl-f", false), ("ctrl-h", true)] {
        for step in [Key("ctrl-2"), Key(key), Type("two")] {
            at_once(window, cx, &[step]);
            cx.run_until_parked();
        }
        let main = main_area(window, cx);
        main.read_with(cx, |m, cx| {
            let editor = m.active_editor().unwrap().read(cx);
            let session = editor.search_session();
            assert_eq!(session.matcher.matched_ranges().len(), 2, "{key}");
            assert_eq!(session.replace_mode, replace, "{key}");
            assert_eq!(editor.text().to_string(), "one two Two\n");
        });
    }
}

/// `Ctrl+/`, by the file's language; again takes it away.
#[gpui_kit::test]
fn toggle_comment(cx: &mut TestAppContext) {
    for (name, text, commented) in [
        ("a.md", "- one\n- two\n", "<!-- - one -->\n- two\n"),
        ("a.toml", "a = 1\nb = 2\n", "# a = 1\nb = 2\n"),
        ("a.yml", "  a: 1\nb: 2\n", "  # a: 1\nb: 2\n"),
        ("a.jsonc", "{\n}\n", "// {\n}\n"),
        ("a.sh", "ls\n", "# ls\n"),
        ("a.py", "a\n", "# a\n"),
        ("a.rs", "a\n", "// a\n"),
        ("a.js", "a\n", "// a\n"),
        ("a.ts", "a\n", "// a\n"),
        ("a.html", "a\n", "<!-- a -->\n"),
        ("a.css", "a\n", "/* a */\n"),
        ("a.c", "a\n", "// a\n"),
        // It has none.
        ("a.txt", "a\n", "a\n"),
    ] {
        let file = TempFile::named(name, text);
        let window = session::window(cx, &file, true);
        session::keys(window, cx, "ctrl-2 ctrl-home ctrl-/");
        assert_eq!(active_text(window, cx).unwrap(), commented, "{name}");
        session::keys(window, cx, "ctrl-/");
        assert_eq!(active_text(window, cx).unwrap(), text, "{name}");
    }
}

/// What the language brings is kept out of prose, and closes nothing.
#[gpui_kit::test]
fn typed_as_it_is(cx: &mut TestAppContext) {
    assert_eq!(run(cx, "[^]", &[Key("enter")]), "[\n^]");
    assert_eq!(run(cx, "a ^", &[Type("(")]), "a (^");
    let file = TempFile::named("a.json", "");
    let window = session::window(cx, &file, true);
    for typed in ["{", "\"", "'"] {
        cx.simulate_input(window.into(), typed);
    }
    assert_eq!(active_text(window, cx).unwrap(), "{\"'");
}

/// The grammars built in: a file of theirs has several colors.
#[gpui_kit::test]
fn colors_by_language(cx: &mut TestAppContext) {
    use gpui_kit::component::{ActiveTheme as _, highlighter::SyntaxHighlighter, input::Rope};
    cx.update(gpui_kit::init);
    for (name, text) in [
        ("a.json", "{ \"a\": 1, \"b\": \"c\" }\n"),
        ("a.toml", "# note\n[a]\nb = \"c\"\nd = 1\n"),
        ("a.yml", "# note\na: \"b\"\nc: 1\n"),
        ("a.html", "<!-- note -->\n<p class=\"a\">b</p>\n"),
        ("a.css", "/* note */\np { color: red; top: 1px; }\n"),
        ("a.js", "// note\nconst a = \"b\" + 1;\n"),
        ("a.py", "# note\ndef a():\n    return \"b\"\n"),
        ("a.c", "// note\nint a(void) { return 1; }\n"),
        ("a.rs", "// note\nfn a() -> &str { \"b\" }\n"),
        ("a.sh", "# note\nif true; then echo \"b\"; fi\n"),
    ] {
        let language = shared::file_kind::language(std::path::Path::new(name));
        let mut colors = SyntaxHighlighter::new(language);
        assert!(colors.update(None, &Rope::from(text), None), "{name}");
        let styles = cx.update(|cx| {
            let theme = cx.theme().highlight_theme.clone();
            colors.styles(&(0..text.len()), &*theme)
        });
        let mut found: Vec<_> = styles.iter().filter_map(|(_, style)| style.color).collect();
        found.dedup();
        assert!(found.len() > 2, "{name}: {found:?}");
    }
}
