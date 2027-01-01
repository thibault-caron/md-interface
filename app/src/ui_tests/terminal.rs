//! The terminal panel, with a real shell.

use std::time::{Duration, Instant};

use gpui_kit::ClipboardItem;

use super::session::{draw, keys, window};
use super::*;

fn screen(window: WindowHandle<Root>, cx: &mut TestAppContext) -> String {
    let workspace = workspace(window, cx);
    workspace.read_with(cx, |ws, cx| ws.terminal.read(cx).text(cx))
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

fn use_sh(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    // Not the user's: it has a history, and its own prompt.
    let shell = Some("/bin/sh".to_string());
    cx.update(|cx| cx.set_global(mdi_core::InApp { shell }));
}

#[gpui_kit::test]
fn a_shell_in_the_folder(cx: &mut TestAppContext) {
    use_sh(cx);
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
        workspace(window, cx).read_with(cx, |ws, cx| ws.terminal.read(cx).has_ended(cx))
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

/// `Shift+Enter` and the mouse, for a program that asks for them.
#[gpui_kit::test]
fn keys_and_mouse_for_a_program(cx: &mut TestAppContext) {
    use gpui_kit::{Modifiers, MouseButton, VisualTestContext, point, px};
    use_sh(cx);
    let file = TempFile::named("a.txt", "abc\n");
    let window = window(cx, &file, true);
    keys(window, cx, "ctrl-`");
    let ask = r"PS1='$ '; clear; printf '\033[>1u\033[?1002h\033[?1006h'; echo re''ady; cat -v";
    type_line(window, cx, ask);
    wait(window, cx, "ready");
    keys(window, cx, "shift-enter enter");
    wait(window, cx, "^[[13;2u");

    let workspace = workspace(window, cx);
    let at = workspace.read_with(cx, |ws, cx| {
        ws.terminal.read(cx).cell_place(2, 1, cx).unwrap()
    });
    let mut vcx = VisualTestContext::from_window(window.into(), cx);
    let none = Modifiers::none();
    vcx.simulate_mouse_down(at, MouseButton::Left, none);
    // In the same cell, then in the next one.
    vcx.simulate_mouse_move(at + point(px(1.), px(0.)), MouseButton::Left, none);
    let next = workspace.read_with(&vcx, |ws, cx| {
        ws.terminal.read(cx).cell_place(3, 1, cx).unwrap()
    });
    vcx.simulate_mouse_move(next, MouseButton::Left, none);
    vcx.simulate_mouse_up(next, MouseButton::Left, none);
    keys(window, cx, "enter");
    wait(window, cx, "^[[<0;3;2M^[[<32;4;2M^[[<0;4;2m");

    // With `Shift`: selects, "ready" being the first line.
    let word = workspace.read_with(cx, |ws, cx| {
        ws.terminal.read(cx).cell_place(1, 0, cx).unwrap()
    });
    let mut vcx = VisualTestContext::from_window(window.into(), cx);
    vcx.simulate_event(gpui_kit::MouseDownEvent {
        position: word,
        click_count: 2,
        button: MouseButton::Left,
        modifiers: Modifiers::shift(),
        ..Default::default()
    });
    vcx.simulate_mouse_up(word, MouseButton::Left, Modifiers::shift());
    keys(window, cx, "ctrl-shift-c");
    let copied = cx.read_from_clipboard().and_then(|item| item.text());
    assert_eq!(copied.as_deref(), Some("ready"));
}

/// A program running is asked about, before the files; a shell alone is not.
#[gpui_kit::test]
fn closing_with_a_program_running(cx: &mut TestAppContext) {
    use_sh(cx);
    let [a, b] = ["a.txt", "b.txt"].map(|name| TempFile::named(name, "abc\n"));
    let first = window(cx, &a, true);
    let _second = window(cx, &b, true);
    keys(first, cx, "x ctrl-`");
    type_line(first, cx, "echo re''ady; cat");
    wait(first, cx, "ready");
    let running =
        |cx: &mut TestAppContext| workspace(first, cx).read_with(cx, |ws, cx| ws.running(cx).len());
    let end = Instant::now() + Duration::from_secs(10);
    while running(cx) == 0 {
        assert!(Instant::now() < end);
        std::thread::sleep(Duration::from_millis(5));
    }
    let close = |cx: &mut TestAppContext| {
        gpui_kit::VisualTestContext::from_window(first.into(), cx).simulate_close();
        cx.run_until_parked();
    };
    let message = |cx: &mut TestAppContext| cx.pending_prompt().map(|(message, _)| message);
    close(cx);
    assert!(message(cx).unwrap().contains("still running"));
    cx.simulate_prompt_answer("Cancel");
    cx.run_until_parked();
    assert!(!cx.has_pending_prompt() && cx.windows().len() == 2);
    // Quitting asks too, from the other window.
    cx.update(crate::windows::quit);
    cx.run_until_parked();
    assert!(message(cx).unwrap().contains("still running"));
    cx.simulate_prompt_answer("Cancel");
    cx.run_until_parked();

    close(cx);
    cx.simulate_prompt_answer("End");
    cx.run_until_parked();
    assert!(message(cx).unwrap().contains("Save changes"));
    cx.simulate_prompt_answer("Cancel");
    cx.run_until_parked();
    assert_eq!((running(cx), cx.windows().len()), (1, 2), "nothing ended");

    // Back at the shell: only the file is asked about.
    keys(first, cx, "ctrl-d");
    let end = Instant::now() + Duration::from_secs(10);
    while running(cx) > 0 {
        assert!(Instant::now() < end);
        std::thread::sleep(Duration::from_millis(5));
    }
    close(cx);
    assert!(message(cx).unwrap().contains("Save changes"));
    cx.simulate_prompt_answer("Don't Save");
    cx.run_until_parked();
    assert_eq!(cx.windows().len(), 1);
}

/// Moved to the right and back: the same shell, a width of its own, and the
/// place remembered.
#[cfg(all(feature = "outline", feature = "git"))]
#[gpui_kit::test]
fn moved_to_the_right(cx: &mut TestAppContext) {
    use gpui_kit::{VisualTestContext, point, px, size};
    use_sh(cx);
    let file = TempFile::named("a.txt", "abc\n");
    let first = window(cx, &file, true);
    VisualTestContext::from_window(first.into(), cx).simulate_resize(size(px(1500.), px(800.)));
    let width = |window: WindowHandle<Root>, cx: &mut TestAppContext| {
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        px(1500.) - dock_edge("resize-Right", &mut cx).x + px(3.)
    };
    let right = |window: WindowHandle<Root>, cx: &mut TestAppContext| {
        workspace(window, cx).read_with(cx, |ws, cx| {
            let shown = |dock: &gpui_kit::Entity<mdi_core::Dock>| {
                dock.read(cx).is_panel_visible(panel_terminal::PANEL_ID, cx)
            };
            (shown(&ws.right), shown(&ws.bottom))
        })
    };
    let side = width(first, cx);
    keys(first, cx, "ctrl-`");
    type_line(first, cx, "PS1='$ '; echo $((40 + 2))");
    wait(first, cx, "42");
    keys(first, cx, "ctrl-shift-j");
    assert_eq!(right(first, cx), (true, false));
    assert_eq!(width(first, cx), px(760.));
    // The keyboard and the shell came too, and it knows its new size.
    type_line(first, cx, "stty size; echo $((50 + 5))");
    wait(first, cx, "55");
    let text = screen(first, cx);
    assert!(text.contains("42"), "{text}");
    let columns = text
        .lines()
        .find_map(|l| l.split_once(' ')?.1.trim().parse::<u32>().ok());
    assert!((60..120).contains(&columns.unwrap()), "{text}");

    let mut vcx = VisualTestContext::from_window(first.into(), cx);
    let edge = dock_edge("resize-Right", &mut vcx);
    drag(edge, point(edge.x + px(100.), edge.y), &mut vcx);
    let narrower = width(first, cx);
    assert!(narrower < px(670.), "{narrower:?}");
    // The other panels keep theirs.
    keys(first, cx, "ctrl-shift-o");
    assert_eq!(width(first, cx), side);
    keys(first, cx, "ctrl-`");
    assert_eq!(width(first, cx), narrower);

    // Another window opens with it there.
    cx.executor().advance_clock(Duration::from_secs(2));
    cx.run_until_parked();
    let other = TempFile::named("b.txt", "abc\n");
    let second = window(cx, &other, true);
    VisualTestContext::from_window(second.into(), cx).simulate_resize(size(px(1500.), px(800.)));
    assert_eq!(right(second, cx), (false, false), "hidden at first");
    keys(second, cx, "ctrl-`");
    assert_eq!(right(second, cx), (true, false));
    assert_eq!(width(second, cx), narrower);

    // Back, from where the outline was.
    keys(first, cx, "ctrl-shift-j");
    assert_eq!(right(first, cx), (false, true));
    assert_eq!(width(first, cx), side);
    assert!(screen(first, cx).contains("55"));
    keys(first, cx, "ctrl-`");
    assert_eq!(right(first, cx), (false, false));
}

/// The only one has its tab too; "Terminal" is there only to choose between
/// the dock's panels.
#[cfg(feature = "outline")]
#[gpui_kit::test]
fn tabs_in_the_header(cx: &mut TestAppContext) {
    use_sh(cx);
    let file = TempFile::named("a.txt", "abc\n");
    let window = window(cx, &file, true);
    let drawn = |cx: &mut TestAppContext| {
        draw(window, cx);
        let mut cx = gpui_kit::VisualTestContext::from_window(window.into(), cx);
        let all = ["dock-title-Terminal", "terminal-tab-0", "terminal-tab-1"];
        all.map(|what| cx.debug_bounds(what).is_some())
    };
    keys(window, cx, "ctrl-`");
    assert_eq!(drawn(cx), [false, true, false]);
    keys(window, cx, "ctrl-shift-t");
    assert_eq!(drawn(cx), [false, true, true]);
    keys(window, cx, "ctrl-shift-j");
    assert_eq!(drawn(cx), [true, true, true]);
}

/// Several shells, one per tab, each going on while another is shown.
#[gpui_kit::test]
fn tabs(cx: &mut TestAppContext) {
    use_sh(cx);
    let file = TempFile::named("a.txt", "abc\n");
    let window = window(cx, &file, true);
    let tabs = |cx: &mut TestAppContext| {
        workspace(window, cx).read_with(cx, |ws, cx| ws.terminal.read(cx).tabs())
    };
    let wait_for =
        |cx: &mut TestAppContext, what: &str, done: &dyn Fn(&mut TestAppContext) -> bool| {
            let end = Instant::now() + Duration::from_secs(10);
            while !done(cx) {
                assert!(Instant::now() < end, "{what}");
                std::thread::sleep(Duration::from_millis(5));
                draw(window, cx);
            }
        };
    let running = |cx: &mut TestAppContext| {
        workspace(window, cx).read_with(cx, |ws, cx| ws.running(cx).len())
    };
    keys(window, cx, "ctrl-`");
    type_line(
        window,
        cx,
        r"sleep 0.2; printf '\033]0;agent\007'; echo $((40 + 2))",
    );
    keys(window, cx, "ctrl-shift-t");
    assert_eq!(tabs(cx), (1, 2));
    type_line(window, cx, "echo $((50 + 5)); cat");
    wait(window, cx, "55");
    assert!(!screen(window, cx).contains("42"));
    // Named by its program while hidden.
    wait_for(cx, "named", &|cx| {
        workspace(window, cx).read_with(cx, |ws, cx| ws.terminal.read(cx).titles(cx)[0] == "agent")
    });
    keys(window, cx, "ctrl-pagedown");
    assert_eq!(tabs(cx), (0, 2), "around the end");
    wait(window, cx, "42");

    // `cat` runs in the other: asks.
    keys(window, cx, "ctrl-pageup");
    wait_for(cx, "running", &|cx| running(cx) == 1);
    keys(window, cx, "ctrl-shift-w");
    assert!(cx.has_pending_prompt());
    cx.simulate_prompt_answer("Cancel");
    draw(window, cx);
    assert_eq!(tabs(cx), (1, 2));
    keys(window, cx, "ctrl-shift-w");
    cx.simulate_prompt_answer("End");
    draw(window, cx);
    assert_eq!(tabs(cx), (0, 1));

    // `exit` closes a tab; the keyboard goes to the other.
    keys(window, cx, "ctrl-shift-t");
    type_line(window, cx, "exit");
    wait_for(cx, "closed", &|cx| tabs(cx) == (0, 1));
    type_line(window, cx, "echo $((60 + 6))");
    wait(window, cx, "66");

    // The last one: the panel hides, and has a new one when it is back.
    keys(window, cx, "ctrl-shift-w");
    assert!(!shown(window, cx));
    keys(window, cx, "z");
    assert_eq!(active_text(window, cx).as_deref(), Some("zabc\n"));
    keys(window, cx, "ctrl-`");
    type_line(window, cx, "echo $((70 + 7))");
    wait(window, cx, "77");
    assert!(!screen(window, cx).contains("66"));
}

/// `Ctrl+click`: a file opens at its line, a web address in the browser.
#[gpui_kit::test]
fn links(cx: &mut TestAppContext) {
    use gpui_kit::{Modifiers, VisualTestContext, size};
    use_sh(cx);
    let file = TempFile::named("a.txt", "abc\n");
    let other = file.0.with_file_name("notes.txt");
    std::fs::write(&other, "one\ntwo\nthree\n").unwrap();
    let window = window(cx, &file, true);
    VisualTestContext::from_window(window.into(), cx)
        .simulate_resize(size(gpui_kit::px(1200.), gpui_kit::px(800.)));
    keys(window, cx, "ctrl-`");
    let url = format!("https://x.io/{}", "a".repeat(300));
    // The line typed is cleared: rows are known.
    let show = format!(
        r"PS1='$ '; clear; echo 'in notes.txt:3: no gone.txt'; echo {url}; echo do''ne; mkdir -p d; cd d; echo x > in.txt; echo in.txt"
    );
    type_line(window, cx, &show);
    wait(window, cx, "done\nin.txt");
    let click = |cx: &mut TestAppContext, column, row, mods| {
        let at = workspace(window, cx).read_with(cx, |ws, cx| {
            ws.terminal.read(cx).cell_place(column, row, cx).unwrap()
        });
        let mut vcx = VisualTestContext::from_window(window.into(), cx);
        vcx.simulate_mouse_move(at, None, mods);
        vcx.run_until_parked();
        vcx.simulate_click(at, mods);
        draw(window, cx);
    };
    let ctrl = cx.update(|cx| Modifiers::secondary_key(cx));
    let opened = |cx: &mut TestAppContext| active_text(window, cx).unwrap();

    click(cx, 5, 0, Modifiers::none());
    click(cx, 21, 0, ctrl);
    assert_eq!(
        opened(cx),
        "abc\n",
        "not without Ctrl, nor a file not there"
    );
    click(cx, 5, 0, ctrl);
    assert_eq!(opened(cx), "one\ntwo\nthree\n");
    // At its line, with the keyboard.
    keys(window, cx, "x");
    assert_eq!(opened(cx), "one\ntwo\nxthree\n");

    // Wrapped, from its second row.
    click(cx, 5, 2, ctrl);
    assert_eq!(cx.opened_url().as_deref(), Some(&*url));

    // In the folder the shell went to (only Linux tells).
    if cfg!(target_os = "linux") {
        // The click gave it the keyboard.
        type_line(window, cx, "clear; echo in.txt; echo cle''ared");
        wait(window, cx, "in.txt\ncleared");
        click(cx, 2, 0, ctrl);
        assert_eq!(opened(cx), "x\n");
    }
}

/// `Ctrl` held over a word at the right, and the terminal gets narrower.
#[gpui_kit::test]
fn narrower_than_the_word_pointed_at(cx: &mut TestAppContext) {
    use gpui_kit::{Modifiers, VisualTestContext, px, size};
    use_sh(cx);
    let file = TempFile::named("a.txt", "abc\n");
    let window = window(cx, &file, true);
    let resize = |cx: &mut TestAppContext, width: f32| {
        VisualTestContext::from_window(window.into(), cx)
            .simulate_resize(size(px(width), px(800.)));
        draw(window, cx);
    };
    resize(cx, 1500.);
    keys(window, cx, "ctrl-`");
    let show =
        r"PS1='$ '; clear; set -- $(stty size); printf '%*s\n' $(($2 - 1)) word; echo do''ne";
    type_line(window, cx, show);
    wait(window, cx, "done");
    let first = screen(window, cx).lines().next().unwrap().to_string();
    assert!(first.ends_with("word"), "{first:?}");
    let at = workspace(window, cx).read_with(cx, |ws, cx| {
        let terminal = ws.terminal.read(cx);
        terminal.cell_place(first.len() - 2, 0, cx).unwrap()
    });
    let mut vcx = VisualTestContext::from_window(window.into(), cx);
    vcx.simulate_mouse_move(at, None, Modifiers::none());
    type_line(window, cx, "sleep 0.3; echo la''ter");
    let ctrl = cx.update(|cx| Modifiers::secondary_key(cx));
    VisualTestContext::from_window(window.into(), cx).simulate_modifiers_change(ctrl);
    draw(window, cx);
    resize(cx, 900.);
    wait(window, cx, "later");
}

/// What the mouse does in the editor is nothing to the terminal's selection.
#[gpui_kit::test]
fn a_selection_and_the_mouse_elsewhere(cx: &mut TestAppContext) {
    use gpui_kit::{Modifiers, MouseButton, VisualTestContext};
    use_sh(cx);
    let file = TempFile::named("a.txt", "abc\n");
    let window = window(cx, &file, true);
    keys(window, cx, "ctrl-`");
    type_line(window, cx, "PS1='$ '; clear; echo one t''wo; echo thr''ee");
    wait(window, cx, "one two\nthree");
    let place = |cx: &mut TestAppContext, column, row| {
        let ws = workspace(window, cx);
        ws.read_with(cx, |ws, cx| {
            ws.terminal.read(cx).cell_place(column, row, cx).unwrap()
        })
    };
    let (word, below) = (place(cx, 1, 0), place(cx, 3, 1));
    // In the editor, above.
    let editor = gpui_kit::point(word.x, word.y - gpui_kit::px(150.));
    let (left, none) = (MouseButton::Left, Modifiers::none());
    let mut vcx = VisualTestContext::from_window(window.into(), cx);
    vcx.simulate_event(gpui_kit::MouseDownEvent {
        position: word,
        click_count: 2,
        button: left,
        ..Default::default()
    });
    vcx.simulate_mouse_up(word, left, none);
    #[cfg(target_os = "linux")]
    {
        let primary = |cx: &mut VisualTestContext| {
            let item = cx.update(|_, cx| cx.read_from_primary());
            item.and_then(|item| item.text())
        };
        assert_eq!(primary(&mut vcx).as_deref(), Some("one"));
        let other = gpui_kit::ClipboardItem::new_string("other".into());
        vcx.update(|_, cx| cx.write_to_primary(other));
        vcx.simulate_click(editor, none);
        assert_eq!(primary(&mut vcx).as_deref(), Some("other"));
    }
    vcx.simulate_mouse_down(editor, left, none);
    vcx.simulate_mouse_move(below, left, none);
    vcx.simulate_mouse_up(below, left, none);
    let copied = |cx: &mut TestAppContext| {
        keys(window, cx, "ctrl-shift-c");
        cx.read_from_clipboard().and_then(|item| item.text())
    };
    keys(window, cx, "ctrl-`");
    assert_eq!(copied(cx).as_deref(), Some("one"));

    // Begun here, it goes on, and ends outside too.
    let mut vcx = VisualTestContext::from_window(window.into(), cx);
    vcx.simulate_mouse_down(word, left, none);
    vcx.simulate_mouse_move(below, left, none);
    vcx.simulate_mouse_up(editor, left, none);
    assert_eq!(copied(cx).as_deref(), Some("ne two\nthr"));
}

/// Dictated: it waits for the user's `Enter`, whatever is in it. The
/// microphone goes off with its tab, or with the panel.
#[cfg(feature = "speech")]
#[gpui_kit::test]
fn dictates_without_running(cx: &mut TestAppContext) {
    use crate::dictation::State;
    use mdi_speech::Dictated;
    use_sh(cx);
    let file = TempFile::new("abc\n");
    let window = window(cx, &file, true);
    keys(window, cx, "ctrl-`");
    type_line(window, cx, "PS1='$ '; echo $((40 + 2))");
    wait(window, cx, "42");
    let dictation = workspace(window, cx).read_with(cx, |ws, _| ws.dictation.clone());
    let state = |cx: &mut TestAppContext| dictation.read_with(cx, |d, _| d.state());
    let told = |event: Dictated, cx: &mut TestAppContext| {
        cx.update_window(window.into(), |_, window, cx| {
            dictation.update(cx, |d, cx| d.told(event, window, cx))
        })
        .unwrap();
        draw(window, cx);
    };
    super::speech::pretend(window, cx);
    told(Dictated::Text("echo $((50 +\n\r\u{3}".into()), cx);
    told(Dictated::Text("5))".into()), cx);
    wait(window, cx, "echo $((50 +    5))");
    std::thread::sleep(Duration::from_millis(200));
    draw(window, cx);
    assert!(!screen(window, cx).contains("55"), "not run");
    keys(window, cx, "enter");
    wait(window, cx, "55");
    assert_eq!(state(cx), Some(State::Listening));

    keys(window, cx, "ctrl-shift-t");
    let tabs = workspace(window, cx).read_with(cx, |ws, cx| ws.terminal.read(cx).tabs());
    assert_eq!(tabs, (1, 2));
    assert_eq!(state(cx), Some(State::Writing), "another tab");
    told(Dictated::Done, cx);
    super::speech::pretend(window, cx);
    keys(window, cx, "ctrl-`");
    assert!(!shown(window, cx));
    assert_eq!(state(cx), Some(State::Writing), "hidden");
    assert_eq!(active_text(window, cx).as_deref(), Some("abc\n"));
}

#[gpui_kit::test]
fn paste_with_the_menu(cx: &mut TestAppContext) {
    use_sh(cx);
    let file = TempFile::named("a.txt", "abc\n");
    let window = window(cx, &file, true);
    keys(window, cx, "ctrl-`");
    cx.write_to_clipboard(ClipboardItem::new_string("echo é$((40 + 2))".into()));
    // Nothing selected to copy: "Paste" is the first.
    super::menus::right_click(window, cx, "terminal");
    super::menus::choose(window, cx, 1);
    keys(window, cx, "enter");
    wait(window, cx, "é42");
}
