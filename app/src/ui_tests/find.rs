//! Find and replace: the editor's panel, in Source and in Visual.

use super::session::{draw, keys, window};
use super::*;

/// The matches, and which is the current one.
fn found(window: WindowHandle<Root>, cx: &mut TestAppContext) -> Option<(usize, Option<usize>)> {
    main_area(window, cx).read_with(cx, |m, cx| {
        let session = m.active_editor()?.read(cx).search_session();
        let matcher = &session.matcher;
        session.open.then(|| (matcher.len(), matcher.current()))
    })
}

fn type_text(window: WindowHandle<Root>, cx: &mut TestAppContext, text: &str) {
    cx.simulate_input(window.into(), text);
    draw(window, cx);
}

/// As the panel's buttons do.
fn replace(window: WindowHandle<Root>, cx: &mut TestAppContext, all: bool, with: &str) {
    in_main(window, cx, |m, window, cx| {
        let editor = m.active_editor().unwrap().clone();
        editor.update(cx, |state, cx| match all {
            true => _ = state.replace_all_search_matches(with, window, cx),
            false => _ = state.replace_current_search_match(with, window, cx),
        })
    });
    draw(window, cx);
}

const TEXT: &str = "foo **foo**\n\nbar\n\n- a foo\n";

#[gpui_kit::test]
fn find_and_replace(cx: &mut TestAppContext) {
    for mode in ["ctrl-2", "ctrl-3"] {
        let file = TempFile::named("a.md", TEXT);
        let window = window(cx, &file, true);
        keys(window, cx, mode);
        keys(window, cx, "ctrl-h");
        type_text(window, cx, "foo");
        assert_eq!(found(window, cx), Some((3, Some(0))), "{mode}");
        keys(window, cx, "enter");
        assert_eq!(found(window, cx), Some((3, Some(1))), "{mode}");
        keys(window, cx, "shift-enter");
        assert_eq!(found(window, cx), Some((3, Some(0))), "{mode}");
        assert_eq!(active_text(window, cx).unwrap(), TEXT, "{mode}");
        replace(window, cx, false, "x");
        let one = TEXT.replacen("foo", "x", 1);
        assert_eq!(active_text(window, cx).unwrap(), one, "{mode}");
        replace(window, cx, true, "x");
        let all = TEXT.replace("foo", "x");
        assert_eq!(active_text(window, cx).unwrap(), all, "{mode}");
        // The keyboard goes back to the text, and all is one undo step.
        keys(window, cx, "escape");
        assert_eq!(found(window, cx), None, "{mode}");
        keys(window, cx, "ctrl-z");
        assert_eq!(active_text(window, cx).unwrap(), one, "{mode}");
        type_text(window, cx, "y");
        assert_eq!(active_text(window, cx).unwrap().len(), one.len() + 1);
    }
}

/// Only finds, and leaves the text as it can be edited once unlocked.
#[gpui_kit::test]
fn find_when_locked(cx: &mut TestAppContext) {
    let file = TempFile::named("a.md", TEXT);
    let window = window(cx, &file, true);
    keys(window, cx, "ctrl-1 ctrl-h");
    type_text(window, cx, "foo");
    assert_eq!(found(window, cx), Some((3, Some(0))));
    replace(window, cx, true, "x");
    assert_eq!(active_text(window, cx).unwrap(), TEXT);
    keys(window, cx, "escape");
    // Locked: not typed.
    type_text(window, cx, "y");
    assert_eq!(active_text(window, cx).unwrap(), TEXT);
    keys(window, cx, "ctrl-3");
    type_text(window, cx, "y");
    assert_ne!(active_text(window, cx).unwrap(), TEXT);
    keys(window, cx, "ctrl-z");
    assert_eq!(active_text(window, cx).unwrap(), TEXT);
}

/// Finding when locked does not lose the undo history.
#[gpui_kit::test]
fn find_when_locked_keeps_undo(cx: &mut TestAppContext) {
    let file = TempFile::named("a.md", TEXT);
    let window = window(cx, &file, true);
    keys(window, cx, "ctrl-3");
    type_text(window, cx, "y");
    keys(window, cx, "ctrl-1 ctrl-f");
    type_text(window, cx, "foo");
    keys(window, cx, "escape ctrl-3 ctrl-z");
    assert_eq!(active_text(window, cx).unwrap(), TEXT);
}

/// It scrolls to the match, from the selection.
#[gpui_kit::test]
fn find_scrolls_visual(cx: &mut TestAppContext) {
    let text = "word\n\n".to_string() + &"line\n\n".repeat(200) + "word\n";
    let file = TempFile::named("a.md", &text);
    let window = window(cx, &file, true);
    let top = |cx: &mut TestAppContext| {
        main_area(window, cx).read_with(cx, |m, cx| m.session(cx).0[0].top)
    };
    keys(window, cx, "ctrl-3 ctrl-home shift-end ctrl-f");
    assert_eq!(found(window, cx), Some((2, Some(0))));
    assert_eq!(top(cx), 0);
    keys(window, cx, "enter");
    draw(window, cx);
    assert!(top(cx) > 100, "{}", top(cx));
}

/// Both are in the palette, and it opens the panel.
#[gpui_kit::test]
fn find_from_the_palette(cx: &mut TestAppContext) {
    for mode in ["ctrl-2", "ctrl-3"] {
        let file = TempFile::named("a.md", TEXT);
        let window = window(cx, &file, true);
        keys(window, cx, mode);
        keys(window, cx, "ctrl-shift-p");
        type_text(window, cx, "replace ctrl-h");
        keys(window, cx, "enter");
        type_text(window, cx, "foo");
        assert_eq!(found(window, cx).map(|f| f.0), Some(3), "{mode}");
    }
}

/// In Visual, the panel's room is its own height: less cuts it, more shows
/// the source below.
#[gpui_kit::test]
fn the_panel_fits_in_visual(cx: &mut TestAppContext) {
    let file = TempFile::named("a.md", TEXT);
    let window = window(cx, &file, true);
    keys(window, cx, "ctrl-3");
    for (key, height) in [("ctrl-f", 41.), ("ctrl-h", 69.)] {
        keys(window, cx, key);
        let text = main_area(window, cx).read_with(cx, |m, cx| {
            let editor = m.active_editor().unwrap();
            editor.read(cx).input_bounds()
        });
        let mut visual = gpui_kit::VisualTestContext::from_window(window.into(), cx);
        let bar = visual.debug_bounds("close-a.md").unwrap();
        // The `×` is in the middle of the tab bar.
        let top = bar.center().y + gpui_kit::px(12.);
        // The text begins with a padding of 8 px, cut as the rest of it.
        let panel = (text.top() - top).as_f32() - 8.;
        assert!((panel - height).abs() <= 1.5, "{key}: {panel}");
        keys(window, cx, "escape");
    }
}

/// A dead key in the page before a match: the marks wait for its end.
#[gpui_kit::test]
fn composing_before_a_match(cx: &mut TestAppContext) {
    use gpui_kit::{Focusable as _, InputHandler as _};
    let file = TempFile::named("a.md", "été\n");
    let window = window(cx, &file, true);
    keys(window, cx, "ctrl-3 ctrl-home ctrl-f");
    type_text(window, cx, "t");
    let main = main_area(window, cx);
    in_main(window, cx, |m, window, cx| {
        let view = m.shown_view().unwrap();
        window.focus(&view.focus_handle(cx), cx);
    });
    draw(window, cx);
    keys(window, cx, "ctrl-home");
    let compose = |text: &str, done: bool, cx: &mut TestAppContext| {
        cx.update_window(window.into(), |_, window, cx| {
            let input = main.update(cx, |m, cx| m.visual_input(Default::default(), cx));
            let mut input = input.unwrap();
            match done {
                false => input.replace_and_mark_text_in_range(None, text, None, window, cx),
                true => input.replace_text_in_range(None, text, window, cx),
            }
        })
        .unwrap();
        draw(window, cx);
    };
    compose("^", false, cx);
    compose("ê", true, cx);
    assert_eq!(active_text(window, cx).unwrap(), "êété\n");
    assert_eq!(found(window, cx).unwrap().0, 1);
}
