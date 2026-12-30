//! Footnotes: jumps and the pop-up.

use gpui_kit::{TestAppContext, px, size};

use crate::{MarkdownView, SharedParse, test_style};

/// A reference scrolls to its definition, the definition's label back.
#[gpui_kit::test]
fn footnotes_go_to_each_other(cx: &mut TestAppContext) {
    let mut text = "Intro[^Note].\n\n".to_string();
    for i in 0..200 {
        text.push_str(&format!("Paragraph {i}.\n\n"));
    }
    text.push_str("[^note]: The note.\n");
    let parse = SharedParse::default();
    cx.update(|cx| assert!(parse.sync(text, cx, |_| {})));
    let (view, cx) = cx.add_window_view(|_, cx| MarkdownView::new(parse.clone(), test_style(), cx));
    cx.simulate_resize(size(px(800.), px(400.)));
    let draw = |cx: &mut gpui_kit::VisualTestContext| {
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
    };
    draw(cx);
    let top = |cx: &mut gpui_kit::VisualTestContext| {
        view.update(cx, |v, _| v.list.logical_scroll_top().item_ix)
    };
    assert_eq!(top(cx), 0);
    assert!(cx.debug_bounds("footnote-note").is_none(), "off screen");
    view.update(cx, |v, cx| v.footnote_clicked("Note", true, cx));
    draw(cx);
    // The last block: the list shows it at the bottom.
    assert!(top(cx) > 150);
    let label = cx.debug_bounds("footnote-note").expect("label drawn");
    cx.simulate_click(label.center(), gpui_kit::Modifiers::none());
    draw(cx);
    assert_eq!(top(cx), 0);
}

/// Hovering a reference shows its note, 200 paragraphs away.
#[gpui_kit::test]
fn hovering_a_reference_shows_its_note(cx: &mut TestAppContext) {
    let mut text = "[^Note] starts this line.\n\n".to_string();
    for i in 0..200 {
        text.push_str(&format!("Paragraph {i}.\n\n"));
    }
    text.push_str("[^note]: The **far** note.\n\n    Its second paragraph.\n");
    let parse = SharedParse::default();
    cx.update(|cx| {
        assert!(parse.sync(text, cx, |_| {}));
    });
    let (_view, cx) =
        cx.add_window_view(|_, cx| MarkdownView::new(parse.clone(), test_style(), cx));
    cx.simulate_resize(size(px(800.), px(400.)));
    let draw = |cx: &mut gpui_kit::VisualTestContext| {
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
    };
    draw(cx);
    assert!(cx.debug_bounds("footnote-popup").is_none());
    // `[Note]` starts the first row: 16 px padding, 24 px above.
    cx.simulate_mouse_move(
        gpui_kit::point(px(38.), px(34.)),
        None,
        gpui_kit::Modifiers::none(),
    );
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(1));
    draw(cx);
    assert!(cx.debug_bounds("footnote-popup").is_some(), "note shown");
}
