//! The outline's field and keys, and what they do to the document.

use super::session::{draw, keys};
use super::*;

fn settle(window: WindowHandle<Root>, cx: &mut TestAppContext) {
    cx.run_until_parked();
    // The list waits for typing to stop.
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(1));
    draw(window, cx);
}

fn text(window: WindowHandle<Root>, cx: &mut TestAppContext) -> String {
    active_text(window, cx).unwrap()
}

const TEXT: &str = "# T\n\n## One\n\n1\n\n### Deep\n\n## Two\n\n2\n";

/// In Source and in Visual: the section selected moves, stays selected, and
/// the field keeps the keyboard; one undo step.
#[gpui_kit::test]
fn sections_move_from_the_outline(cx: &mut TestAppContext) {
    for mode in ["ctrl-2", "ctrl-3"] {
        let file = TempFile::new(TEXT);
        let window = open(cx, &file);
        settle(window, cx);
        keys(window, cx, mode);
        keys(window, cx, "ctrl-shift-o");
        cx.update_window(window.into(), |_, window, cx| window.input("tw", cx))
            .unwrap();
        keys(window, cx, "alt-up");
        settle(window, cx);
        let moved = "# T\n\n## Two\n\n2\n\n## One\n\n1\n\n### Deep\n";
        assert_eq!(text(window, cx), moved, "{mode}");
        keys(window, cx, "alt-right");
        settle(window, cx);
        assert_eq!(text(window, cx), moved.replace("## Two", "### Two"));
        keys(window, cx, "alt-left");
        settle(window, cx);
        assert_eq!(text(window, cx), moved);
        // Empties the field, then goes to the document.
        keys(window, cx, "escape");
        keys(window, cx, "enter");
        keys(window, cx, "ctrl-z");
        keys(window, cx, "ctrl-z");
        keys(window, cx, "ctrl-z");
        assert_eq!(text(window, cx), TEXT, "{mode}");
    }
}

/// Reading only: nothing changes. Nor with a heading that can't go there.
#[gpui_kit::test]
fn sections_that_stay(cx: &mut TestAppContext) {
    let file = TempFile::new(TEXT);
    let window = open(cx, &file);
    settle(window, cx);
    let edit = |edit, cx: &mut TestAppContext| {
        in_main(window, cx, |m, window, cx| {
            m.edit_section(Some(1), edit, window, cx)
        });
        settle(window, cx);
        text(window, cx)
    };
    use panel_outline::SectionEdit;
    keys(window, cx, "ctrl-1");
    assert_eq!(edit(SectionEdit::MoveDown, cx), TEXT);
    keys(window, cx, "ctrl-2");
    assert_eq!(edit(SectionEdit::MoveUp, cx), TEXT);
    assert_ne!(edit(SectionEdit::MoveDown, cx), TEXT);
}
