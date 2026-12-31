//! The file tree's commands: new files and folders, names, the trash.

use gpui_kit::{Modifiers, VisualTestContext};

use super::menus::{choose, right_click};
use super::session::{draw, keys, window};
use super::*;

fn typed(window: WindowHandle<Root>, cx: &mut TestAppContext, text: &str) {
    cx.simulate_input(window.into(), text);
    draw(window, cx);
}

fn listed(window: WindowHandle<Root>, cx: &mut TestAppContext) -> Vec<String> {
    let tree = workspace(window, cx).read_with(cx, |ws, _| ws.tree.clone());
    let names = tree.read_with(cx, |tree, _| tree.names());
    let shown = |name: &&gpui_kit::SharedString| !name.starts_with('.');
    names.iter().filter(shown).map(|n| n.to_string()).collect()
}

/// `Ctrl+N`: next to the file shown, then open and typed in.
#[gpui_kit::test]
fn a_new_file(cx: &mut TestAppContext) {
    let file = TempFile::named("a.txt", "abc\n");
    let folder = file.0.parent().unwrap().to_path_buf();
    let window = window(cx, &file, true);
    keys(window, cx, "ctrl-n");
    typed(window, cx, "b"); // In place of `untitled`, not of `.md`.
    keys(window, cx, "enter");
    assert_eq!(listed(window, cx), ["a.txt", "b.md"]);
    keys(window, cx, "ctrl-2");
    typed(window, cx, "x");
    assert_eq!(active_text(window, cx).as_deref(), Some("x"));

    // One that is there: asks for another; `Escape` gives the keyboard back.
    keys(window, cx, "ctrl-n ctrl-a");
    typed(window, cx, "a.txt");
    keys(window, cx, "enter");
    let on_disk = |name: &str| std::fs::read_to_string(folder.join(name)).ok();
    assert_eq!(on_disk("a.txt").as_deref(), Some("abc\n"));
    keys(window, cx, "ctrl-a");
    typed(window, cx, "sub/c.md");
    keys(window, cx, "escape");
    typed(window, cx, "y");
    assert_eq!(active_text(window, cx).as_deref(), Some("xy"));
    assert_eq!(on_disk("sub/c.md"), None);

    // In a folder made with it, then in that one.
    keys(window, cx, "ctrl-n ctrl-a");
    typed(window, cx, "sub/c.md");
    keys(window, cx, "enter");
    assert_eq!(on_disk("sub/c.md").as_deref(), Some(""));
    keys(window, cx, "ctrl-n");
    typed(window, cx, "d");
    keys(window, cx, "enter");
    assert_eq!(on_disk("sub/d.md").as_deref(), Some(""));
    assert_eq!(
        listed(window, cx),
        ["sub", "c.md", "d.md", "a.txt", "b.md"],
        "its folder is open"
    );
}

/// From a file in a folder the tree does not list: in the root.
#[gpui_kit::test]
fn a_new_file_from_a_hidden_folder(cx: &mut TestAppContext) {
    let file = TempFile::named("a.txt", "abc\n");
    let folder = file.0.parent().unwrap().to_path_buf();
    let hidden = folder.join("target/in.txt");
    std::fs::create_dir_all(hidden.parent().unwrap()).unwrap();
    std::fs::write(&hidden, "").unwrap();
    let window = window(cx, &file, true);
    in_main(window, cx, |main, window, cx| main.open(hidden, window, cx));
    draw(window, cx);
    keys(window, cx, "ctrl-n");
    typed(window, cx, "b");
    keys(window, cx, "enter");
    assert_eq!(listed(window, cx), ["a.txt", "b.md"]);
    assert!(folder.join("b.md").exists());
}

/// The tab follows, with what is not saved and its undo.
#[gpui_kit::test]
fn another_name(cx: &mut TestAppContext) {
    let file = TempFile::named("a.txt", "abc\n");
    let folder = file.0.parent().unwrap().to_path_buf();
    let window = window(cx, &file, true);
    typed(window, cx, "x");
    right_click(window, cx, "tree-a.txt");
    choose(window, cx, 7);
    typed(window, cx, "b");
    keys(window, cx, "enter");
    assert_eq!(listed(window, cx), ["b.txt"]);
    assert!(!file.0.exists());
    assert_eq!(super::disk::notice(window, cx), None);
    typed(window, cx, "y");
    keys(window, cx, "ctrl-s");
    let on_disk = |name: &str| std::fs::read_to_string(folder.join(name)).unwrap();
    assert_eq!(on_disk("b.txt"), "xyabc\n");
    assert!(!file.0.exists());

    // Markdown now, and all saved: shown as such.
    let mode = |cx: &mut TestAppContext| {
        main_area(window, cx).read_with(cx, |m, _| m.shown_view().is_some())
    };
    assert!(!mode(cx));
    right_click(window, cx, "tree-b.txt");
    choose(window, cx, 7);
    keys(window, cx, "ctrl-a");
    typed(window, cx, "b.md");
    keys(window, cx, "enter");
    assert!(mode(cx));
    assert_eq!(active_text(window, cx).as_deref(), Some("xyabc\n"));
}

/// Saved between the renaming of its file and the tab being told: under the
/// new name only. A file being read then is opened under it.
#[gpui_kit::test]
fn renamed_while_saved_or_read(cx: &mut TestAppContext) {
    let file = TempFile::named("a.txt", "abc\n");
    let window = window(cx, &file, true);
    keys(window, cx, "ctrl-home");
    typed(window, cx, "x");
    let to = file.0.with_file_name("b.txt");
    std::fs::rename(&file.0, &to).unwrap();
    in_main(window, cx, |main, window, cx| main.save_active(window, cx));
    assert!(!file.0.exists(), "it waits");
    let moved = |from: &std::path::Path, to: &std::path::Path, cx: &mut TestAppContext| {
        in_main(window, cx, |main, window, cx| {
            main.file_moved(from, to, window, cx)
        });
    };
    moved(&file.0, &to, cx);
    let wait = |cx: &mut TestAppContext| {
        for _ in 0..3 {
            cx.executor()
                .advance_clock(std::time::Duration::from_millis(300));
            draw(window, cx);
        }
    };
    wait(cx);
    assert_eq!(std::fs::read_to_string(&to).unwrap(), "xabc\n");
    assert!(!file.0.exists());
    assert_eq!(active_text(window, cx).as_deref(), Some("xabc\n"));
    assert!(!main_area(window, cx).read_with(cx, |m, _| m.has_unsaved()));

    let (old, new) = (
        file.0.with_file_name("c.txt"),
        file.0.with_file_name("d.txt"),
    );
    std::fs::write(&old, "read").unwrap();
    in_main(window, cx, |main, window, cx| {
        main.open(old.clone(), window, cx);
        std::fs::rename(&old, &new).unwrap();
        main.file_moved(&old, &new, window, cx);
    });
    wait(cx);
    assert_eq!(active_text(window, cx).as_deref(), Some("read"));
    assert_eq!(
        main_area(window, cx).read_with(cx, |m, _| m.active_path().map(|p| p.to_path_buf())),
        Some(new)
    );
}

/// After a question; the tab says so. If it can't, the file is kept.
#[gpui_kit::test]
fn to_the_trash(cx: &mut TestAppContext) {
    let file = TempFile::named("a.txt", "abc\n");
    let window = window(cx, &file, true);
    let tree = workspace(window, cx).read_with(cx, |ws, _| ws.tree.clone());
    tree.update(cx, |tree, _| tree.to_trash = |_| Err("no trash".into()));
    for (answer, kept) in [
        ("Cancel", true),
        ("Move to Trash", true),
        ("Move to Trash", false),
    ] {
        if !kept {
            tree.update(cx, |tree, _| {
                tree.to_trash = |path| std::fs::remove_file(path).map_err(|e| e.to_string())
            });
        }
        right_click(window, cx, "tree-a.txt");
        choose(window, cx, 8);
        assert!(cx.has_pending_prompt());
        cx.simulate_prompt_answer(answer);
        draw(window, cx);
        assert_eq!(file.0.exists(), kept, "{answer}");
        assert_eq!(listed(window, cx).len(), usize::from(kept));
    }
}

/// A folder with `sub/in.txt`, `a.txt` (open), `b.txt` and `c.txt`.
fn some_files(cx: &mut TestAppContext) -> (TempFile, WindowHandle<Root>) {
    let file = TempFile::named("a.txt", "abc\n");
    let folder = file.0.parent().unwrap();
    std::fs::create_dir(folder.join("sub")).unwrap();
    for name in ["b.txt", "c.txt", "sub/in.txt"] {
        std::fs::write(folder.join(name), name).unwrap();
    }
    let window = window(cx, &file, true);
    (file, window)
}

fn selected(window: WindowHandle<Root>, cx: &mut TestAppContext) -> Vec<String> {
    let tree = workspace(window, cx).read_with(cx, |ws, _| ws.tree.clone());
    let names = tree.read_with(cx, |tree, cx| tree.selected_names(cx));
    names.iter().map(|n| n.to_string()).collect()
}

fn click(window: WindowHandle<Root>, cx: &mut TestAppContext, what: &'static str, keys: Modifiers) {
    let mut visual = VisualTestContext::from_window(window.into(), cx);
    let at = visual.debug_bounds(what).expect(what).center();
    visual.simulate_click(at, keys);
    draw(window, cx);
}

/// `Ctrl+Shift+E` gives the tree the keyboard: arrows, `Enter`, `Escape`.
#[gpui_kit::test]
fn the_tree_with_the_keys(cx: &mut TestAppContext) {
    let (_file, window) = some_files(cx);
    keys(window, cx, "ctrl-shift-e end");
    assert_eq!(selected(window, cx), ["c.txt"]);
    click(window, cx, "tree-sub", Modifiers::none());
    keys(window, cx, "left right");
    assert_eq!(listed(window, cx)[..2], ["sub", "in.txt"]);
    assert_eq!(selected(window, cx), ["sub"], "kept when it is read again");
    keys(window, cx, "down left");
    assert_eq!(selected(window, cx), ["sub"], "from a file to its folder");
    keys(window, cx, "enter");
    assert_eq!(listed(window, cx).len(), 4, "closed");
    keys(window, cx, "enter down enter");
    assert_eq!(active_text(window, cx).as_deref(), Some("sub/in.txt"));
    // The file has the keyboard now, and after `Escape`.
    typed(window, cx, "x");
    keys(window, cx, "ctrl-shift-e escape");
    typed(window, cx, "y");
    assert_eq!(active_text(window, cx).as_deref(), Some("xysub/in.txt"));
    // Shown and with the keyboard: hidden.
    let shown = |cx: &mut TestAppContext| {
        let left = workspace(window, cx).read_with(cx, |ws, _| ws.left.clone());
        left.read_with(cx, |dock, _| dock.is_open())
    };
    keys(window, cx, "ctrl-shift-e");
    assert!(shown(cx));
    keys(window, cx, "ctrl-shift-e");
    assert!(!shown(cx));
}

/// `F2`: the row stays selected under its new name, also a folder's.
#[gpui_kit::test]
fn another_name_with_the_keys(cx: &mut TestAppContext) {
    let (file, window) = some_files(cx);
    keys(window, cx, "ctrl-shift-e end f2");
    // The keys are the field's: `Enter` opens nothing, `Delete` asks nothing.
    keys(window, cx, "delete");
    assert!(!cx.has_pending_prompt());
    typed(window, cx, "z");
    keys(window, cx, "enter");
    assert!(file.0.with_file_name("z.txt").exists());
    assert_eq!(selected(window, cx), ["z.txt"]);
    assert_eq!(active_text(window, cx).as_deref(), Some("abc\n"));
    click(window, cx, "tree-sub", Modifiers::none());
    keys(window, cx, "f2");
    typed(window, cx, "dir");
    keys(window, cx, "enter");
    assert_eq!(
        listed(window, cx),
        ["dir", "in.txt", "a.txt", "b.txt", "z.txt"]
    );
    assert_eq!(selected(window, cx), ["dir"]);
    // Nothing done: the same row, and the arrows go on from it.
    keys(window, cx, "f2 escape down");
    assert_eq!(selected(window, cx), ["in.txt"]);
}

/// With `Ctrl` and `Shift`, clicks select and open nothing.
#[gpui_kit::test]
fn several_files(cx: &mut TestAppContext) {
    let (file, window) = some_files(cx);
    let folder = file.0.parent().unwrap().to_path_buf();
    let tree = workspace(window, cx).read_with(cx, |ws, _| ws.tree.clone());
    tree.update(cx, |tree, _| {
        tree.to_trash = |path| match path.is_dir() {
            true => std::fs::remove_dir_all(path).map_err(|e| e.to_string()),
            false => std::fs::remove_file(path).map_err(|e| e.to_string()),
        }
    });
    click(window, cx, "tree-b.txt", Modifiers::control());
    click(window, cx, "tree-c.txt", Modifiers::shift());
    assert_eq!(selected(window, cx), ["b.txt", "c.txt"]);
    assert_eq!(active_text(window, cx).as_deref(), Some("abc\n"));
    // Kept when another program adds a file.
    std::fs::write(folder.join("aa.txt"), "").unwrap();
    click(window, cx, "tree-sub", Modifiers::control());
    keys(window, cx, "right");
    assert_eq!(
        listed(window, cx),
        ["sub", "in.txt", "a.txt", "aa.txt", "b.txt", "c.txt"]
    );
    assert_eq!(selected(window, cx), ["sub", "b.txt", "c.txt"]);

    // Its menu, on one of them: "Copy Paths" is the second.
    right_click(window, cx, "tree-b.txt");
    choose(window, cx, 2);
    let copied = cx.read_from_clipboard().and_then(|c| c.text()).unwrap();
    let paths = ["sub", "b.txt", "c.txt"].map(|n| folder.join(n).display().to_string());
    assert_eq!(copied, paths.join("\n"));
    // On another: that one only.
    right_click(window, cx, "tree-a.txt");
    choose(window, cx, 4);
    let copied = cx.read_from_clipboard().and_then(|c| c.text()).unwrap();
    assert_eq!(copied, "a.txt");

    // A folder and what is in it: once.
    click(window, cx, "tree-in.txt", Modifiers::control());
    keys(window, cx, "delete");
    let (message, _) = cx.pending_prompt().unwrap();
    assert_eq!(message, "Move 3 items to the trash?");
    cx.simulate_prompt_answer("Move to Trash");
    draw(window, cx);
    assert_eq!(listed(window, cx), ["a.txt", "aa.txt"]);
    assert_eq!(selected(window, cx), ["a.txt"], "the one below the first");
    // Both are opened.
    keys(window, cx, "ctrl-a enter");
    assert_eq!(active_text(window, cx).as_deref(), Some(""));
}
