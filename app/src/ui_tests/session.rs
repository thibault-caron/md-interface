//! A folder opened again is as it was left.

use mdi_core::{TabState, UiState, ViewMode};

use super::*;

/// The folder of `file` in a window, `file` itself opened or not, with what
/// is remembered kept in the folder.
fn window(cx: &mut TestAppContext, file: &TempFile, open: bool) -> WindowHandle<Root> {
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
    let window = cx.add_window(|window, cx| {
        let view = cx.new(|cx| Workspace::new(root, path, window, cx));
        Root::new(view, window, cx)
    });
    draw(window, cx);
    window
}

fn draw(window: WindowHandle<Root>, cx: &mut TestAppContext) {
    for _ in 0..3 {
        cx.run_until_parked();
        cx.update_window(window.into(), |_, window, cx| window.draw(cx).clear(cx))
            .unwrap();
    }
    cx.run_until_parked();
}

fn keys(window: WindowHandle<Root>, cx: &mut TestAppContext, keys: &str) {
    for key in keys.split(' ') {
        // `press` draws before the key's effects: Live would not scroll.
        cx.simulate_keystrokes(window.into(), key);
        draw(window, cx);
    }
}

fn open_file(window: WindowHandle<Root>, cx: &mut TestAppContext, path: &std::path::Path) {
    let main = main_area(window, cx);
    cx.update_window(window.into(), |_, window, cx| {
        main.update(cx, |main, cx| main.open(path.to_path_buf(), window, cx))
    })
    .unwrap();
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

/// Tabs in their order, the active one, each one's mode, cursor and scroll,
/// also in tabs not looked at in between.
#[gpui_kit::test]
fn tabs_come_back(cx: &mut TestAppContext) {
    let file = TempFile::named("a.md", &"para\n\n".repeat(LINES));
    let [b, c] = ["b.txt", "c.md"].map(|name| file.0.with_file_name(name));
    std::fs::write(&b, "line\n".repeat(LINES)).unwrap();
    std::fs::write(&c, "para\n\n".repeat(LINES)).unwrap();
    let first = window(cx, &file, true);
    keys(first, cx, "ctrl-3 ctrl-end");
    open_file(first, cx, &b);
    // Mid-screen: scrolling only to the cursor would not show the same.
    keys(first, cx, &format!("ctrl-end{} right", " up".repeat(12)));
    open_file(first, cx, &c);
    keys(first, cx, "ctrl-1 end");
    keys(first, cx, "ctrl-shift-tab");
    let before = session(first, cx);
    assert_eq!(names(&before.0), ["a.md", "b.txt", "c.md"]);
    assert_eq!(before.1, 1);
    let modes = [ViewMode::LivePreview, ViewMode::Source, ViewMode::Preview];
    assert!(before.0.iter().map(|t| t.mode.unwrap()).eq(modes));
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

    let last = cx.update(|cx| cx.global::<UiState>().last_folder());
    assert_eq!(last.as_deref(), file.0.parent());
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
