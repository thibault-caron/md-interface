//! The terminal panel, with a real shell.

use std::time::{Duration, Instant};

use gpui_kit::ClipboardItem;

use super::session::{draw, window};
use super::*;

fn screen(window: WindowHandle<Root>, cx: &mut TestAppContext) -> String {
    let workspace = workspace(window, cx);
    workspace.read_with(cx, |ws, cx| ws.terminal.read(cx).text())
}

/// The shell answers in its own time.
fn wait(window: WindowHandle<Root>, cx: &mut TestAppContext, what: &str) {
    let end = Instant::now() + Duration::from_secs(10);
    while !screen(window, cx).contains(what) {
        assert!(Instant::now() < end, "{what:?} in {}", screen(window, cx));
        std::thread::sleep(Duration::from_millis(5));
        draw(window, cx);
    }
}

fn keys(window: WindowHandle<Root>, cx: &mut TestAppContext, keys: &str) {
    cx.simulate_keystrokes(window.into(), keys);
    draw(window, cx);
}

fn type_line(window: WindowHandle<Root>, cx: &mut TestAppContext, text: &str) {
    cx.simulate_input(window.into(), text);
    keys(window, cx, "enter");
}

fn shown(window: WindowHandle<Root>, cx: &mut TestAppContext) -> bool {
    let workspace = workspace(window, cx);
    workspace.read_with(cx, |ws, cx| {
        let bottom = ws.bottom.read(cx);
        bottom.is_panel_visible(panel_terminal::PANEL_ID, cx)
    })
}

#[gpui_kit::test]
fn a_shell_in_the_folder(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    // Not the user's: it has a history, and its own prompt.
    let shell = Some("/bin/sh".to_string());
    cx.update(|cx| cx.set_global(mdi_core::InApp { shell }));
    let file = TempFile::named("a.txt", "abc\n");
    let window = window(cx, &file, true);
    keys(window, cx, "ctrl-`");
    type_line(window, cx, "PS1='$ '; ls; echo é$((40 + 2))");
    wait(window, cx, "é42");
    assert!(screen(window, cx).contains("a.txt"));

    // The shell's, not the app's: the tab stays open, the panel too.
    type_line(window, cx, "cat -v");
    keys(window, cx, "ctrl-w ctrl-b ctrl-r tab up x enter");
    type_line(window, cx, "typed");
    wait(window, cx, "typed\ntyped");
    assert!(shown(window, cx));
    assert_eq!(active_text(window, cx).as_deref(), Some("abc\n"));
    keys(window, cx, "ctrl-c");
    type_line(window, cx, "echo $((50 + 5))");
    wait(window, cx, "55");

    cx.write_to_clipboard(ClipboardItem::new_string("echo $((60 + 6))\n".into()));
    keys(window, cx, "ctrl-shift-v");
    keys(window, cx, "enter");
    wait(window, cx, "66");

    // Hidden, then back: the same shell. The keyboard goes to the file
    // meanwhile.
    keys(window, cx, "ctrl-`");
    assert!(!shown(window, cx));
    keys(window, cx, "z");
    assert_eq!(active_text(window, cx).as_deref(), Some("zabc\n"));
    keys(window, cx, "ctrl-`");
    assert!(shown(window, cx) && screen(window, cx).contains("66"));

    type_line(window, cx, "clear; exit");
    let end = Instant::now() + Duration::from_secs(10);
    let ended = |cx: &mut TestAppContext| {
        workspace(window, cx).read_with(cx, |ws, cx| ws.terminal.read(cx).has_ended())
    };
    while !ended(cx) {
        assert!(Instant::now() < end, "{}", screen(window, cx));
        std::thread::sleep(Duration::from_millis(5));
        draw(window, cx);
    }
    keys(window, cx, "enter");
    assert!(!ended(cx));
    type_line(window, cx, "expr 70 + 7");
    wait(window, cx, "77");
}
