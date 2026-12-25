//! One module per view mode. Each takes the tab (document + mode state) and
//! returns an element; none of them own the document. The Preview is its
//! own entity (`mdi_markdown_view::MarkdownView`), kept in the tab.

pub(crate) mod footnote_hover;
pub(crate) mod highlight;
mod live_preview;
mod source;

use gpui_kit::*;
use mdi_core::ViewMode;

use crate::{MainArea, TabItem};

pub(crate) fn render(tab: &TabItem, cx: &mut Context<MainArea>) -> AnyElement {
    match tab.mode {
        ViewMode::Preview => match &tab.preview {
            Some(preview) => preview.view.clone().into_any_element(),
            None => div().into_any_element(),
        },
        ViewMode::Source => source::render(tab, cx),
        ViewMode::LivePreview => live_preview::render(tab, cx),
    }
}
