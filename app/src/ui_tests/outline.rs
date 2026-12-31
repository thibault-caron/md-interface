//! The outline's field and keys, and what they do to the document.

use super::menus::{choose, right_click};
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

/// Two sections of the same name: the one moved stays selected, also with
/// the keys faster than the list's wait.
#[gpui_kit::test]
fn sections_of_one_name(cx: &mut TestAppContext) {
    let file = TempFile::new("## N\n\n1\n\n## N\n\n2\n\n## N\n\n3\n");
    let window = open(cx, &file);
    settle(window, cx);
    keys(window, cx, "ctrl-2");
    keys(window, cx, "ctrl-shift-o");
    keys(window, cx, "down down");
    // No time passes in between.
    keys(window, cx, "alt-up");
    keys(window, cx, "alt-up");
    assert_eq!(text(window, cx), "## N\n\n3\n\n## N\n\n1\n\n## N\n\n2\n");
    keys(window, cx, "alt-down");
    settle(window, cx);
    keys(window, cx, "alt-down");
    settle(window, cx);
    assert_eq!(text(window, cx), "## N\n\n1\n\n## N\n\n2\n\n## N\n\n3\n");
}

/// The list changes while a heading's menu is open: its place may be
/// another's.
#[gpui_kit::test]
fn a_menu_of_an_old_list(cx: &mut TestAppContext) {
    let file = TempFile::new("# A\n\n## B\n");
    let window = open(cx, &file);
    settle(window, cx);
    keys(window, cx, "ctrl-2");
    keys(window, cx, "ctrl-shift-o");
    settle(window, cx);
    for old in [true, false] {
        right_click(window, cx, "outline-heading-1");
        if old {
            std::fs::write(&file.0, "# A\n\n## X\n\n## B\n").unwrap();
            in_main(window, cx, |m, window, cx| {
                m.file_changed(Some(&file.0), window, cx)
            });
            settle(window, cx);
            settle(window, cx);
            assert!(text(window, cx).contains("X"));
        }
        choose(window, cx, 3);
        settle(window, cx);
        let now = text(window, cx);
        assert_eq!(now.contains("\n# X"), !old, "{now:?}");
    }
}
