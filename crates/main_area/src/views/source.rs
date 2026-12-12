//! Raw text editor: gpui-component's code editor (rope, undo, selections,
//! search, soft wrap; only visible lines are laid out).

use gpui_kit::component::input::Editor;
use gpui_kit::*;

use crate::{MainArea, TabItem};

pub(super) fn render(tab: &TabItem, _cx: &mut Context<MainArea>) -> AnyElement {
    div()
        .size_full()
        .child(Editor::new(&tab.document.editor).appearance(false).h_full())
        .into_any_element()
}
