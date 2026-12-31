//! A folder opened again is as it was left.

use gpui_kit::VisualTestContext;
use mdi_core::{DefaultMode, TabState, UiState};

use super::*;

/// The folder of `file` in a window, `file` itself opened or not, with what
/// is remembered kept in the folder.
pub(super) fn window(cx: &mut TestAppContext, file: &TempFile, open: bool) -> WindowHandle<Root> {
    let root = file.0.parent().unwrap().to_path_buf();
    let state = root.join(".state").join("state.json");
    cx.update(|cx| {
        if !cx.has_global::<UiState>() {
            gpui_kit::init(cx);
            cx.set_global(Settings::default());
            cx.set_global(UiState::at(state));
            crate::keymap::bind(cx);
        }
    });
    let path = open.then(|| file.0.clone());
    let window = add_window(cx, root, path);
    draw(window, cx);
    window
}

pub(super) fn draw(window: WindowHandle<Root>, cx: &mut TestAppContext) {
    for _ in 0..3 {
        cx.run_until_parked();
        cx.update_window(window.into(), |_, window, cx| window.draw(cx).clear(cx))
            .unwrap();
    }
    cx.run_until_parked();
}

pub(super) fn keys(window: WindowHandle<Root>, cx: &mut TestAppContext, keys: &str) {
    for key in keys.split(' ') {
        // `press` draws before the key's effects: Visual would not scroll.
        cx.simulate_keystrokes(window.into(), key);
        draw(window, cx);
    }
}

fn open_file(window: WindowHandle<Root>, cx: &mut TestAppContext, path: &std::path::Path) {
    super::open_file(window, cx, path);
    draw(window, cx);
}

/// As when quitting.
fn save(window: WindowHandle<Root>, cx: &mut TestAppContext) {
    let workspace = workspace(window, cx);
    workspace.update(cx, |ws, cx| ws.save_session(cx));
}

fn session(window: WindowHandle<Root>, cx: &mut TestAppContext) -> (Vec<TabState>, usize) {
    main_area(window, cx).read_with(cx, |m, cx| m.session(cx))
}

fn names(tabs: &[TabState]) -> Vec<&str> {
    let names = tabs.iter().map(|t| t.path.file_name()?.to_str());
    names.map(Option::unwrap).collect()
}

const LINES: usize = 400;

/// Tabs in their order, the active one, each one's cursor and scroll,
/// also in tabs not looked at in between.
#[gpui_kit::test]
fn tabs_come_back(cx: &mut TestAppContext) {
    let file = TempFile::named("a.md", &"para\n\n".repeat(LINES));
    let [b, c] = ["b.txt", "c.md"].map(|name| file.0.with_file_name(name));
    std::fs::write(&b, "line\n".repeat(LINES)).unwrap();
    std::fs::write(&c, "para\n\n".repeat(LINES)).unwrap();
    let first = window(cx, &file, true);
    // Not at the end: unlocked, it has a line more there, for the cursor.
    keys(first, cx, &format!("ctrl-3 ctrl-end{}", " up".repeat(80)));
    open_file(first, cx, &b);
    // Mid-screen: scrolling only to the cursor would not show the same.
    keys(first, cx, &format!("ctrl-end{} right", " up".repeat(12)));
    open_file(first, cx, &c);
    keys(first, cx, "ctrl-1 end");
    keys(first, cx, "ctrl-shift-tab");
    let before = session(first, cx);
    assert_eq!(names(&before.0), ["a.md", "b.txt", "c.md"]);
    assert_eq!(before.1, 1);
    assert!(before.0.iter().all(|t| t.top > 200), "{before:?}");
    save(first, cx);

    let again = window(cx, &file, false);
    assert_eq!(
        session(again, cx),
        before,
        "not shown yet, but the active one"
    );
    // The active tab has the keyboard, and is really there.
    let main = main_area(again, cx);
    let rows = main.read_with(cx, |m, cx| {
        m.active_editor().unwrap().read(cx).visible_row_range()
    });
    assert_eq!(rows.unwrap().start, before.0[1].top);
    keys(again, cx, "ctrl-tab ctrl-tab");
    let shown = session(again, cx);
    assert_eq!((&shown.0, shown.1), (&before.0, 0), "each one shown");
    keys(again, cx, "ctrl-tab x");
    let at = before.0[1].selection.start;
    let text = active_text(again, cx).unwrap();
    assert_eq!(&text[at..at + 1], "x");
}

/// Whatever a tab was, it comes back as `"default_mode"` says.
#[gpui_kit::test]
fn tabs_come_back_in_the_default_mode(cx: &mut TestAppContext) {
    let file = TempFile::named("a.md", "one\ntwo\n");
    let first = window(cx, &file, true);
    for (default, left_in, visual, typed) in [
        (DefaultMode::Locked, "ctrl-2", true, false),
        (DefaultMode::Visual, "ctrl-2", true, true),
        (DefaultMode::Source, "ctrl-3", false, true),
    ] {
        keys(first, cx, left_in);
        save(first, cx);
        cx.update(|cx| cx.global_mut::<Settings>().default_mode = default);
        let again = window(cx, &file, false);
        let lock = VisualTestContext::from_window(again.into(), cx).debug_bounds("lock");
        assert_eq!(lock.is_some(), visual, "{default:?}");
        keys(again, cx, "x");
        let text = active_text(again, cx).unwrap();
        assert_eq!(text.contains('x'), typed, "{default:?}");
    }
}

/// Only Visual goes to a link's `#part`: the file opens in it.
#[gpui_kit::test]
fn a_link_to_a_part_opens_in_visual(cx: &mut TestAppContext) {
    let link = format!("[{}](u.md#part)\n", "word ".repeat(12));
    let file = TempFile::named("a.md", &link);
    let target = format!("# One\n\n{}# Part\n\n{0}", "para\n\n".repeat(LINES));
    std::fs::write(file.0.with_file_name("u.md"), target).unwrap();
    let window = window(cx, &file, false);
    cx.update(|cx| cx.global_mut::<Settings>().default_mode = DefaultMode::Source);
    open_file(window, cx, &file.0);
    keys(window, cx, "ctrl-1");
    // In the text, which is centred.
    let mut visual = VisualTestContext::from_window(window.into(), cx);
    let top = visual.debug_bounds("close-a.md").unwrap().bottom();
    let at = gpui_kit::point(gpui_kit::px(700.), top + gpui_kit::px(40.));
    visual.simulate_click(at, gpui_kit::Modifiers::none());
    draw(window, cx);
    let (tabs, active) = session(window, cx);
    assert_eq!((names(&tabs), active), (vec!["a.md", "u.md"], 1));
    assert!(tabs[1].top >= LINES, "{}", tabs[1].top);
    let mut visual = VisualTestContext::from_window(window.into(), cx);
    assert!(visual.debug_bounds("lock").is_some());
    // Already open, in Source and elsewhere: there too.
    keys(window, cx, "ctrl-2 ctrl-home ctrl-tab");
    assert_eq!(session(window, cx).1, 0);
    let mut visual = VisualTestContext::from_window(window.into(), cx);
    visual.simulate_click(at, gpui_kit::Modifiers::none());
    draw(window, cx);
    let (tabs, active) = session(window, cx);
    assert_eq!((tabs.len(), active), (2, 1));
    assert!(tabs[1].top >= LINES, "{}", tabs[1].top);
}

/// A file gone is left out without a word, a shorter one opens at its end,
/// and the file asked for is the one shown.
#[gpui_kit::test]
fn files_changed_meanwhile(cx: &mut TestAppContext) {
    let file = TempFile::named("a.md", "a\n");
    let [b, c] = ["b.txt", "c.txt"].map(|name| file.0.with_file_name(name));
    std::fs::write(&b, "line\n".repeat(LINES)).unwrap();
    std::fs::write(&c, "c").unwrap();
    let first = window(cx, &file, true);
    open_file(first, cx, &b);
    keys(first, cx, "ctrl-end");
    open_file(first, cx, &c);
    save(first, cx);
    std::fs::write(&b, "\u{e9}").unwrap();
    std::fs::remove_file(&c).unwrap();

    let again = window(cx, &file, false);
    let (tabs, active) = session(again, cx);
    assert_eq!((names(&tabs), active), (vec!["a.md", "b.txt"], 1));
    assert_eq!(tabs[1].selection, 2..2);

    let again = window(cx, &file, true);
    let (tabs, active) = session(again, cx);
    assert_eq!((names(&tabs), active), (vec!["a.md", "b.txt"], 0));
}

/// Without quitting (a crash): a tab opened is saved soon after. Typing
/// alone writes nothing.
// It closes the left dock, which needs a panel.
#[cfg(any(feature = "file-tree", feature = "search"))]
#[gpui_kit::test]
fn saved_soon_after_a_change(cx: &mut TestAppContext) {
    let file = TempFile::named("a.txt", "a\n");
    let first = window(cx, &file, true);
    let folder = file.0.with_file_name(".state").join("sessions");
    let wait = |cx: &mut TestAppContext| {
        for _ in 0..3 {
            cx.executor()
                .advance_clock(std::time::Duration::from_secs(1));
            cx.run_until_parked();
        }
    };
    let written = || {
        let file = std::fs::read_dir(&folder).ok()?.next()?.unwrap();
        std::fs::read_to_string(file.path()).ok()
    };
    assert_eq!(written(), None);
    wait(cx);
    let saved = written().expect("saved");
    assert!(saved.contains("a.txt"));
    at_once(first, cx, &[Type("b")]);
    wait(cx);
    assert_eq!(written().unwrap(), saved);
    keys(first, cx, "ctrl-b");
    wait(cx);
    assert_ne!(written().unwrap(), saved, "the dock is closed");

    assert_eq!(open_folders(cx), [file.0.parent().unwrap()]);
    let again = window(cx, &file, false);
    let left = workspace(again, cx).read_with(cx, |ws, cx| ws.left.read(cx).state(cx));
    assert!(!left.open);
}

/// Quitting saves the cursor's place, which alone is not saved before.
#[gpui_kit::test]
fn quitting_saves_the_place(cx: &mut TestAppContext) {
    let file = TempFile::named("a.txt", "abc\n");
    let first = window(cx, &file, true);
    keys(first, cx, "right right");
    let root = file.0.parent().unwrap();
    let load = |cx: &mut TestAppContext| cx.update(|cx| mdi_core::Session::load(root, cx));
    assert_eq!(load(cx), None);
    cx.quit();
    assert_eq!(load(cx).unwrap().tabs[0].selection, 2..2);
}

/// Those `mdi` alone would open.
pub(super) fn open_folders(cx: &mut TestAppContext) -> Vec<PathBuf> {
    cx.run_until_parked();
    cx.update(|cx| cx.global::<UiState>().open_folders())
}

pub(super) fn folder(window: WindowHandle<Root>, cx: &mut TestAppContext) -> PathBuf {
    workspace(window, cx).read_with(cx, |ws, _| ws.keeper.folder.clone())
}

/// `Ctrl+O` opens another folder in the window, after asking about unsaved
/// files; `Ctrl+R`, `Enter` goes back to the one before, as it was left.
#[gpui_kit::test]
fn open_another_folder(cx: &mut TestAppContext) {
    let [a, b] = ["a.txt", "b.txt"].map(|name| TempFile::named(name, "abc\n"));
    let [in_a, in_b] = [&a, &b].map(|f| f.0.parent().unwrap().to_path_buf());
    let w = window(cx, &a, true);
    let old = workspace(w, cx).downgrade();
    keys(w, cx, "right right x");
    let choose = |cx: &mut TestAppContext| {
        keys(w, cx, "ctrl-o ctrl-o");
        cx.simulate_path_prompt_response(|options| {
            assert!(options.directories && !options.files);
            Some(vec![in_b.clone()])
        });
        assert!(!cx.did_prompt_for_paths(), "asked once");
        draw(w, cx);
    };
    choose(cx);
    assert!(cx.has_pending_prompt(), "a.txt is not saved");
    cx.simulate_prompt_answer("Cancel");
    draw(w, cx);
    assert_eq!(folder(w, cx), in_a);
    assert_eq!(active_text(w, cx).unwrap(), "abxc\n");

    choose(cx);
    cx.simulate_prompt_answer("Save");
    draw(w, cx);
    assert_eq!(folder(w, cx), in_b);
    assert_eq!(std::fs::read_to_string(&a.0).unwrap(), "abxc\n");
    assert_eq!(session(w, cx).0, []);
    assert!(old.upgrade().is_none(), "the old one is still in memory");

    // The keys reach the new one.
    keys(w, cx, "ctrl-r enter");
    assert_eq!(folder(w, cx), in_a);
    let (tabs, _) = session(w, cx);
    assert_eq!((names(&tabs), &tabs[0].selection), (vec!["a.txt"], &(3..3)));
    keys(w, cx, "y");
    assert_eq!(active_text(w, cx).unwrap(), "abxyc\n");
    // Closing the window still asks.
    keys(w, cx, "ctrl-q");
    assert!(cx.has_pending_prompt());
}

/// Portable mode: the program, its files and the notes move together, as on
/// a USB stick mounted elsewhere.
#[gpui_kit::test]
fn a_portable_copy_moved(cx: &mut TestAppContext) {
    let stick = TempFile::named("unused", "");
    let mount = |name: &str| stick.0.with_file_name(name);
    std::fs::create_dir_all(mount("one").join("mdi")).unwrap();
    std::fs::create_dir_all(mount("one").join("notes")).unwrap();
    let state = |stick: PathBuf| UiState::portable(stick.join("mdi").join("state.json"));
    let note = TempFile(mount("one").join("notes").join("a.txt"));
    std::fs::write(&note.0, "abc\n").unwrap();
    window(cx, &stick, false);
    cx.update(|cx| cx.set_global(state(mount("one"))));
    let first = window(cx, &note, true);
    keys(first, cx, "right right");
    save(first, cx);

    std::fs::rename(mount("one"), mount("two")).unwrap();
    cx.update(|cx| cx.set_global(state(mount("two"))));
    assert_eq!(open_folders(cx).last(), Some(&mount("two").join("notes")));
    let moved = TempFile(mount("two").join("notes").join("a.txt"));
    let again = window(cx, &moved, false);
    let (tabs, _) = session(again, cx);
    assert_eq!(tabs[0].path, moved.0);
    assert_eq!(tabs[0].selection, 2..2);
}

/// A recent folder that is gone: nothing changes, and it is forgotten.
#[gpui_kit::test]
fn a_recent_folder_is_gone(cx: &mut TestAppContext) {
    let a = TempFile::named("a.txt", "abc\n");
    let w = window(cx, &a, true);
    let in_a = a.0.parent().unwrap().to_path_buf();
    let gone = in_a.join("gone");
    cx.update(|cx| UiState::save_recent(&gone, true, cx)());
    let recent = |cx: &mut TestAppContext| cx.update(|cx| UiState::recent_folders(cx));
    assert_eq!(recent(cx), [gone, in_a.clone()]);
    keys(w, cx, "ctrl-r enter");
    assert_eq!(folder(w, cx), in_a);
    assert_eq!(recent(cx), std::slice::from_ref(&in_a));
    keys(w, cx, "x");
    assert_eq!(active_text(w, cx).unwrap(), "xabc\n");
}

/// Chosen in the help palette, "Recent folders" opens its own list, as
/// `Ctrl+R` does.
#[gpui_kit::test]
fn recent_folders_from_the_help_palette(cx: &mut TestAppContext) {
    let [a, b] = ["a.txt", "b.txt"].map(|name| TempFile::named(name, "abc\n"));
    let in_b = b.0.parent().unwrap().to_path_buf();
    let window = window(cx, &a, true);
    cx.update(|cx| UiState::save_recent(&in_b, true, cx)());
    keys(window, cx, "ctrl-shift-p");
    cx.simulate_input(window.into(), "recent folders");
    draw(window, cx);
    keys(window, cx, "enter");
    let list = workspace(window, cx).read_with(cx, |ws, _| ws.has_palette());
    assert!(list, "the folders are listed");
    keys(window, cx, "enter");
    assert_eq!(folder(window, cx), in_b);
}

/// From the help palette, in any file; the next windows have it too.
#[gpui_kit::test]
fn spaces_and_tabs_shown(cx: &mut TestAppContext) {
    let file = TempFile::named("a.txt", "a b\n");
    let first = window(cx, &file, true);
    let shows = |window, cx: &mut TestAppContext| {
        main_area(window, cx).read_with(cx, |m, _| m.shows_whitespace())
    };
    let toggle = |cx: &mut TestAppContext| {
        keys(first, cx, "f1");
        cx.simulate_input(first.into(), "toggle whitespace");
        keys(first, cx, "enter");
    };
    assert!(!shows(first, cx));
    toggle(cx);
    assert!(shows(first, cx));
    let second = window(cx, &file, true);
    assert!(shows(second, cx));
    toggle(cx);
    let third = window(cx, &file, true);
    assert!(!shows(first, cx) && !shows(third, cx));
    // The keyboard is back in the text, as it was.
    cx.simulate_input(first.into(), "x");
    assert_eq!(active_text(first, cx).unwrap(), "xa b\n");
}
