//! Obsidian-style editing: rendered blocks, markup revealed near the cursor.
//! The largest piece of work in the project; see docs/architecture.md.

use gpui_kit::*;

use crate::{MainArea, TabItem};

pub(super) fn render(_tab: &TabItem, cx: &mut Context<MainArea>) -> AnyElement {
    shared::ui::placeholder("Live preview: not implemented yet", cx).into_any_element()
}
