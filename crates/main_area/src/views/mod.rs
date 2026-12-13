//! One module per view mode. Each takes the tab (document + mode state) and
//! returns an element; none of them own the document.

mod live_preview;
mod preview;

pub(crate) use preview::PreviewState;
mod source;

use gpui_kit::*;
use mdi_core::ViewMode;

use crate::{MainArea, TabItem};

pub(crate) fn render(tab: &TabItem, cx: &mut Context<MainArea>) -> AnyElement {
    match tab.mode {
        ViewMode::Preview => preview::render(tab, cx),
        ViewMode::Source => source::render(tab, cx),
        ViewMode::LivePreview => live_preview::render(tab, cx),
    }
}
