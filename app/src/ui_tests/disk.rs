//! Open files changed by another program.

use std::path::Path;

use super::session::{draw, keys, window};
use super::*;

/// Another program writes the file, and the watcher tells of it.
fn write(window: WindowHandle<Root>, cx: &mut TestAppContext, path: &Path, text: &str) {
    std::fs::write(path, text).unwrap();
    changed(window, cx, path);
}

fn changed(window: WindowHandle<Root>, cx: &mut TestAppContext, path: &Path) {
    in_main(window, cx, |main, window, cx| {
        main.file_changed(Some(path), window, cx)
    });
    settle(window, cx);
}

fn settle(window: WindowHandle<Root>, cx: &mut TestAppContext) {
    for _ in 0..3 {
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(300));
        draw(window, cx);
    }
}

pub(super) fn notice(window: WindowHandle<Root>, cx: &mut TestAppContext) -> Option<String> {
    main_area(window, cx).read_with(cx, |m, _| m.notice())
}

fn unsaved(window: WindowHandle<Root>, cx: &mut TestAppContext) -> bool {
    main_area(window, cx).read_with(cx, |m, _| m.has_unsaved())
}

/// The cursor, and the line at the top.
fn place(window: WindowHandle<Root>, cx: &mut TestAppContext) -> (usize, usize) {
    let (tabs, active) = main_area(window, cx).read_with(cx, |m, cx| m.session(cx));
    (tabs[active].selection.start, tabs[active].top)
}

#[gpui_kit::test]
fn a_file_without_unsaved_changes_is_read_again(cx: &mut TestAppContext) {
    let file = TempFile::named("a.txt", "one\ntwo\nthree\n");
    let window = window(cx, &file, true);
    keys(window, cx, "down end");
    write(window, cx, &file.0, "zero\none\ntwo\nTHREE\n");
    let text = |cx: &mut TestAppContext| active_text(window, cx).unwrap();
    assert_eq!(text(cx), "zero\none\ntwo\nTHREE\n");
    assert_eq!(place(window, cx).0, "zero\none\ntwo".len());
    assert!(!unsaved(window, cx) && notice(window, cx).is_none());

    // One undo step, that can be saved without being asked.
    keys(window, cx, "ctrl-z");
    assert_eq!(text(cx), "one\ntwo\nthree\n");
    assert!(unsaved(window, cx));
    keys(window, cx, "ctrl-s");
    assert!(!cx.has_pending_prompt());
    let on_disk = || std::fs::read_to_string(&file.0).unwrap();
    assert_eq!(on_disk(), "one\ntwo\nthree\n");
    // Our own save is told too.
    changed(window, cx, &file.0);
    assert!(!unsaved(window, cx) && notice(window, cx).is_none());

    // The line endings are followed.
    write(window, cx, &file.0, "one\r\ntwo\r\n");
    keys(window, cx, "ctrl-home x ctrl-s");
    assert_eq!(on_disk(), "xone\r\ntwo\r\n");
}

#[gpui_kit::test]
fn unsaved_changes_are_kept(cx: &mut TestAppContext) {
    let file = TempFile::named("a.txt", "abc\n");
    let window = window(cx, &file, true);
    keys(window, cx, "x");
    let text = |cx: &mut TestAppContext| active_text(window, cx).unwrap();
    write(window, cx, &file.0, "theirs\n");
    assert_eq!(text(cx), "xabc\n");
    assert_eq!(notice(window, cx).as_deref(), Some("Changed"));
    // Changed back.
    write(window, cx, &file.0, "abc\n");
    assert_eq!(notice(window, cx), None);
    // Ours undone, to look: it can be redone, whatever is told meanwhile.
    write(window, cx, &file.0, "theirs\n");
    keys(window, cx, "ctrl-z");
    settle(window, cx);
    write(window, cx, &file.0, "theirs again\n");
    assert_eq!(text(cx), "abc\n");
    assert_eq!(notice(window, cx).as_deref(), Some("Changed"));
    keys(window, cx, "ctrl-shift-z");
    assert_eq!(text(cx), "xabc\n");

    // The button, then undo: ours is back.
    let ours = text(cx);
    write(window, cx, &file.0, "again\n");
    in_main(window, cx, |main, window, cx| main.click_reload(window, cx));
    settle(window, cx);
    assert_eq!(text(cx), "again\n");
    assert!(!unsaved(window, cx) && notice(window, cx).is_none());
    keys(window, cx, "ctrl-z");
    assert_eq!(text(cx), ours);

    // The other program wrote just what is here.
    write(window, cx, &file.0, &ours);
    assert!(!unsaved(window, cx));
}

/// Deleted: the text stays, and can be saved. Not text any more: too.
#[gpui_kit::test]
fn a_file_gone_or_unreadable(cx: &mut TestAppContext) {
    let file = TempFile::named("a.txt", "abc\n");
    let window = window(cx, &file, true);
    std::fs::remove_file(&file.0).unwrap();
    changed(window, cx, &file.0);
    assert_eq!(notice(window, cx).as_deref(), Some("Gone"));
    assert_eq!(active_text(window, cx).as_deref(), Some("abc\n"));
    keys(window, cx, "ctrl-s");
    assert_eq!(std::fs::read_to_string(&file.0).unwrap(), "abc\n");
    assert_eq!(notice(window, cx), None);

    // With its folder.
    std::fs::remove_dir_all(file.0.parent().unwrap()).unwrap();
    changed(window, cx, &file.0);
    assert_eq!(notice(window, cx).as_deref(), Some("Gone"));
    keys(window, cx, "ctrl-s");
    assert_eq!(std::fs::read_to_string(&file.0).unwrap(), "abc\n");
    assert_eq!(notice(window, cx), None);

    std::fs::write(&file.0, b"\xff\xfe\x00").unwrap();
    changed(window, cx, &file.0);
    assert_eq!(notice(window, cx).as_deref(), Some("Unreadable"));
    assert_eq!(active_text(window, cx).as_deref(), Some("abc\n"));
}

/// The tab holds the only copy: closing it asks, as quitting does.
#[gpui_kit::test]
fn closing_a_deleted_file(cx: &mut TestAppContext) {
    let file = TempFile::named("a.txt", "abc\n");
    let window = window(cx, &file, true);
    std::fs::remove_file(&file.0).unwrap();
    changed(window, cx, &file.0);
    let message = |cx: &mut TestAppContext| cx.pending_prompt().map(|(message, _)| message);
    cx.update(crate::windows::quit);
    cx.run_until_parked();
    assert_eq!(
        message(cx).as_deref(),
        Some("Save changes to a.txt (deleted)?")
    );
    cx.simulate_prompt_answer("Cancel");
    cx.run_until_parked();

    keys(window, cx, "ctrl-w");
    assert!(message(cx).is_some());
    cx.simulate_prompt_answer("Save");
    draw(window, cx);
    assert_eq!(std::fs::read_to_string(&file.0).unwrap(), "abc\n");
    assert_eq!(active_text(window, cx), None, "saved, then closed");
}

/// A dead key or an input method in Source: the file is read again only once
/// the text composed is done.
#[gpui_kit::test]
fn not_while_composing(cx: &mut TestAppContext) {
    use gpui_kit::EntityInputHandler as _;
    let file = TempFile::named("a.txt", "a\nb\n");
    let window = window(cx, &file, true);
    keys(window, cx, "ctrl-end");
    let editor = main_area(window, cx).read_with(cx, |m, _| m.active_editor().unwrap().clone());
    let compose = |cx: &mut TestAppContext, text: &str, done: bool| {
        cx.update_window(window.into(), |_, window, cx| {
            editor.update(cx, |editor, cx| match done {
                false => editor.replace_and_mark_text_in_range(None, text, None, window, cx),
                true => editor.replace_text_in_range(None, text, window, cx),
            })
        })
        .unwrap();
        draw(window, cx);
    };
    let text = |cx: &mut TestAppContext| active_text(window, cx).unwrap();
    compose(cx, "^", false);
    write(window, cx, &file.0, "A\nb\n");
    assert_eq!(text(cx), "a\nb\n^");

    // Given up: theirs is taken.
    compose(cx, "", false);
    settle(window, cx);
    assert_eq!(text(cx), "A\nb\n");
    assert!(!unsaved(window, cx));

    // Done: it is an unsaved change.
    compose(cx, "^", false);
    write(window, cx, &file.0, "B\nb\n");
    compose(cx, "ê", true);
    settle(window, cx);
    assert_eq!(text(cx), "A\nb\nê");
    assert_eq!(notice(window, cx).as_deref(), Some("Changed"));
}

/// Lines added above, and the cursor out of sight: what is on screen stays,
/// in each mode.
#[gpui_kit::test]
fn the_view_stays(cx: &mut TestAppContext) {
    let paragraphs =
        |from: usize| -> String { (from..400).map(|n| format!("para {n}\n\n")).collect() };
    for mode in ["ctrl-1", "ctrl-2", "ctrl-3"] {
        let file = TempFile::named("a.md", &paragraphs(0));
        let window = window(cx, &file, true);
        keys(window, cx, "ctrl-2 ctrl-end");
        keys(window, cx, mode);
        let main = main_area(window, cx);
        let state = main.read_with(cx, |m, cx| m.session(cx).0.remove(0));
        // The cursor at the start, the view far from it.
        let editor = main.read_with(cx, |m, _| m.active_editor().unwrap().clone());
        editor.update(cx, |state, cx| state.set_selected_range(0..0, cx));
        draw(window, cx);
        if mode == "ctrl-2" {
            // Source went to its cursor.
            editor.update(cx, |editor, cx| {
                let height = f64::from(editor.line_height().unwrap().as_f32());
                editor.set_scroll_y_f64(-(state.top as f64 + 0.01) * height, cx);
            });
            draw(window, cx);
        }
        let (_, top) = place(window, cx);
        assert_eq!(top, state.top, "{mode}");
        assert!(top > 300, "{mode}: {top}");
        let new = format!(
            "new\n\nnew\n\n{}",
            paragraphs(0).replace("para 9\n", "nine\n")
        );
        write(window, cx, &file.0, &new);
        assert_eq!(active_text(window, cx).unwrap(), new);
        assert_eq!(place(window, cx).1, top + 4, "{mode}");
    }
}

/// With the system's own watcher: the open file and the file tree follow.
#[cfg(feature = "file-tree")]
#[gpui_kit::test]
fn told_by_the_system(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    cx.update(|cx| cx.set_global(mdi_core::InApp::default()));
    let file = TempFile::named("a.txt", "abc\n");
    let window = window(cx, &file, true);
    let tree = cx.update(|cx| {
        let root = file.0.parent().unwrap().to_path_buf();
        cx.new(|cx| panel_tree::FileTreePanel::new(root, cx))
    });
    let names = |cx: &mut TestAppContext| tree.read_with(cx, |tree, _| tree.names());
    assert!(!names(cx).contains(&"b.txt".into()));
    std::fs::write(file.0.with_file_name("b.txt"), "").unwrap();
    std::fs::write(&file.0, "theirs\n").unwrap();
    // The system tells in its own time.
    let end = std::time::Instant::now() + std::time::Duration::from_secs(10);
    let done = |cx: &mut TestAppContext| {
        let text = active_text(window, cx).unwrap();
        text == "theirs\n" && names(cx).contains(&"b.txt".into())
    };
    while !done(cx) {
        assert!(std::time::Instant::now() < end, "{:?}", names(cx));
        std::thread::sleep(std::time::Duration::from_millis(5));
        settle(window, cx);
    }
}

/// A folder deleted, then back later, as when changing git branch: nothing
/// tells, as it is no longer watched.
#[gpui_kit::test]
fn a_folder_back(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    cx.update(|cx| cx.set_global(mdi_core::InApp::default()));
    let file = TempFile::named("a.txt", "abc\n");
    let folder = file.0.with_file_name("sub");
    let path = folder.join("b.txt");
    let save = |text: &str| {
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(&path, text).unwrap();
    };
    save("one\n");
    let window = window(cx, &file, false);
    in_main(window, cx, |main, window, cx| {
        main.open(path.clone(), window, cx)
    });
    draw(window, cx);
    let wait = |cx: &mut TestAppContext, notice: Option<&str>, text: &str| {
        // The system tells in its own time.
        let end = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while self::notice(window, cx).as_deref() != notice
            || active_text(window, cx).as_deref() != Some(text)
        {
            assert!(std::time::Instant::now() < end, "{notice:?} {text}");
            std::thread::sleep(std::time::Duration::from_millis(5));
            settle(window, cx);
        }
    };
    wait(cx, None, "one\n");
    std::fs::remove_dir_all(&folder).unwrap();
    wait(cx, Some("Gone"), "one\n");
    for _ in 0..20 {
        std::thread::sleep(std::time::Duration::from_millis(5));
        settle(window, cx);
    }
    save("two\n");
    wait(cx, None, "two\n");
    // Watched again.
    save("three\n");
    wait(cx, None, "three\n");
}

/// Read again while a search is open, locked: undo brings the text back.
#[gpui_kit::test]
fn read_again_while_searching(cx: &mut TestAppContext) {
    for unsaved in [false, true] {
        let file = TempFile::named("a.md", "one\n");
        let window = window(cx, &file, true);
        keys(window, cx, "ctrl-2 x");
        if !unsaved {
            keys(window, cx, "ctrl-s");
            settle(window, cx);
        }
        keys(window, cx, "ctrl-1 ctrl-f");
        write(window, cx, &file.0, "theirs\n");
        if unsaved {
            in_main(window, cx, |main, window, cx| main.click_reload(window, cx));
            settle(window, cx);
        }
        assert_eq!(active_text(window, cx).unwrap(), "theirs\n");
        // Still locked.
        cx.simulate_input(window.into(), "y");
        assert_eq!(active_text(window, cx).unwrap(), "theirs\n");
        keys(window, cx, "escape ctrl-2 ctrl-z");
        assert_eq!(active_text(window, cx).unwrap(), "xone\n", "{unsaved}");
    }
}

/// An image of the text is saved again, in a folder of its own.
#[gpui_kit::test]
fn an_image_changes(cx: &mut TestAppContext) {
    let file = TempFile::new("![](pics/a.svg)\n");
    let folder = file.0.with_file_name("pics");
    std::fs::create_dir_all(&folder).unwrap();
    let image = folder.canonicalize().unwrap().join("a.svg");
    let save = |width: u32| {
        let svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="10"><rect width="9" height="9"/></svg>"#
        );
        std::fs::write(&image, svg).unwrap();
    };
    save(20);
    let window = open(cx, &file);
    super::session::keys(window, cx, "ctrl-1");
    let width = |cx: &mut TestAppContext| {
        for _ in 0..4 {
            cx.executor()
                .advance_clock(std::time::Duration::from_secs(1));
            super::session::draw(window, cx);
        }
        let mut cx = gpui_kit::VisualTestContext::from_window(window.into(), cx);
        cx.debug_bounds("image-0-0")
            .map(|b| f32::from(b.size.width))
    };
    assert_eq!(width(cx), Some(20.));
    save(300);
    assert_eq!(width(cx), Some(20.), "not told yet");
    in_main(window, cx, |m, window, cx| {
        m.file_changed(Some(&image), window, cx)
    });
    assert_eq!(width(cx), Some(300.));
}
