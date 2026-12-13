//! Raw text editor: gpui-component's code editor (rope, undo, selections,
//! search, soft wrap; only visible lines are laid out).

use gpui_kit::component::input::{Editor, Enter};
use gpui_kit::*;
use mdi_core::actions::{
    HeadingDown, HeadingUp, ToggleBold, ToggleCode, ToggleItalic, ToggleStrikethrough, ToggleTask,
};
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
        .on_action(cx.listener(|this, _: &ToggleStrikethrough, window, cx| {
            this.run_command(commands::toggle_strikethrough, window, cx)
        }))
        .on_action(cx.listener(|this, _: &ToggleCode, window, cx| {
            this.run_command(commands::toggle_code, window, cx)
        }))
        .on_action(cx.listener(|this, _: &HeadingUp, window, cx| {
            this.run_command(commands::heading_up, window, cx)
        }))
        .on_action(cx.listener(|this, _: &HeadingDown, window, cx| {
            this.run_command(commands::heading_down, window, cx)
        }))
        // Runs before the editor's own `Enter` (capture phase); when it
        // continues a list, the editor never sees the key.
        .capture_action(cx.listener(|this, action: &Enter, window, cx| {
            let plain = !action.secondary && !action.shift;
            if plain && this.single_cursor(cx) && this.continue_list(window, cx) {
                cx.stop_propagation();
            }
        }))
        .into_any_element()
}
