//! Tabs closed with the mouse.

use gpui_kit::{Modifiers, MouseButton, VisualTestContext};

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
