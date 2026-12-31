//! The file tree's commands: new files and folders, names, the trash.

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
