//! Folding headings and code in Source.

use gpui_kit::component::input::RopeExt as _;

use super::session::{draw, keys, window};
use super::*;

const TEXT: &str = "\
# Title

intro

## One

first

```
code
more
```

## Two
second
line
## Three

third
";

/// The lines not hidden, by number (from 1).
fn lines(window: WindowHandle<Root>, cx: &mut TestAppContext) -> Vec<usize> {
    main_area(window, cx).read_with(cx, |m, cx| {
        let state = m.active_editor().unwrap().read(cx);
        let map = state.display_map();
        let all = 0..state.text().lines_len();
        all.filter(|row| !map.is_buffer_line_hidden(*row))
            .map(|row| row + 1)
            .collect()
    })
}

fn cursor(window: WindowHandle<Root>, cx: &mut TestAppContext) -> usize {
    main_area(window, cx).read_with(cx, |m, cx| {
        let state = m.active_editor().unwrap().read(cx);
        state.cursor_position().line as usize + 1
    })
}

fn start(cx: &mut TestAppContext, text: &str) -> (TempFile, WindowHandle<Root>) {
    let file = TempFile::named("a.md", text);
    let window = window(cx, &file, true);
    keys(window, cx, "ctrl-2 ctrl-home");
    (file, window)
}

/// The title stays open: it holds all the rest. The blank line before the
/// next heading stays too.
const FOLDED: [usize; 9] = [1, 2, 3, 4, 5, 13, 14, 17, 20];

#[gpui_kit::test]
fn fold_all_and_one(cx: &mut TestAppContext) {
    let (_file, window) = start(cx, TEXT);
    let all: Vec<_> = (1..=20).collect();
    assert_eq!(lines(window, cx), all);
    keys(window, cx, "ctrl-end ctrl-k ctrl-0");
    assert_eq!(lines(window, cx), FOLDED);
    keys(window, cx, "ctrl-k ctrl-j");
    assert_eq!(lines(window, cx), all);
    // In the code, then in the section around it: the cursor stays seen.
    keys(
        window,
        cx,
        "ctrl-home down down down down down down down down down",
    );
    assert_eq!(cursor(window, cx), 10);
    keys(window, cx, "ctrl-k ctrl-l");
    assert_eq!(cursor(window, cx), 9);
    assert_eq!(lines(window, cx).len(), 18);
    keys(window, cx, "ctrl-k ctrl-l");
    assert_eq!(lines(window, cx), all);
    keys(window, cx, "up up ctrl-k ctrl-l");
    assert_eq!(cursor(window, cx), 5);
    assert_eq!(
        lines(window, cx),
        [vec![1, 2, 3, 4, 5], (13..=20).collect()].concat()
    );
}

/// Typing elsewhere keeps the folds, and lines above move them; the ranges
/// follow what is typed.
#[gpui_kit::test]
fn folds_follow_the_edits(cx: &mut TestAppContext) {
    let (_file, window) = start(cx, TEXT);
    keys(window, cx, "ctrl-k ctrl-0 down down");
    cx.simulate_input(window.into(), "x");
    draw(window, cx);
    assert_eq!(lines(window, cx), FOLDED);
    keys(window, cx, "enter");
    let moved = FOLDED.map(|line| if line > 3 { line + 1 } else { line });
    assert_eq!(lines(window, cx), [&[1, 2, 3, 4], &moved[3..]].concat());
    keys(window, cx, "ctrl-z ctrl-z");
    assert_eq!(lines(window, cx), FOLDED);
    // A heading typed: a new section, at once.
    keys(window, cx, "ctrl-k ctrl-j ctrl-end");
    cx.simulate_input(window.into(), "# New\n\na\nb\n");
    draw(window, cx);
    keys(window, cx, "up ctrl-k ctrl-l");
    assert_eq!(cursor(window, cx), 20);
    assert_eq!(lines(window, cx).last(), Some(&24));
    assert_eq!(lines(window, cx).len(), 21);
}

/// What is gone to is never hidden.
#[gpui_kit::test]
fn going_to_a_folded_place_opens_it(cx: &mut TestAppContext) {
    let (_file, window) = start(cx, TEXT);
    let third = TEXT.find("third").unwrap();
    let fold = |cx: &mut TestAppContext| {
        keys(window, cx, "ctrl-home ctrl-k ctrl-0");
        assert_eq!(lines(window, cx), FOLDED);
    };
    // As the outline, a link or `F8`.
    fold(cx);
    in_main(window, cx, |m, window, cx| m.reveal(third, window, cx));
    draw(window, cx);
    assert!(lines(window, cx).contains(&19));
    assert!(!lines(window, cx).contains(&7), "the others stay");
    // The search, which leaves the cursor where it is.
    fold(cx);
    keys(window, cx, "ctrl-f");
    cx.simulate_input(window.into(), "third");
    draw(window, cx);
    assert!(lines(window, cx).contains(&19));
    keys(window, cx, "escape");
    // The arrows go over a fold.
    fold(cx);
    keys(window, cx, "down down down down down");
    assert_eq!(cursor(window, cx), 13);
    assert_eq!(lines(window, cx), FOLDED);
}

/// Visual shows all, edits what is folded in Source, and comes back.
#[gpui_kit::test]
fn folds_and_visual(cx: &mut TestAppContext) {
    let (_file, window) = start(cx, TEXT);
    keys(window, cx, "ctrl-k ctrl-0 ctrl-3 ctrl-end");
    cx.simulate_input(window.into(), "x");
    draw(window, cx);
    assert_eq!(
        active_text(window, cx).unwrap(),
        TEXT.replace("third", "thirdx")
    );
    keys(window, cx, "ctrl-2");
    let shown = lines(window, cx);
    assert!(shown.contains(&19) && !shown.contains(&7), "{shown:?}");
}

/// With thousands of sections, the ranges come after a pause.
#[gpui_kit::test]
fn folds_of_a_big_file(cx: &mut TestAppContext) {
    let text = "# H\n\na\n\n".repeat(4000);
    let (_file, window) = start(cx, &text);
    let count = |cx: &mut TestAppContext| {
        main_area(window, cx).read_with(cx, |m, cx| {
            m.active_editor().unwrap().read(cx).fold_candidates().len()
        })
    };
    assert_eq!(count(cx), 4000);
    keys(window, cx, "down down");
    cx.simulate_input(window.into(), "b\n\n# N\n\na\n\n");
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(1));
    draw(window, cx);
    assert_eq!(count(cx), 4001);
}

/// A folded section is cut whole, to be pasted elsewhere.
#[gpui_kit::test]
fn cutting_a_folded_section(cx: &mut TestAppContext) {
    let (_file, window) = start(cx, TEXT);
    keys(window, cx, "ctrl-k ctrl-0 down down down down");
    assert_eq!(cursor(window, cx), 5);
    keys(window, cx, "shift-down ctrl-x");
    let from = TEXT.find("## One").unwrap();
    let to = TEXT.find("\n## Two").unwrap();
    let one = &TEXT[from..to];
    let rest = TEXT.replacen(one, "", 1);
    assert_eq!(active_text(window, cx).unwrap(), rest);
    keys(window, cx, "ctrl-end ctrl-v");
    assert_eq!(active_text(window, cx).unwrap(), format!("{rest}{one}"));
}
