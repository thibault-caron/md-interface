//! Visual mode: the tab's view, with a cursor and the editing keys
//! (`crate::visual_edit`).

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
    window: &Window,
    cx: &mut Context<MainArea>,
) -> AnyElement {
    let (this, editor) = (cx.entity(), tab.document.editor.clone());
    let searches = editor.read(cx).search_session().open;
    let input = {
        let (this, view) = (this.clone(), view.clone());
        canvas(
            |_, _, _| {},
            move |bounds, _, window, cx| {
                if let Some(input) = this.update(cx, |this, cx| this.visual_input(bounds, cx)) {
                    window.handle_input(&view.focus_handle(cx), input, cx);
                }
            },
        )
        .absolute()
        .inset_0()
    };
    let page = div().size_full().child(view.clone());
    if view.read(cx).is_in_field(window, cx) {
        // The keys are for the field: none edits the document.
        return page.into_any_element();
    }
    let visual = page.key_context(MARKDOWN_CONTEXT).child(input);
    let visual = super::source::markdown_actions(visual, cx)
        .on_action(cx.listener(|this, _: &Backspace, window, cx| {
            this.visual_delete(false, false, window, cx)
        }))
        .on_action(
            cx.listener(|this, _: &Delete, window, cx| this.visual_delete(true, false, window, cx)),
        )
        .on_action(
            cx.listener(|this, _: &DeleteToPreviousWordStart, window, cx| {
                this.visual_delete(false, true, window, cx)
            }),
        )
        .on_action(cx.listener(|this, _: &DeleteToNextWordEnd, window, cx| {
            this.visual_delete(true, true, window, cx)
        }))
        .on_action(
            cx.listener(|this, enter: &Enter, window, cx| {
                this.visual_enter(enter.shift, window, cx)
            }),
        )
        .on_action(
            cx.listener(|this, _: &IndentInline, window, cx| this.visual_tab(false, window, cx)),
        )
        .on_action(
            cx.listener(|this, _: &OutdentInline, window, cx| this.visual_tab(true, window, cx)),
        )
        .on_action(cx.listener(|this, _: &Cut, window, cx| this.visual_cut(window, cx)))
        .on_action(cx.listener(|this, _: &Paste, window, cx| {
            let text = cx.read_from_clipboard().and_then(|item| item.text());
            this.visual_paste(&text.unwrap_or_default(), window, cx)
        }))
        .on_action(cx.listener(|this, _: &Undo, _, cx| this.visual_replay(true, cx)))
        .on_action(cx.listener(|this, _: &Redo, _, cx| this.visual_replay(false, cx)));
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
            // With the search panel, it is there already.
            let hidden = (!searches).then(|| {
                div()
                    .absolute()
                    .inset_0()
                    .opacity(0.)
                    .child(Editor::new(&editor).appearance(false).h_full())
            });
            d.children(hidden).child(run.absolute().size_0())
        })
        .child(visual)
        .into_any_element()
}
