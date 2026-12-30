//! Folding headings and code in Source, headings in Visual.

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

/// The blocks Visual shows, by their first line in the source.
fn shown(window: WindowHandle<Root>, cx: &mut TestAppContext) -> Vec<String> {
    draw(window, cx);
    let text = active_text(window, cx).unwrap();
    let view = main_area(window, cx).read_with(cx, |m, _| m.shown_view().unwrap());
    view.update(cx, |view, _| {
        let starts = view.shown_blocks();
        let line = |at: usize| text[at..].lines().next().unwrap_or("").to_string();
        starts.into_iter().map(line).collect()
    })
}

#[gpui_kit::test]
fn folding_in_visual(cx: &mut TestAppContext) {
    let (_file, window) = start(cx, TEXT);
    let folded = ["# Title", "intro", "## One", "## Two", "## Three"];
    keys(window, cx, "ctrl-3 ctrl-home ctrl-k ctrl-0");
    assert_eq!(shown(window, cx), folded);
    keys(window, cx, "ctrl-k ctrl-j");
    assert_eq!(shown(window, cx).len(), 9);

    // From inside: the cursor goes to the heading.
    keys(window, cx, "down down down ctrl-k ctrl-l");
    assert_eq!(cursor(window, cx), 5);
    assert_eq!(shown(window, cx).len(), 7);
    // Moves go over it.
    keys(window, cx, "down");
    assert_eq!(cursor(window, cx), 14);
    keys(window, cx, "up ctrl-k ctrl-l");
    assert_eq!(shown(window, cx).len(), 9);

    // Read-only: the section at the top.
    keys(window, cx, "ctrl-1 ctrl-k ctrl-l");
    assert_eq!(shown(window, cx), ["# Title"]);
}

/// A folded section is cut whole and pasted elsewhere, and undone.
#[gpui_kit::test]
fn cutting_a_folded_section_in_visual(cx: &mut TestAppContext) {
    let (_file, window) = start(cx, TEXT);
    keys(window, cx, "ctrl-3 ctrl-home ctrl-k ctrl-0 down down home");
    assert_eq!(cursor(window, cx), 5);
    keys(window, cx, "shift-down ctrl-x");
    let from = TEXT.find("## One").unwrap();
    let one = &TEXT[from..TEXT.find("## Two").unwrap()];
    let rest = TEXT.replacen(one, "", 1);
    assert_eq!(active_text(window, cx).unwrap(), rest);
    assert_eq!(shown(window, cx).last().unwrap(), "## Three");
    keys(window, cx, "ctrl-home down down down home");
    keys(window, cx, "ctrl-v");
    let moved = rest.replace("## Three", &format!("{one}## Three"));
    assert_eq!(active_text(window, cx).unwrap(), moved);
    assert_eq!(shown(window, cx).last().unwrap(), "## Three");
    keys(window, cx, "ctrl-z");
    keys(window, cx, "ctrl-end enter");
    assert_eq!(shown(window, cx).last().unwrap(), "third", "Enter opens");
    keys(window, cx, "ctrl-z ctrl-z");
    assert_eq!(active_text(window, cx).unwrap(), TEXT);
}

/// What is typed under a folded heading shows; on the heading, it stays
/// folded.
#[gpui_kit::test]
fn typing_at_a_folded_heading(cx: &mut TestAppContext) {
    let (_file, window) = start(cx, TEXT);
    let kinds = |cx: &mut TestAppContext| shown(window, cx);
    keys(window, cx, "ctrl-3 ctrl-home ctrl-k ctrl-0 down down end");
    keys(window, cx, "x");
    assert_eq!(kinds(cx)[2..4], ["## Onex", "## Two"]);
    keys(window, cx, "enter y");
    assert_eq!(kinds(cx)[2..5], ["## Onex", "y", "first"]);
}

/// Read-only, what is copied has what is folded.
#[gpui_kit::test]
fn copying_what_is_folded(cx: &mut TestAppContext) {
    let (_file, window) = start(cx, TEXT);
    keys(window, cx, "ctrl-1 ctrl-k ctrl-0 ctrl-a ctrl-c");
    let copied = cx.read_from_clipboard().and_then(|c| c.text()).unwrap();
    assert!(
        copied.contains("first") && copied.contains("third"),
        "{copied}"
    );
}

#[gpui_kit::test]
fn the_arrow_of_a_heading(cx: &mut TestAppContext) {
    let (_file, window) = start(cx, TEXT);
    keys(window, cx, "ctrl-3 ctrl-home");
    draw(window, cx);
    for rows in [7, 9] {
        let mut cx = gpui_kit::VisualTestContext::from_window(window.into(), cx);
        let at = cx.debug_bounds("fold-2").expect("arrow").center();
        cx.simulate_mouse_move(at, None, gpui_kit::Modifiers::none());
        cx.update(|window, cx| window.draw(cx).clear(cx));
        cx.simulate_click(at, gpui_kit::Modifiers::none());
        assert_eq!(shown(window, &mut cx).len(), rows);
        assert_eq!(cursor(window, &mut cx), 1);
    }
}

/// The last section, folded: nothing shows below, it goes whole all the same.
#[gpui_kit::test]
fn cutting_the_last_section_folded_in_visual(cx: &mut TestAppContext) {
    let text = "# T\n\n## One\n\na\n\n## Three\n\nthird\n";
    let (_file, window) = start(cx, text);
    keys(window, cx, "ctrl-3 ctrl-home ctrl-k ctrl-0 down down home");
    keys(window, cx, "shift-down ctrl-x");
    assert_eq!(active_text(window, cx).unwrap(), "# T\n\n## One\n\na\n\n\n");
    keys(window, cx, "ctrl-home down home ctrl-v");
    let moved = active_text(window, cx).unwrap();
    assert!(moved.contains("## Three\n\nthird"), "{moved:?}");
    // The selection comes back over it.
    let (_file, window) = start(cx, text);
    keys(window, cx, "ctrl-3 ctrl-home ctrl-k ctrl-0 down home");
    keys(window, cx, "ctrl-shift-end shift-up delete");
    let left = active_text(window, cx).unwrap();
    assert!(
        left.ends_with("\n\nthird\n") && left.len() < text.len() - 8,
        "{left:?}"
    );
    keys(window, cx, "ctrl-z");
    assert_eq!(active_text(window, cx).unwrap(), text);
    keys(window, cx, "ctrl-home down home ctrl-shift-end delete");
    assert_eq!(active_text(window, cx).unwrap(), "# T\n\n\n");
    // `<details>`.
    let text = "a\n\nb\n\n<details>\n<summary>S</summary>\n\nin\n\n</details>\n";
    let (_file, window) = start(cx, text);
    keys(
        window,
        cx,
        "ctrl-3 ctrl-home down home ctrl-shift-end delete",
    );
    let left = active_text(window, cx).unwrap();
    assert_eq!(left.trim_end(), "a");
}

/// Folding everything leaves the document's title open, only that.
#[gpui_kit::test]
fn the_title_stays_open(cx: &mut TestAppContext) {
    for (text, visual, source) in [
        ("# A\n\n## x\n\nt\n\n# B\n\ny\n", vec!["# A", "# B"], 3),
        (
            "## A\n\n```\na\nb\n```\n\n## B\n\ny\n",
            vec!["## A", "## B"],
            2,
        ),
        (
            "# T\n\n## x\n\nt\n\n## y\n\ny\n",
            vec!["# T", "## x", "## y"],
            2,
        ),
    ] {
        let (_file, window) = start(cx, text);
        keys(window, cx, "ctrl-3 ctrl-home ctrl-k ctrl-0");
        assert_eq!(shown(window, cx), visual);
        let (_file, window) = start(cx, text);
        keys(window, cx, "ctrl-k ctrl-0");
        let main = main_area(window, cx);
        let folded = main.read_with(cx, |m, cx| {
            let state = m.active_editor().unwrap().read(cx);
            let folded = state.display_map().folded_ranges();
            let rows = folded.iter().map(|fold| fold.start_line);
            let line = |row: usize| text.lines().nth(row).unwrap().to_string();
            rows.map(line)
                .filter(|l| l.starts_with('#'))
                .collect::<Vec<_>>()
        });
        assert_eq!(folded.len(), source, "{folded:?}");
        assert!(!folded.contains(&"# T".to_string()));
    }
}

/// Folded from an empty line below the title: it stays folded.
#[gpui_kit::test]
fn folding_from_an_empty_line_in_visual(cx: &mut TestAppContext) {
    let (_file, window) = start(cx, "# A\n\n\n\nx\n\n# B\n\ny\n");
    keys(window, cx, "ctrl-3 ctrl-home down ctrl-k ctrl-l");
    assert_eq!(shown(window, cx), ["# A", "# B", "y"]);
    assert_eq!(cursor(window, cx), 1);
}
