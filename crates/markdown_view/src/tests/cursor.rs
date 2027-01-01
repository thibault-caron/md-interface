//! Visual mode's cursor: moves, clicks, the markup shown.

use std::{cell::RefCell, rc::Rc};

use gpui_kit::{Entity, Modifiers, TestAppContext, VisualTestContext, point, px, size};

use crate::cursor::Motion;
use crate::render::{PADDING, PAINTED_CURSOR};
use crate::{MarkdownView, SharedParse, ViewEvent, cursor_in, test_style};

/// The view of `text`, a host that moves its cursor as asked, and the
/// links followed.
#[allow(clippy::type_complexity)]
pub(super) fn with_cursor<'a>(
    text: &str,
    cx: &'a mut TestAppContext,
) -> (
    Entity<MarkdownView>,
    Rc<RefCell<Vec<String>>>,
    &'a mut VisualTestContext,
) {
    let parse = SharedParse::default();
    cx.update(|cx| assert!(parse.sync(text.to_string(), cx, |_| {})));
    let (view, cx) = cx.add_window_view(|_, cx| MarkdownView::new(parse, test_style(), cx));
    cx.simulate_resize(size(px(800.), px(600.)));
    let source = text.to_string();
    let followed = Rc::<RefCell<Vec<String>>>::default();
    let links = followed.clone();
    cx.update(|_, cx| {
        cx.subscribe(&view, move |view, event: &ViewEvent, cx| match event {
            ViewEvent::CursorPlaced(hidden) => {
                let before = hidden.start.checked_sub(1).map(|i| source.as_bytes()[i]);
                let at = cursor_in(hidden.clone(), before);
                view.update(cx, |view, cx| view.set_cursor(Some(at), cx))
            }
            ViewEvent::LinkClicked(url) => links.borrow_mut().push(url.clone()),
            ViewEvent::Moved
            | ViewEvent::TableEdited(_)
            | ViewEvent::PropertyEdited(..)
            | ViewEvent::ValuesWanted(_)
            | ViewEvent::KeysWanted
            | ViewEvent::ImagesFound => {}
        })
        .detach();
    });
    (view, followed, cx)
}

/// Draws; where the cursor was painted.
pub(super) fn painted(cx: &mut VisualTestContext) -> Option<gpui_kit::Bounds<gpui_kit::Pixels>> {
    cx.run_until_parked();
    PAINTED_CURSOR.take();
    cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx)
    });
    PAINTED_CURSOR.take()
}

/// The spaces typed at the end of a text, and the empty line under it,
/// are not in the parse: the cursor shows there all the same.
#[gpui_kit::test]
fn the_cursor_where_no_text_is(cx: &mut TestAppContext) {
    let text = "# One  \n\nTwo\n\n\n";
    let (view, _, cx) = with_cursor(text, cx);
    let mut at = |cursor: usize| {
        view.update(cx, |v, cx| v.set_cursor(Some(cursor), cx));
        let at = painted(cx).expect("drawn");
        assert_eq!(view.read_with(cx, |v, _| v.cursor_bounds()), Some(at));
        at
    };
    let (end, one, two) = (at(5), at(6), at(7));
    assert!(end.left() < one.left() && one.left() < two.left());
    assert_eq!(end.top(), two.top());
    let (text, line) = (at(12), at(14));
    assert!(line.top() >= text.bottom());
    assert!(line.left() < text.left());
    // From there, the moves go to the texts around.
    let (up, _) = moved(&view, Motion::Row(false), false, cx);
    assert_eq!((up.pos.block, up.pos.offset), (1, 0), "straight up");
    // No block at all.
    let (view, _, cx) = with_cursor("", cx);
    view.update(cx, |v, cx| v.set_cursor(Some(0), cx));
    assert!(painted(cx).is_some());
}

/// Empty lines are drawn with a cursor, not without, each below the
/// one before.
#[gpui_kit::test]
fn empty_lines_only_with_a_cursor(cx: &mut TestAppContext) {
    let text = "a\n\n\n\nb\n";
    let (view, _, cx) = with_cursor(text, cx);
    painted(cx);
    assert!(cx.debug_bounds("empty-line-3").is_none());
    view.update(cx, |v, cx| v.set_cursor(Some(0), cx));
    painted(cx);
    assert!(cx.debug_bounds("empty-line-2").is_none(), "only a space");
    let first = cx.debug_bounds("empty-line-3").expect("drawn");
    let second = cx.debug_bounds("empty-line-4").expect("drawn");
    assert_eq!(first.bottom(), second.top());
    view.update(cx, |v, cx| v.set_cursor(None, cx));
    painted(cx);
    assert!(cx.debug_bounds("empty-line-3").is_none());
}

/// Down through empty lines out of view: each scrolls in.
#[gpui_kit::test]
fn empty_lines_scroll_into_view(cx: &mut TestAppContext) {
    let text = format!("a{}b\n", "\n".repeat(100));
    let (view, _, cx) = with_cursor(&text, cx);
    view.update(cx, |v, cx| v.set_cursor(Some(0), cx));
    painted(cx);
    for line in 1..99 {
        view.update(cx, |v, cx| v.move_cursor(Motion::Row(true), false, cx));
        painted(cx);
        let at = painted(cx).expect("drawn");
        assert_eq!(view.read_with(cx, |v, _| v.cursor), Some(line + 2));
        assert!(
            at.top() >= px(0.) && at.bottom() <= px(600.),
            "{line}: {at:?}"
        );
    }
    view.update(cx, |v, cx| v.move_cursor(Motion::Row(true), false, cx));
    assert_eq!(view.read_with(cx, |v, _| v.cursor), Some(101));
}

fn drawn_text(view: &Entity<MarkdownView>, block: usize, cx: &mut VisualTestContext) -> String {
    view.update(cx, |v, _| {
        let block = v.drawn().block(block).unwrap().block.clone();
        block.inlines.text.to_string()
    })
}

/// Shown where the cursor is, not while something is selected.
#[gpui_kit::test]
fn markup_shows_at_the_cursor(cx: &mut TestAppContext) {
    let (view, _, cx) = with_cursor("a **b** c\n\n# T\n", cx);
    painted(cx);
    assert_eq!(drawn_text(&view, 0, cx), "a b c", "no cursor");
    view.update(cx, |v, cx| v.set_cursor(Some(0), cx));
    painted(cx);
    assert_eq!(drawn_text(&view, 0, cx), "a b c");
    moved(&view, Motion::Char(true), false, cx);
    moved(&view, Motion::Char(true), false, cx);
    assert_eq!(drawn_text(&view, 0, cx), "a **b** c");
    // Selecting on, the text stays as it is.
    moved(&view, Motion::DocEdge(true), true, cx);
    assert_eq!(drawn_text(&view, 0, cx), "a **b** c");
    assert_eq!(drawn_text(&view, 1, cx), "T");
    let selected = view.read_with(cx, |v, _| v.selected_text());
    assert_eq!(selected.unwrap().lines().next(), Some("**b** c"));
    moved(&view, Motion::Char(true), false, cx);
    assert_eq!(drawn_text(&view, 0, cx), "a b c");
    assert_eq!(drawn_text(&view, 1, cx), "# T");
    view.update(cx, |v, cx| v.set_cursor(None, cx));
    painted(cx);
    assert_eq!(drawn_text(&view, 1, cx), "T");
}

/// A cursor from a newer text than the parse's: nothing is looked up in
/// the old one.
#[gpui_kit::test]
fn a_cursor_ahead_of_the_parse(cx: &mut TestAppContext) {
    let (view, _, cx) = with_cursor("é **b**\n", cx);
    for cursor in [1, 9, 500] {
        view.update(cx, |v, cx| v.set_cursor(Some(cursor), cx));
        painted(cx);
    }
}

/// A click where the cursor is drawn puts it at the same place.
#[gpui_kit::test]
fn a_click_on_the_cursor_leaves_it_there(cx: &mut TestAppContext) {
    let text = "# Title *it*\n\n- a **bold** &amp; c\n\n> q\n> r\n\n| a | bb |\n|---|---|\n| c | `d` |\n\n```\nx\nyy\n```\n\nend\n";
    let (view, _, cx) = with_cursor(text, cx);
    assert_eq!(painted(cx), None, "read-only");
    for at in [
        "itle", "t*", "a **", "old", "** &", " c\n", "r\n", "b |", "d`", "yy", "nd",
    ] {
        let at = text.find(at).unwrap();
        view.update(cx, |view, cx| view.set_cursor(Some(at), cx));
        let bounds = painted(cx).unwrap_or_else(|| panic!("not drawn at {at}"));
        // (Elsewhere, its markup would be hidden and the text not there.)
        let place = bounds.origin + point(px(0.5), bounds.size.height / 2.);
        cx.simulate_click(place, Modifiers::none());
        assert_eq!(painted(cx), Some(bounds), "at {at}");
        assert_eq!(view.read_with(cx, |v, _| v.cursor), Some(at));
    }
    // After the last line break: on a row of its own.
    let mut row = |at: usize| {
        view.update(cx, |view, cx| view.set_cursor(Some(at), cx));
        painted(cx).expect("drawn").top()
    };
    assert!(row(text.len()) > row(text.len() - 1));
}

/// With a cursor, a link needs Ctrl.
#[gpui_kit::test]
fn links_need_ctrl(cx: &mut TestAppContext) {
    let (view, followed, cx) = with_cursor("[wwwwwwww](u)\n", cx);
    painted(cx);
    // 16 px padding, 24 px above.
    let link = point(px(60.), px(34.));
    cx.simulate_click(link, Modifiers::none());
    assert_eq!(followed.take(), ["u"], "read-only");
    assert_eq!(view.read_with(cx, |v, _| v.cursor), None);
    view.update(cx, |view, cx| view.set_cursor(Some(0), cx));
    painted(cx);
    cx.simulate_click(link, Modifiers::none());
    assert!(followed.take().is_empty());
    assert!(view.read_with(cx, |v, _| v.cursor) > Some(1));
    painted(cx);
    let ctrl = cx.update(|_, cx| Modifiers::secondary_key(cx));
    cx.simulate_modifiers_change(ctrl);
    cx.simulate_click(link, ctrl);
    assert_eq!(followed.take(), ["u"]);
}

const LONG: &str = "# Title that is long enough to wrap in a narrow window, *twice* maybe\n\n---\n\nSome **bold** words, `code` and a [link](u) that go on for a good while, so that this wraps over a few rows.\nA soft break.  \nA hard one.\n\n![](a.png)\n\n- \n- one\n  - two &amp; three\n\n> quoted\n> more\n\n| a | bb | |\n|---|---|---|\n| cccc | `d` | e |\n\n```\nfn x() {\n\n    y\n}\n```\n\n<!-- c\nd -->\n\n[r]: u\n[s]: v\n\n<details>\n<summary>More</summary>\n\nhidden\n\n</details>\n\n";

fn long() -> String {
    LONG.repeat(6) + "The end.\n"
}

/// Moves; the caret, which must be drawn in view.
fn moved(
    view: &Entity<MarkdownView>,
    motion: Motion,
    extend: bool,
    cx: &mut VisualTestContext,
) -> (crate::cursor::Caret, gpui_kit::Bounds<gpui_kit::Pixels>) {
    view.update(cx, |view, cx| view.move_cursor(motion, extend, cx));
    // A move out of view takes a few frames.
    for _ in 0..5 {
        painted(cx);
    }
    let bounds = painted(cx);
    view.read_with(cx, |view, _| {
        assert!(!view.is_moving(), "{motion:?} not done");
        let caret = view.caret().unwrap();
        let bounds = bounds.unwrap_or_else(|| panic!("{motion:?}: {caret:?} not drawn"));
        let screen = view.list.viewport_bounds();
        let inside =
            bounds.top() >= screen.top() - px(0.5) && bounds.bottom() <= screen.bottom() + px(0.5);
        assert!(inside, "{motion:?}: {caret:?} at {bounds:?}");
        (caret, bounds)
    })
}

/// Goes to the end with `motion`, then back; each move goes further.
/// The number of moves each way.
fn there_and_back(motion: fn(bool) -> Motion, cx: &mut TestAppContext) -> (usize, usize) {
    let (view, _, cx) = with_cursor(&long(), cx);
    cx.simulate_resize(size(px(420.), px(300.)));
    view.update(cx, |view, cx| view.set_cursor(Some(0), cx));
    painted(cx);
    let mut counts = [0, 0];
    for (count, forward) in counts.iter_mut().zip([true, false]) {
        let doc = view.read_with(cx, |view, _| view.parsed());
        let folds = view.read_with(cx, |view, _| view.folds.clone());
        let last = doc
            .first_or_last(!forward, |ix| folds.is_shown(ix))
            .unwrap();
        // By source bytes: the markup comes and goes in the text.
        let place = |cx: &mut VisualTestContext| {
            view.read_with(cx, |view, _| (view.cursor.unwrap(), view.caret().unwrap()))
        };
        let mut at = place(cx);
        loop {
            moved(&view, motion(forward), false, cx);
            let to = place(cx);
            if to.0 == at.0 && to.1.row_end == at.1.row_end {
                break;
            }
            // The end of a row and the start of the next: one place.
            let further = if forward { to.0 >= at.0 } else { to.0 <= at.0 };
            assert!(further, "{at:?} -> {to:?}");
            (at, *count) = (to, *count + 1);
            assert!(*count < 5000, "stuck near {at:?}");
        }
        assert_eq!(at.1.pos, last, "forward: {forward}");
    }
    (counts[0], counts[1])
}

#[gpui_kit::test]
fn char_by_char_and_back(cx: &mut TestAppContext) {
    let (there, back) = there_and_back(Motion::Char, cx);
    assert!(there > 1000 && back > 1000, "{there}, {back}");
}

/// Left stops where Right does, but for the fences and tags around a
/// text: a move into it goes to the text itself.
#[gpui_kit::test]
fn the_same_places_both_ways(cx: &mut TestAppContext) {
    let text = LONG.to_string() + "The end.\n";
    let (view, _, cx) = with_cursor(&text, cx);
    view.update(cx, |view, cx| view.set_cursor(Some(0), cx));
    painted(cx);
    let mut seen = [true, false].map(|forward| {
        let mut seen = std::collections::BTreeSet::new();
        while seen.insert(view.read_with(cx, |v, _| v.cursor.unwrap())) {
            moved(&view, Motion::Char(forward), false, cx);
        }
        seen
    });
    // Where the cursor was put, not come to: before the `# `.
    seen[0].remove(&0);
    seen[1].remove(&0);
    for &at in seen[0].symmetric_difference(&seen[1]) {
        let line = text[..at].rfind('\n').map_or(0, |i| i + 1);
        let skipped = ["```", "<details>", "<summary>"];
        let known = skipped.iter().any(|m| text[line..].starts_with(m));
        assert!(known, "at {at}: {:?}", &text[line..at]);
    }
}

#[gpui_kit::test]
fn row_by_row_and_back(cx: &mut TestAppContext) {
    let (there, back) = there_and_back(Motion::Row, cx);
    // A row can wrap or not with the markup of the place it is reached by.
    assert!(there > 90 && there.abs_diff(back) <= 6, "{there}, {back}");
}

#[gpui_kit::test]
fn page_by_page_and_back(cx: &mut TestAppContext) {
    let (there, back) = there_and_back(Motion::Page, cx);
    assert!(
        (5..60).contains(&there) && there.abs_diff(back) <= 3,
        "{there}, {back}"
    );
}

/// The ends of each row of a wrapped line; up and down keep the column.
#[gpui_kit::test]
fn rows_of_a_wrapped_line(cx: &mut TestAppContext) {
    let text = "wide words ".repeat(20) + "\n\nab\n\n" + &"wide words ".repeat(20) + "\n";
    let (view, _, cx) = with_cursor(&text, cx);
    cx.simulate_resize(size(px(420.), px(600.)));
    view.update(cx, |view, cx| view.set_cursor(Some(3), cx));
    painted(cx);
    let mut go = |motion| moved(&view, motion, false, cx);
    let (_, start) = go(Motion::RowEdge(false));
    let (first_end, end) = go(Motion::RowEdge(true));
    assert!(end.top() == start.top() && end.left() > start.left() + px(200.));
    // Again: it stays on its row.
    assert_eq!(go(Motion::RowEdge(true)).1, end);
    assert_eq!(go(Motion::RowEdge(false)).1, start);
    let (below, second) = go(Motion::Row(true));
    assert_eq!(second.left(), start.left());
    assert_eq!(second.top(), start.top() + start.size.height);
    assert_eq!(below.pos, first_end.pos, "one place, two rows");
    assert_eq!(go(Motion::RowEdge(false)).1, second);
    // Over a short line, back to the same column.
    for _ in 0..4 {
        go(Motion::Char(true));
    }
    let column = go(Motion::Char(true)).1.left();
    let mut seen = Vec::new();
    loop {
        let (caret, bounds) = go(Motion::Row(true));
        seen.push(bounds.left());
        if caret.pos.block == 2 {
            break;
        }
    }
    assert!(seen[seen.len() - 2] < column, "the short line");
    assert!((*seen.last().unwrap() - column).abs() < px(0.1));
}

#[gpui_kit::test]
fn shift_selects(cx: &mut TestAppContext) {
    let (view, _, cx) = with_cursor("one **two** three\n\nfour\n", cx);
    view.update(cx, |view, cx| view.set_cursor(Some(0), cx));
    painted(cx);
    let selected = |cx: &mut VisualTestContext| {
        view.read_with(cx, |view, _| view.selected_text().unwrap_or_default())
    };
    moved(&view, Motion::Word(true), false, cx);
    moved(&view, Motion::Word(true), true, cx);
    assert_eq!(selected(cx), " two");
    moved(&view, Motion::Row(true), true, cx);
    assert_eq!(selected(cx), " two three\n\nfour");
    moved(&view, Motion::Char(false), true, cx);
    assert_eq!(selected(cx), " two three\n\nfou");
    // Left: to its start, nothing selected.
    let (caret, _) = moved(&view, Motion::Char(false), false, cx);
    assert_eq!((caret.pos.block, caret.pos.offset), (0, 3));
    assert_eq!(selected(cx), "");
}

/// Two keys before the host answers: two moves.
#[gpui_kit::test]
fn quick_keys_all_count(cx: &mut TestAppContext) {
    let (view, _, cx) = with_cursor("a **b** c\n", cx);
    view.update(cx, |view, cx| {
        view.set_cursor(Some(0), cx);
        for _ in 0..4 {
            view.move_cursor(Motion::Char(true), false, cx);
        }
        assert_eq!(view.caret().unwrap().pos.offset, 4);
    });
}

/// Centered and right-aligned cells: the cursor is where the text is
/// drawn, wrapped or not, and so are clicks and links.
#[gpui_kit::test]
fn aligned_cells(cx: &mut TestAppContext) {
    let long = "wide words ".repeat(12);
    let text = format!(
        "|test|yolo|help|\n|:---:|---:|---|\n|hello|testy|hehe|\n|{long}|{long}|x|\n|[wwww](u)|[wwww](v)||\n"
    );
    let (view, followed, cx) = with_cursor(&text, cx);
    view.update(cx, |view, cx| view.set_cursor(Some(0), cx));
    painted(cx);
    let at = |cell: usize, offset: usize, cx: &mut VisualTestContext| {
        let source = view.read_with(cx, |view, _| {
            let pos = mdi_markdown::selection::TextPos::new(0, cell, offset);
            view.parsed()
                .source_of(pos, mdi_markdown::Side::After)
                .unwrap()
        });
        view.update(cx, |view, cx| {
            view.placed = None;
            view.set_cursor(Some(source), cx);
            cx.notify();
        });
        painted(cx).expect("drawn")
    };
    // Three columns of the same width in the text's width.
    let column = px((800. - 2. * PADDING) / 3.);
    let near = |a: gpui_kit::Pixels, b: gpui_kit::Pixels| (a - b).abs() < px(3.);
    for row in [0, 1] {
        let len = [4, 5][row];
        let start = at(row * 3, 0, cx).left();
        let end = at(row * 3, len, cx).left();
        assert!(end - start > px(10.));
        assert!(
            near((start + end) / 2., px(PADDING) + column / 2.),
            "centered"
        );
        let end = at(row * 3 + 1, len, cx).left();
        assert!(
            near(end, px(PADDING) + column * 2. - px(8.)),
            "right: {end:?}"
        );
    }
    // Each place of the wrapped ones: a click on it finds it.
    for cell in [6, 7] {
        let mut tops = std::collections::BTreeSet::new();
        for offset in 0..long.trim_end().len() {
            let bounds = at(cell, offset, cx);
            tops.insert(bounds.top().as_f32() as i32);
            let place = bounds.origin + point(px(0.5), bounds.size.height / 2.);
            cx.simulate_click(place, Modifiers::none());
            let caret = view.read_with(cx, |view, _| view.caret().unwrap());
            assert_eq!((caret.pos.cell, caret.pos.offset), (cell, offset));
        }
        assert!(tops.len() > 2, "wraps");
    }
    // Links, clicked near both ends of their text.
    for (cell, url) in [(9, "u"), (10, "v")] {
        view.update(cx, |view, cx| view.set_cursor(None, cx));
        painted(cx);
        let place = |offset: usize, cx: &mut VisualTestContext| {
            view.read_with(cx, |view, _| {
                let pos = mdi_markdown::selection::TextPos::new(0, cell, offset);
                let rows = view.rows.borrow();
                crate::cursor::Caret::at(pos)
                    .origin(&rows[&0][cell])
                    .unwrap()
            })
        };
        let (start, end) = (place(0, cx), place(4, cx));
        for x in [start.x + px(3.), end.x - px(3.)] {
            view.update(cx, |view, _| view.selection = None);
            cx.simulate_click(point(x, start.y + px(8.)), Modifiers::none());
            assert_eq!(followed.take(), [url]);
        }
        view.update(cx, |view, cx| view.set_cursor(Some(0), cx));
    }
}

/// A click on a rule or an image shows its markup; around a rule, nothing
/// moves.
#[gpui_kit::test]
fn a_click_on_a_rule_or_an_image(cx: &mut TestAppContext) {
    let (view, _, cx) = with_cursor("a\n\n---\n\nb\n\n![](x.png)\n\nc\n", cx);
    view.update(cx, |v, cx| v.set_cursor(Some(0), cx));
    painted(cx);
    let top = |block: usize, cx: &mut VisualTestContext| {
        view.read_with(cx, |v, _| v.rows.borrow()[&block][0].layout.bounds())
    };
    let (rule, below) = (top(1, cx), top(2, cx));
    cx.simulate_click(rule.center() + point(px(100.), px(0.)), Modifiers::none());
    let cursor = painted(cx).unwrap();
    assert_eq!(view.read_with(cx, |v, _| v.cursor), Some(3));
    assert_eq!(drawn_text(&view, 1, cx), "---");
    assert!((cursor.center().y - rule.center().y).abs() < px(1.));
    assert_eq!(top(2, cx), below);
    let image = top(3, cx).center();
    cx.simulate_click(image, Modifiers::none());
    assert!(painted(cx).is_some());
    assert_eq!(drawn_text(&view, 1, cx), "");
    assert_eq!(drawn_text(&view, 3, cx), "![](x.png)");
}

/// The selection shows on the text below an image, which is centered: up to
/// its end too, from either side.
#[gpui_kit::test]
fn selection_of_a_caption_shows(cx: &mut TestAppContext) {
    let markup = "![Login](assets/login.png)";
    let (view, _, cx) = with_cursor(&format!("{markup}\n\nafter\n"), cx);
    let color = gpui_kit::hsla(0.3, 1., 0.5, 1.);
    let style = crate::ViewStyle {
        selection: color,
        ..test_style()
    };
    view.update(cx, |view, cx| {
        view.set_style(style, cx);
        view.set_cursor(Some(0), cx)
    });
    painted(cx);
    let text = view.read_with(cx, |view, _| view.rows.borrow()[&0][0].bounds());
    for (from, to) in [(0, markup.len()), (markup.len(), 0), (2, markup.len())] {
        view.update(cx, |view, cx| {
            let at = |offset| mdi_markdown::selection::TextPos::new(0, 0, offset);
            view.selection = Some((at(from), at(to)));
            cx.notify();
        });
        painted(cx);
        let quads = cx.update(|window, _| window.painted_quads());
        let scale = cx.update(|window, _| window.scale_factor());
        let mut shown = quads
            .iter()
            .filter(|q| q.background.as_solid() == Some(color));
        let shown = shown.next().expect("the selection is drawn").bounds;
        let right = (shown.origin.x + shown.size.width).as_f32() / scale;
        assert!(shown.size.width.as_f32() > 0., "{from}..{to}: {shown:?}");
        assert!(
            (right - text.right().as_f32()).abs() < 1.5,
            "{from}..{to}: {right} {text:?}"
        );
        assert!(text.left().as_f32() > 100., "centered: {text:?}");
    }
}
