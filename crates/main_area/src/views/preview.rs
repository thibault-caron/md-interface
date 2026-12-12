//! Rendered markdown, read-only.
//!
//! TEMPORARY: uses gpui-component's markdown `TextView`, which re-parses and
//! lays out the whole document. To be replaced by our own block-based,
//! virtualized renderer (see docs/architecture.md, "Big files").

use gpui_kit::component::text::TextView;
use gpui_kit::*;

use crate::{MainArea, TabItem};

pub(super) fn render(tab: &TabItem, _cx: &mut Context<MainArea>) -> AnyElement {
    div()
        .size_full()
        .px_8()
        .py_4()
        .child(
            TextView::markdown("md-preview", tab.preview_text.clone().unwrap_or_default())
                .selectable(true)
                .scrollable(true),
        )
        .into_any_element()
}
