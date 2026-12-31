//! Tabs closed and moved with the mouse.

use gpui_kit::{Modifiers, MouseButton, VisualTestContext, point, px};

use super::session::{draw, keys, window};
use super::*;

/// Clicks the `×` of a tab, or its middle with the middle button.
fn close(
    window: WindowHandle<Root>,
    cx: &mut TestAppContext,
    what: &'static str,
    button: MouseButton,
) {
    let mut visual = VisualTestContext::from_window(window.into(), cx);
    let at = visual.debug_bounds(what).expect(what).center();
    visual.simulate_mouse_move(at, None, Modifiers::none());
    visual.simulate_mouse_down(at, button, Modifiers::none());
    visual.simulate_mouse_up(at, button, Modifiers::none());
    draw(window, cx);
}

fn tabs(window: WindowHandle<Root>, cx: &mut TestAppContext) -> usize {
    main_area(window, cx).read_with(cx, |m, cx| m.session(cx).0.len())
}

#[gpui_kit::test]
fn closing_tabs_with_the_mouse(cx: &mut TestAppContext) {
    for button in [MouseButton::Left, MouseButton::Middle] {
        let [a, b, c] = ["a", "b", "c"].map(|t| TempFile::named(&format!("{t}.txt"), t));
        let window = window(cx, &a, true);
        for file in [&b, &c] {
            open_file(window, cx, &file.0);
            draw(window, cx);
        }
        // Another tab than the one shown, which keeps the keyboard.
        close(window, cx, "close-a.txt", button);
        assert_eq!(tabs(window, cx), 2);
        cx.simulate_input(window.into(), "x");
        assert_eq!(active_text(window, cx).as_deref(), Some("xc"));
        keys(window, cx, "ctrl-z");
        // The one shown.
        close(window, cx, "close-c.txt", button);
        assert_eq!(active_text(window, cx).as_deref(), Some("b"));
        cx.simulate_input(window.into(), "x");
        assert_eq!(active_text(window, cx).as_deref(), Some("xb"));
    }
}

/// A modified tab asks, shown or not, and "Cancel" gives the keyboard back.
#[gpui_kit::test]
fn closing_a_modified_tab_with_the_mouse(cx: &mut TestAppContext) {
    let [a, b] = ["a", "b"].map(|t| TempFile::named(&format!("{t}.txt"), t));
    let window = window(cx, &a, true);
    cx.simulate_input(window.into(), "x");
    open_file(window, cx, &b.0);
    draw(window, cx);
    for button in [MouseButton::Left, MouseButton::Middle] {
        close(window, cx, "close-a.txt", button);
        assert!(cx.has_pending_prompt());
        cx.simulate_prompt_answer("Cancel");
        draw(window, cx);
        assert_eq!(tabs(window, cx), 2);
    }
    cx.simulate_input(window.into(), "y");
    assert_eq!(active_text(window, cx).as_deref(), Some("yb"));
    close(window, cx, "close-a.txt", MouseButton::Left);
    cx.simulate_prompt_answer("Save");
    draw(window, cx);
    assert_eq!(std::fs::read_to_string(&a.0).unwrap(), "xa");
    assert_eq!(tabs(window, cx), 1);
    assert_eq!(active_text(window, cx).as_deref(), Some("yb"));
}

/// The tab of a file still being read, behind the one shown.
#[gpui_kit::test]
fn closing_a_loading_tab_with_the_mouse(cx: &mut TestAppContext) {
    let [a, b] = ["a", "b"].map(|t| TempFile::named(&format!("{t}.txt"), t));
    let window = window(cx, &a, true);
    open_file(window, cx, &b.0);
    at_once(window, cx, &[Key("ctrl-tab")]);
    // Drawn and pressed before the file is read.
    cx.update_window(window.into(), |_, window, cx| window.draw(cx).clear(cx))
        .unwrap();
    let mut visual = VisualTestContext::from_window(window.into(), cx);
    let at = visual.debug_bounds("close-b.txt").unwrap().center();
    visual.simulate_mouse_down(at, MouseButton::Middle, Modifiers::none());
    draw(window, cx);
    assert_eq!(tabs(window, cx), 1);
    assert_eq!(active_text(window, cx).as_deref(), Some("a"));
}

/// Drags a tab onto another, past its middle or not.
fn drag(
    window: WindowHandle<Root>,
    cx: &mut TestAppContext,
    from: &'static str,
    to: &'static str,
    after: bool,
) {
    let mut visual = VisualTestContext::from_window(window.into(), cx);
    // The `×` is near the end of a tab, the name before it.
    let name = |at: gpui_kit::Point<gpui_kit::Pixels>, by| point(at.x - px(by), at.y);
    let start = name(visual.debug_bounds(from).expect(from).center(), 16.);
    let end = visual.debug_bounds(to).expect(to).center();
    let end = if after { end } else { name(end, 32.) };
    let (left, none) = (MouseButton::Left, Modifiers::none());
    visual.simulate_mouse_down(start, left, none);
    visual.simulate_mouse_move(name(start, 6.), left, none);
    visual.simulate_mouse_move(end, left, none);
    visual.simulate_mouse_move(end, left, none);
    visual.simulate_mouse_up(end, left, none);
    draw(window, cx);
}

fn names(window: WindowHandle<Root>, cx: &mut TestAppContext) -> String {
    let (tabs, active) = main_area(window, cx).read_with(cx, |m, cx| m.session(cx));
    let name = |(ix, tab): (usize, &mdi_core::TabState)| {
        let name = tab.path.file_stem().unwrap().to_string_lossy();
        if ix == active {
            name.to_uppercase()
        } else {
            name.into_owned()
        }
    };
    tabs.iter().enumerate().map(name).collect()
}

/// The tab moved is shown, with the keyboard; the order is the session's, and
/// that of the keys. A file opened afterwards comes last.
#[gpui_kit::test]
fn dragging_tabs(cx: &mut TestAppContext) {
    let files = ["a", "b", "c", "d"].map(|t| TempFile::named(&format!("{t}.txt"), t));
    let window = window(cx, &files[0], true);
    for file in &files[1..3] {
        open_file(window, cx, &file.0);
        draw(window, cx);
    }
    assert_eq!(names(window, cx), "abC");
    drag(window, cx, "close-a.txt", "close-c.txt", true);
    assert_eq!(names(window, cx), "bcA");
    cx.simulate_input(window.into(), "x");
    assert_eq!(active_text(window, cx).as_deref(), Some("xa"));
    drag(window, cx, "close-c.txt", "close-b.txt", false);
    assert_eq!(names(window, cx), "Cba");
    keys(window, cx, "ctrl-tab");
    assert_eq!(names(window, cx), "cBa");
    open_file(window, cx, &files[3].0);
    draw(window, cx);
    assert_eq!(names(window, cx), "cbaD");
    drag(window, cx, "close-d.txt", "close-c.txt", false);
    assert_eq!(names(window, cx), "Dcba");
    // Onto itself: only shown.
    keys(window, cx, "ctrl-tab");
    drag(window, cx, "close-d.txt", "close-d.txt", true);
    assert_eq!(names(window, cx), "Dcba");
}

/// A modified tab shows its `×` with the mouse over it, and only then.
#[gpui_kit::test]
fn the_cross_of_a_modified_tab(cx: &mut TestAppContext) {
    let a = TempFile::named("a.txt", "a");
    let window = window(cx, &a, true);
    cx.simulate_input(window.into(), "x");
    draw(window, cx);
    let mut visual = VisualTestContext::from_window(window.into(), cx);
    let tab = visual.debug_bounds("close-a.txt").unwrap().center();
    let far = point(tab.x, tab.y + px(200.));
    for (at, shown) in [(far, "•"), (tab, "×"), (far, "•")] {
        visual.simulate_mouse_move(at, None, Modifiers::none());
        visual.run_until_parked();
        visual.update(|window, cx| window.draw(cx).clear(cx));
        assert!(visual.debug_bounds(shown).is_some(), "{shown}");
    }
}

/// Each one at its place, though tabs moved, with its cursor.
#[gpui_kit::test]
fn reopening_closed_tabs(cx: &mut TestAppContext) {
    let files = ["a", "b", "c", "d"].map(|t| TempFile::named(&format!("{t}.md"), "one\ntwo\n"));
    let window = window(cx, &files[0], true);
    keys(window, cx, "ctrl-shift-t");
    assert_eq!(names(window, cx), "A", "none was closed");
    for file in &files[1..] {
        open_file(window, cx, &file.0);
        draw(window, cx);
    }
    keys(
        window,
        cx,
        "ctrl-shift-tab ctrl-shift-tab ctrl-3 down right",
    );
    let state = |cx: &mut TestAppContext| {
        let (tabs, active) = main_area(window, cx).read_with(cx, |m, cx| m.session(cx));
        tabs[active].clone()
    };
    let before = state(cx);
    keys(window, cx, "ctrl-w ctrl-w");
    assert_eq!(names(window, cx), "aD");
    drag(window, cx, "close-d.md", "close-a.md", false);
    assert_eq!(names(window, cx), "Da");
    keys(window, cx, "ctrl-shift-t");
    assert_eq!(names(window, cx), "dCa");
    keys(window, cx, "ctrl-shift-t");
    assert_eq!(names(window, cx), "dBca");
    assert_eq!(state(cx), before);
    // The keyboard is in it, locked as any file opened.
    cx.simulate_input(window.into(), "x");
    assert_eq!(active_text(window, cx).as_deref(), Some("one\ntwo\n"));
    keys(window, cx, "ctrl-3");
    cx.simulate_input(window.into(), "x");
    assert_ne!(active_text(window, cx).as_deref(), Some("one\ntwo\n"));
    keys(window, cx, "ctrl-z ctrl-shift-t");
    assert_eq!(names(window, cx), "dBca", "no more");
}

/// One opened again since is passed over; one deleted says so.
#[gpui_kit::test]
fn reopening_a_tab_open_or_gone(cx: &mut TestAppContext) {
    let files = ["a", "b", "c"].map(|t| TempFile::named(&format!("{t}.txt"), t));
    let window = window(cx, &files[0], true);
    for file in &files[1..] {
        open_file(window, cx, &file.0);
        draw(window, cx);
    }
    // From the menu: all three, then one of them again.
    super::menus::right_click(window, cx, "close-a.txt");
    super::menus::choose(window, cx, 5);
    assert_eq!(names(window, cx), "");
    open_file(window, cx, &files[2].0);
    draw(window, cx);
    std::fs::remove_file(&files[1].0).unwrap();
    super::menus::right_click(window, cx, "close-c.txt");
    // Those closing others or on the right can't be chosen.
    keys(window, cx, "down down down down enter");
    draw(window, cx);
    assert_eq!(names(window, cx), "C");
    assert_eq!(warnings(window, cx), 1, "b.txt is gone");
    keys(window, cx, "ctrl-shift-t");
    assert_eq!(names(window, cx), "Ac");
    assert_eq!(active_text(window, cx).as_deref(), Some("a"));
}

fn warnings(window: WindowHandle<Root>, cx: &mut TestAppContext) -> usize {
    use gpui_kit::component::WindowExt as _;
    cx.update_window(window.into(), |_, window, cx| {
        window.notifications(cx).len()
    })
    .unwrap()
}

/// A file that is not text: told for a few seconds.
#[gpui_kit::test]
fn a_file_that_is_not_text(cx: &mut TestAppContext) {
    let file = TempFile::named("a.txt", "a");
    let odd = file.0.with_file_name("b.odd");
    std::fs::write(&odd, [0xff, 0xfe, 0x00]).unwrap();
    let window = window(cx, &file, true);
    open_file(window, cx, &odd);
    draw(window, cx);
    assert_eq!(names(window, cx), "A");
    let wait = |cx: &mut TestAppContext, seconds: u64| {
        for _ in 0..seconds {
            cx.executor()
                .advance_clock(std::time::Duration::from_secs(1));
            draw(window, cx);
        }
    };
    wait(cx, 5);
    assert_eq!(warnings(window, cx), 1);
    wait(cx, 6);
    assert_eq!(warnings(window, cx), 0);
}

/// A save that failed is told until it is closed.
#[cfg(unix)]
#[gpui_kit::test]
fn a_failed_save_can_be_closed(cx: &mut TestAppContext) {
    let file = TempFile::named("a.txt", "a");
    let window = window(cx, &file, true);
    cx.simulate_input(window.into(), "x");
    // A folder in its place.
    std::fs::remove_file(&file.0).unwrap();
    std::fs::create_dir(&file.0).unwrap();
    keys(window, cx, "ctrl-s");
    draw(window, cx);
    if cx.has_pending_prompt() {
        cx.simulate_prompt_answer("Overwrite");
        draw(window, cx);
    }
    let error = |cx: &mut TestAppContext| {
        main_area(window, cx).read_with(cx, |m, _| m.error().map(str::to_owned))
    };
    assert!(error(cx).unwrap().contains("a.txt"));
    let mut visual = gpui_kit::VisualTestContext::from_window(window.into(), cx);
    let button = visual.debug_bounds("close-error").unwrap().center();
    visual.simulate_click(button, gpui_kit::Modifiers::none());
    draw(window, cx);
    assert_eq!(error(cx), None);
}
