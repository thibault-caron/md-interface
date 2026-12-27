//! One module per view mode. Each takes the tab (document + mode state) and
//! returns an element; none of them own the document. The Preview is its
//! own entity (`mdi_markdown_view::MarkdownView`), kept in the tab; Live is
//! the same one, with a cursor and the editing keys.

pub(crate) mod footnote_hover;
pub(crate) mod highlight;
mod live;
mod source;

use gpui_kit::*;
use mdi_core::ViewMode;

use crate::{MainArea, TabItem};

pub(crate) fn render(tab: &TabItem, replays: bool, cx: &mut Context<MainArea>) -> AnyElement {
    match tab.mode {
        ViewMode::Preview | ViewMode::LivePreview => match &tab.preview {
            Some(preview) if tab.mode == ViewMode::LivePreview => {
                live::render(tab, &preview.view, replays, cx)
            }
            Some(preview) => preview.view.clone().into_any_element(),
            None => div().into_any_element(),
        },
        ViewMode::Source => source::render(tab, cx),
    }
}
