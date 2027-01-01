//! One module per view mode. Each takes the tab (document + mode state) and
//! returns an element; none of them own the document. Visual is an
//! entity of its own (`mdi_markdown_view::MarkdownView`), kept in the tab; unlocked, with a cursor and the editing keys (`visual.rs`).

pub(crate) mod footnote_hover;
pub(crate) mod highlight;
mod source;
mod visual;

use gpui_kit::*;
use mdi_core::{
    ViewMode,
    actions::{FoldAll, ToggleFold, UnfoldAll},
};

use crate::{MainArea, TabItem};

pub(crate) fn render(
    tab: &TabItem,
    replays: bool,
    window: &Window,
    cx: &mut Context<MainArea>,
) -> AnyElement {
    match tab.mode {
        ViewMode::Visual => {
            let content = match &tab.view {
                Some(view) if tab.edits_visual() => {
                    visual::render(tab, &view.entity, replays, window, cx)
                }
                Some(view) => view.entity.clone().into_any_element(),
                None => return div().into_any_element(),
            };
            let search = crate::find::panel(tab, cx);
            div()
                .size_full()
                .flex()
                .flex_col()
                .children(search)
                .child(div().flex_1().min_h_0().child(content))
                .on_action(cx.listener(|this, _: &ToggleFold, _, cx| this.toggle_fold(cx)))
                .on_action(cx.listener(|this, _: &FoldAll, _, cx| this.fold_all(cx)))
                .on_action(cx.listener(|this, _: &UnfoldAll, _, cx| this.unfold_all(cx)))
                .on_mouse_down(MouseButton::Right, cx.listener(MainArea::visual_menu))
                .into_any_element()
        }
        ViewMode::Source => source::render(tab, cx),
    }
}
