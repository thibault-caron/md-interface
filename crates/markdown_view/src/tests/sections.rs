//! Folded sections, and following another view.

use gpui_kit::{Modifiers, TestAppContext, VisualTestContext, px, size};

use crate::{MarkdownView, SharedParse, test_style};

/// Following Source: a closed section stays closed, its title at the top;
/// a view at its end stays there.
#[gpui_kit::test]
fn follows_another_view(cx: &mut TestAppContext) {
    let lines = "line\n\n".repeat(100);
    let text =
        format!("{lines}<details>\n<summary>More</summary>\n\ninside\n\n</details>\n\n{lines}");
    let inside = text.find("inside").unwrap();
    let parse = SharedParse::default();
    cx.update(|cx| assert!(parse.sync(text.clone(), cx, |_| {})));
    let (view, cx) = cx.add_window_view(|_, cx| MarkdownView::new(parse, test_style(), cx));
    cx.simulate_resize(size(px(800.), px(600.)));
    let mut follow = |offset: usize, at_end: bool| {
        view.update(cx, |view, cx| {
            view.follow(offset, at_end);
            cx.notify();
        });
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        view.read_with(cx, |view, _| (view.list.item_count(), view.place(offset)))
    };
    let (rows, _) = follow(0, false);
    let (still, title) = follow(inside, false);
    assert_eq!(still, rows, "the section was opened");
    assert_eq!(title, text.find("<details>"));
    // At the end, any place further down is as good as shown.
    assert_eq!(follow(text.len() - 3, false).1, None);
    // The other view is at its end: this one, further down, stays.
    assert!(follow(0, true).1.is_some_and(|top| top > inside));
}

/// Link definitions fill the end of the file: they show no block, the
/// view goes to its end.
#[gpui_kit::test]
fn follows_past_the_last_block(cx: &mut TestAppContext) {
    let text = "line\n\n".repeat(100) + &"[a]: b\n".repeat(100);
    let parse = SharedParse::default();
    cx.update(|cx| assert!(parse.sync(text.clone(), cx, |_| {})));
    let (view, cx) = cx.add_window_view(|_, cx| MarkdownView::new(parse, test_style(), cx));
    cx.simulate_resize(size(px(800.), px(600.)));
    let draw = |cx: &mut VisualTestContext| {
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
    };
    draw(cx);
    let at = text.len() - 100;
    view.update(cx, |view, cx| {
        view.follow(at, false);
        cx.notify();
    });
    draw(cx);
    view.read_with(cx, |view, _| {
        assert!(view.list.logical_scroll_top().item_ix > 50);
        assert_eq!(view.place(at), None, "Source stays where it is");
    });
}

/// Before the first parse is done: a closed section stays closed.
#[gpui_kit::test]
fn follows_before_the_first_parse(cx: &mut TestAppContext) {
    let text = "a\n\n<details>\n<summary>More</summary>\n\ninside\n\n</details>\n\nb\n";
    let parse = SharedParse::default();
    let (view, cx) = cx.add_window_view(|_, cx| MarkdownView::new(parse.clone(), test_style(), cx));
    view.update(cx, |view, _| {
        view.follow(text.find("inside").unwrap(), false)
    });
    cx.update(|_, cx| assert!(parse.sync(text.to_string(), cx, |_| {})));
    view.update(cx, |view, _| {
        view.catch_up();
        assert_eq!(view.list.item_count(), 3);
    });
}

/// A link in a title is followed; the section stays as it is.
#[gpui_kit::test]
fn links_in_a_title(cx: &mut TestAppContext) {
    let text =
        "<details>\n<summary>\n\n[wwwwwwwwwwwwwwwwwwww](u)\n\n</summary>\n\ninside\n\n</details>\n";
    let parse = SharedParse::default();
    cx.update(|cx| assert!(parse.sync(text.to_string(), cx, |_| {})));
    let (view, cx) = cx.add_window_view(|_, cx| MarkdownView::new(parse, test_style(), cx));
    cx.simulate_resize(size(px(800.), px(600.)));
    let clicked = std::rc::Rc::new(std::cell::Cell::new(0));
    let seen = clicked.clone();
    cx.update(|_, cx| {
        cx.subscribe(&view, move |_, _: &crate::ViewEvent, _| {
            seen.set(seen.get() + 1)
        })
        .detach();
    });
    let draw = |cx: &mut VisualTestContext| {
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
    };
    draw(cx);
    let rows = view.read_with(cx, |v, _| v.list.item_count());
    let title = (0..4)
        .find_map(|ix| cx.debug_bounds(["details-0", "details-1", "details-2", "details-3"][ix]));
    let title = title.expect("title");
    let link = gpui_kit::point(
        title.left() + test_style().font_size * crate::render::INDENT + px(20.),
        title.top() + px(12.),
    );
    cx.simulate_click(link, Modifiers::default());
    draw(cx);
    assert_eq!(clicked.get(), 1, "followed");
    assert_eq!(view.read_with(cx, |v, _| v.list.item_count()), rows);
    assert!(!view.read_with(cx, |v, _| v.dragging));
    // Next to the link: the section opens.
    cx.simulate_click(
        title.origin + gpui_kit::point(px(4.), px(12.)),
        Modifiers::default(),
    );
    draw(cx);
    assert!(view.read_with(cx, |v, _| v.list.item_count()) > rows);
}

/// A click on a `<details>` title shows its blocks and hides them
/// again; copy takes what is hidden; a link into it opens it.
#[gpui_kit::test]
fn sections_fold(cx: &mut TestAppContext) {
    let text = "<!-- note -->\n\nbefore\n\n<details>\n<summary>More</summary>\n\n- in<a id=\"spot\"></a>side\n\n## Deep\n\n</details>\n\nafter\n";
    let parse = SharedParse::default();
    cx.update(|cx| assert!(parse.sync(text.to_string(), cx, |_| {})));
    let (view, cx) = cx.add_window_view(|_, cx| MarkdownView::new(parse.clone(), test_style(), cx));
    cx.simulate_resize(size(px(800.), px(600.)));
    let draw = |cx: &mut VisualTestContext| {
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
    };
    let copied = |cx: &mut VisualTestContext| {
        view.update(cx, |view, cx| {
            view.select_all(cx);
            let text = view.selected_text().unwrap();
            view.selection = None;
            text
        })
    };
    let rows = |cx: &mut VisualTestContext| view.read_with(cx, |v, _| v.list.item_count());
    draw(cx);
    assert_eq!(rows(cx), 4); // Comment, before, title, after.
    assert_eq!(copied(cx), "before\n\nMore\n\ninside\n\nDeep\n\nafter");

    for open in [true, false] {
        let at = cx.debug_bounds("details-2").expect("title").center();
        cx.simulate_click(at, Modifiers::default());
        draw(cx);
        assert_eq!(rows(cx), if open { 7 } else { 4 });
        assert!(copied(cx).contains("inside"));
    }
    // Two quick clicks: open, closed.
    let at = cx.debug_bounds("details-2").expect("title").center();
    for click_count in [1, 2] {
        let (button, modifiers) = (gpui_kit::MouseButton::Left, Modifiers::default());
        cx.simulate_event(gpui_kit::MouseDownEvent {
            position: at,
            modifiers,
            button,
            click_count,
            first_mouse: false,
        });
        cx.simulate_event(gpui_kit::MouseUpEvent {
            position: at,
            modifiers,
            button,
            click_count,
        });
        draw(cx);
        assert_eq!(rows(cx), if click_count == 1 { 7 } else { 4 });
    }
    assert!(view.update(cx, |view, _| view.scroll_to_anchor("deep")));
    draw(cx);
    assert_eq!(rows(cx), 7);
    // Same for an `<a id>` in it.
    view.update(cx, |view, _| view.toggle_section(2));
    assert_eq!(rows(cx), 4);
    assert!(view.update(cx, |view, _| view.scroll_to_anchor("spot")));
    assert_eq!(rows(cx), 7);

    // Typed above, the section stays open.
    let new = format!("typed\n\n{text}");
    parse.note_edit(0, 7, new.len());
    cx.update(|_, cx| assert!(parse.sync(new, cx, |_| {})));
    view.update(cx, |_, cx| cx.notify());
    draw(cx);
    assert_eq!(rows(cx), 8);
}
