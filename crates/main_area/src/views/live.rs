//! Visual mode: the tab's Preview, with a cursor and the editing keys
//! (`crate::live`).

use gpui_kit::component::input::{
    Backspace, Cut, Delete, DeleteToNextWordEnd, DeleteToPreviousWordStart, Editor, Enter,
    IndentInline, OutdentInline, Paste, Redo, Undo,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use mdi_markdown_view::MarkdownView;

use crate::{MARKDOWN_CONTEXT, MainArea, TabItem};

pub(super) fn render(
    tab: &TabItem,
    view: &Entity<MarkdownView>,
    replays: bool,
    cx: &mut Context<MainArea>,
) -> AnyElement {
    let (this, editor) = (cx.entity(), tab.document.editor.clone());
    let input = {
        let (this, view) = (this.clone(), view.clone());
        canvas(
            |_, _, _| {},
            move |bounds, _, window, cx| {
                if let Some(input) = this.update(cx, |this, cx| this.live_input(bounds, cx)) {
                    window.handle_input(&view.focus_handle(cx), input, cx);
                }
            },
        )
        .absolute()
        .inset_0()
    };
    let live = div()
        .size_full()
        .key_context(MARKDOWN_CONTEXT)
        .child(view.clone())
        .child(input);
    let live = super::source::markdown_actions(live, cx)
        .on_action(
            cx.listener(|this, _: &Backspace, window, cx| {
                this.live_delete(false, false, window, cx)
            }),
        )
        .on_action(
            cx.listener(|this, _: &Delete, window, cx| this.live_delete(true, false, window, cx)),
        )
        .on_action(
            cx.listener(|this, _: &DeleteToPreviousWordStart, window, cx| {
                this.live_delete(false, true, window, cx)
            }),
        )
        .on_action(cx.listener(|this, _: &DeleteToNextWordEnd, window, cx| {
            this.live_delete(true, true, window, cx)
        }))
        .on_action(
            cx.listener(|this, enter: &Enter, window, cx| this.live_enter(enter.shift, window, cx)),
        )
        .on_action(
            cx.listener(|this, _: &IndentInline, window, cx| this.live_tab(false, window, cx)),
        )
        .on_action(
            cx.listener(|this, _: &OutdentInline, window, cx| this.live_tab(true, window, cx)),
        )
        .on_action(cx.listener(|this, _: &Cut, window, cx| this.live_cut(window, cx)))
        .on_action(cx.listener(|this, _: &Paste, window, cx| {
            let text = cx.read_from_clipboard().and_then(|item| item.text());
            this.live_paste(&text.unwrap_or_default(), window, cx)
        }))
        .on_action(cx.listener(|this, _: &Undo, _, cx| this.live_replay(true, cx)))
        .on_action(cx.listener(|this, _: &Redo, _, cx| this.live_replay(false, cx)));
    div()
        .relative()
        .size_full()
        // The editor, for its undo; not an ancestor of the listeners above,
        // which would get the action back.
        .when(replays, |d| {
            let run = canvas(
                move |_, window, cx| {
                    window.defer(cx, move |window, cx| {
                        MainArea::run_replays(&this, window, cx)
                    })
                },
                |_, _, _, _| {},
            );
            d.child(
                div()
                    .absolute()
                    .inset_0()
                    .opacity(0.)
                    .child(Editor::new(&editor).appearance(false).h_full()),
            )
            .child(run.absolute().size_0())
        })
        .child(live)
        .into_any_element()
}
