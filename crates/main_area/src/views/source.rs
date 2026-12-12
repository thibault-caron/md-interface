//! Raw text view. Virtualized: only visible lines are laid out, so file size
//! doesn't matter. Read-only for now; becomes a rope-backed editor later.

use std::ops::Range;

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::*;

use crate::{MainArea, TabItem};

pub(super) fn render(tab: &TabItem, cx: &mut Context<MainArea>) -> AnyElement {
    let line_count = tab.document.text.lines().count().max(1);
    let gutter_width = px(8. * (line_count.to_string().len() as f32 + 2.));

    uniform_list(
        "source-lines",
        line_count,
        cx.processor(move |this, range: Range<usize>, _window, cx| {
            let muted = cx.theme().muted_foreground;
            let text = &this.tabs[this.active].document.text;
            // Fine for a scaffold; with a rope this becomes an O(log n) line lookup.
            text.lines()
                .chain(std::iter::once(""))
                .enumerate()
                .skip(range.start)
                .take(range.len())
                .map(|(ix, line)| {
                    div()
                        .flex()
                        .font_family("monospace")
                        .text_sm()
                        .whitespace_nowrap()
                        .child(
                            div()
                                .w(gutter_width)
                                .flex_shrink_0()
                                .text_right()
                                .pr_3()
                                .text_color(muted)
                                .child((ix + 1).to_string()),
                        )
                        .child(SharedString::from(line.to_string()))
                })
                .collect::<Vec<_>>()
        }),
    )
    .track_scroll(&tab.source_scroll)
    .size_full()
    .py_2()
    .into_any_element()
}
