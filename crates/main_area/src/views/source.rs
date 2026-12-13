//! Raw text editor: gpui-component's code editor (rope, undo, selections,
//! search, soft wrap; only visible lines are laid out).

use gpui_kit::component::input::Editor;
use gpui_kit::*;
use mdi_core::actions::{ToggleBold, ToggleItalic, ToggleTask};
use mdi_markdown::commands;
use shared::FileKind;

use crate::{MARKDOWN_CONTEXT, MainArea, TabItem};

pub(super) fn render(tab: &TabItem, cx: &mut Context<MainArea>) -> AnyElement {
    let root = div()
        .size_full()
        .child(Editor::new(&tab.document.editor).appearance(false).h_full());
    if tab.document.kind != FileKind::Markdown {
        return root.into_any_element();
    }
    root.key_context(MARKDOWN_CONTEXT)
        .on_action(cx.listener(|this, _: &ToggleBold, window, cx| {
            this.run_command(commands::toggle_bold, window, cx)
        }))
        .on_action(cx.listener(|this, _: &ToggleItalic, window, cx| {
            this.run_command(commands::toggle_italic, window, cx)
        }))
        .on_action(cx.listener(|this, _: &ToggleTask, window, cx| {
            this.run_command(commands::toggle_task, window, cx)
        }))
        .into_any_element()
}
