//! Front matter drawn as rows, and its source at the cursor.

use gpui_kit::{Modifiers, TestAppContext, point, px};

use super::cursor::{painted, with_cursor};

const TEXT: &str =
    "---\ntitle: My note\ntags: [one, two]\nsource: \"[Doc](<a b.md>)\"\n---\n\nafter\n";

#[gpui_kit::test]
fn rows_then_the_source_at_the_cursor(cx: &mut TestAppContext) {
    let (view, _, cx) = with_cursor(TEXT, cx);
    view.update(cx, |v, cx| v.set_cursor(Some(TEXT.len() - 2), cx));
    painted(cx);
    let one = cx.debug_bounds("property-3").expect("a tag");
    let two = cx.debug_bounds("property-4").expect("a tag");
    assert_eq!(one.top(), two.top());
    assert!(one.right() < two.left());

    // A click on a tag: the cursor in it, in the source.
    cx.simulate_click(two.center(), Modifiers::none());
    let at = view.read_with(cx, |v, _| v.cursor).unwrap();
    let tag = TEXT.find("two").unwrap();
    assert!((tag..=tag + 3).contains(&at), "{at}");
    painted(cx);
    assert!(cx.debug_bounds("properties").is_none());

    // And back.
    view.update(cx, |v, cx| v.set_cursor(Some(TEXT.len() - 2), cx));
    painted(cx);
    assert!(cx.debug_bounds("properties").is_some());
}

/// A file opens with its cursor at the start: the rows show all the same.
#[gpui_kit::test]
fn rows_until_the_cursor_moves(cx: &mut TestAppContext) {
    let (view, _, cx) = with_cursor(TEXT, cx);
    let mut rows = |cursor| {
        view.update(cx, |v, cx| v.set_cursor(Some(cursor), cx));
        assert!(painted(cx).is_some());
        cx.debug_bounds("properties").is_some()
    };
    assert!(rows(0));
    assert!(!rows(5));
    assert!(!rows(0), "gone back there");
}

#[gpui_kit::test]
fn its_links_open(cx: &mut TestAppContext) {
    let (view, followed, cx) = with_cursor(TEXT, cx);
    painted(cx);
    let rows = cx.debug_bounds("properties").unwrap();
    let tag = cx.debug_bounds("property-3").unwrap();
    // The last row, at the start of its value.
    let at = point(tag.left() + px(4.), rows.bottom() - px(20.));
    cx.simulate_click(at, Modifiers::none());
    assert_eq!(*followed.borrow(), ["a b.md"], "locked");
    // With a cursor: `Ctrl`+click, and the rows stay.
    view.update(cx, |v, cx| v.set_cursor(Some(TEXT.len() - 2), cx));
    painted(cx);
    let ctrl = cx.update(|_, cx| Modifiers::secondary_key(cx));
    cx.simulate_click(at, ctrl);
    assert_eq!(followed.borrow().len(), 2);
}

/// Many tags go on several lines, in the column of the values.
#[gpui_kit::test]
fn long_lists_wrap(cx: &mut TestAppContext) {
    let tags = vec!["a-long-tag"; 40].join(", ");
    let (_, _, cx) = with_cursor(&format!("---\ntags: [{tags}]\n---\n\nafter\n"), cx);
    painted(cx);
    let rows = cx.debug_bounds("properties").unwrap();
    let first = cx.debug_bounds("property-1").unwrap();
    let last = cx.debug_bounds("property-40").unwrap();
    assert!(last.top() > first.bottom());
    assert!(last.left() >= first.left() && last.right() <= rows.right());
    assert!(last.bottom() <= rows.bottom());
}
