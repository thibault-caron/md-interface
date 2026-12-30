//! The line numbers in the margin.

use gpui_kit::{TestAppContext, px, size};

use crate::line_numbers::PAINTED_NUMBERS;
use crate::render::{PADDING, PAINTED_CURSOR};
use crate::{MarkdownView, SharedParse, ViewStyle, test_style};

/// The numbers painted for `text`, checked to go down the page.
fn numbers(text: &str, on: bool, cursor: Option<usize>, cx: &mut TestAppContext) -> Vec<usize> {
    let parse = SharedParse::default();
    cx.update(|cx| assert!(parse.sync(text.to_string(), cx, |_| {})));
    let style = ViewStyle {
        line_numbers: on,
        ..test_style()
    };
    let (view, cx) = cx.add_window_view(|_, cx| MarkdownView::new(parse, style, cx));
    cx.simulate_resize(size(px(800.), px(2000.)));
    view.update(cx, |v, cx| v.set_cursor(cursor, cx));
    cx.run_until_parked();
    PAINTED_NUMBERS.take();
    cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx)
    });
    let painted = PAINTED_NUMBERS.take();
    assert!(painted.is_sorted_by(|a, b| a.1 < b.1), "{painted:?}");
    painted.into_iter().map(|(n, _)| n).collect()
}

#[gpui_kit::test]
fn line_numbers(cx: &mut TestAppContext) {
    let text = "# A\n\none\ntwo\n\n```\nx\n\ny\n```\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\n---\n\n- i\n- j<br>k\n\n<!-- c -->\n\n> [!NOTE]\n> q\n";
    let expected = [1, 3, 7, 8, 9, 12, 14, 16, 18, 19, 23, 24];
    assert_eq!(numbers(text, true, None, cx), expected);
    assert!(numbers(text, false, None, cx).is_empty());
    // With a cursor: the markup shown there, empty lines.
    let cursor = text.find("x\n").unwrap();
    let expected = [1, 3, 6, 7, 8, 9, 10, 12, 14, 16, 18, 19, 23, 24];
    assert_eq!(numbers(text, true, Some(cursor), cx), expected);
    assert_eq!(numbers("a\n\n\n\nb\n", true, Some(0), cx), [1, 3, 4, 5]);
}

/// Where the text starts, in a window this wide.
fn text_left(on: bool, width: f32, cx: &mut TestAppContext) -> f32 {
    let parse = SharedParse::default();
    cx.update(|cx| assert!(parse.sync("a\n".to_string(), cx, |_| {})));
    let style = ViewStyle {
        line_numbers: on,
        ..test_style()
    };
    let (view, cx) = cx.add_window_view(|_, cx| MarkdownView::new(parse, style, cx));
    cx.simulate_resize(size(px(width), px(600.)));
    view.update(cx, |v, cx| v.set_cursor(Some(0), cx));
    cx.run_until_parked();
    PAINTED_CURSOR.take();
    cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx)
    });
    PAINTED_CURSOR.take().expect("drawn").left().as_f32()
}

/// The numbers move the text only where the margin is too small for them.
#[gpui_kit::test]
fn numbers_go_in_the_margin(cx: &mut TestAppContext) {
    for width in [1000., 1400.] {
        let (off, on) = (text_left(false, width, cx), text_left(true, width, cx));
        assert_eq!(off, (width - 820.) / 2.);
        assert_eq!(on, off, "{width}");
    }
    let (off, on) = (text_left(false, 600., cx), text_left(true, 600., cx));
    assert_eq!(off, PADDING);
    assert!(on > off && on < 60., "{on}");
}
