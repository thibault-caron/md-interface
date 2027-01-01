//! Raw text editor: gpui-component's code editor (rope, undo, selections,
//! search, soft wrap; only visible lines are laid out).

use gpui_kit::component::input::{Editor, Enter, IndentInline, OutdentInline};
use gpui_kit::*;
use mdi_core::actions::{
    AddFrontMatterKey, AddToDictionary, Correct, CorrectSpelling, DeleteTableColumn,
    DeleteTableRow, DemoteSection, FixAllLint, FixLintProblem, FoldAll, FormatTable, HeadingDown,
    HeadingUp, InsertFootnote, InsertImage, InsertLink, InsertTableColumnLeft,
    InsertTableColumnRight, InsertTableRowAbove, InsertTableRowBelow, InsertTemplate, InsertToc,
    MoveSectionDown, MoveSectionUp, NextMisspelledWord, PreviousMisspelledWord, PromoteSection,
    ToggleBold, ToggleCode, ToggleFold, ToggleItalic, ToggleStrikethrough, ToggleTask,
    ToggleWhitespace, UnfoldAll,
};
use mdi_markdown::commands;
use shared::FileKind;

use crate::{MARKDOWN_CONTEXT, MainArea, TabItem};

pub(super) fn render(tab: &TabItem, cx: &mut Context<MainArea>) -> AnyElement {
    let markdown = tab.document.kind == FileKind::Markdown;
    // Prepaints after the editor, which has just found its rows on screen.
    let (this, editor) = (cx.entity().downgrade(), tab.document.editor.clone());
    let laid_out = canvas(
        move |_, _, cx| {
            if markdown {
                MainArea::lint_check_viewport(&this, &editor, cx);
            }
            MainArea::check_place(&this, &editor, cx);
        },
        |_, _, _, _| {},
    )
    .absolute()
    .size_0();
    let root = div()
        .size_full()
        .child(
            Editor::new(&tab.document.editor)
                .appearance(false)
                .h_full()
                .context_menu({
                    let (editor, kind) = (tab.document.editor.clone(), tab.document.kind);
                    let (parse, this) = (tab.parse.clone(), cx.entity().downgrade());
                    move |menu, window, cx| {
                        crate::menus::source_menu(&this, menu, &editor, &parse, kind, window, cx)
                    }
                }),
        )
        .child(laid_out)
        .on_action(
            cx.listener(|this, _: &ToggleWhitespace, window, cx| {
                this.toggle_whitespace(window, cx)
            }),
        );
    if !markdown {
        return root.into_any_element();
    }
    let root = root.key_context(MARKDOWN_CONTEXT);
    markdown_actions(root, cx)
        .on_action(cx.listener(|this, _: &ToggleFold, _, cx| this.toggle_fold(cx)))
        .on_action(cx.listener(|this, _: &FoldAll, _, cx| this.fold_all(cx)))
        .on_action(cx.listener(|this, _: &UnfoldAll, _, cx| this.unfold_all(cx)))
        .on_action(
            cx.listener(|this, _: &FixLintProblem, window, cx| this.fix_lint_at_cursor(window, cx)),
        )
        // Runs before the editor's own `Enter` (capture phase); when it
        // continues a list, the editor never sees the key.
        .capture_action(cx.listener(|this, action: &Enter, window, cx| {
            let plain = !action.secondary && !action.shift;
            if plain && this.single_cursor(cx) && this.continue_list(window, cx) {
                cx.stop_propagation();
            }
        }))
        .capture_action(cx.listener(|this, _: &IndentInline, window, cx| {
            if this.single_cursor(cx) && this.tab(false, window, cx) {
                cx.stop_propagation();
            }
        }))
        .capture_action(cx.listener(|this, _: &OutdentInline, window, cx| {
            if this.single_cursor(cx) && this.tab(true, window, cx) {
                cx.stop_propagation();
            }
        }))
        .into_any_element()
}

/// Listens to the markdown commands (in Source and in Visual).
pub(super) fn markdown_actions(el: Div, cx: &mut Context<MainArea>) -> Div {
    el.on_action(cx.listener(|this, _: &ToggleBold, window, cx| {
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
    .on_action(cx.listener(|this, _: &MoveSectionUp, window, cx| {
        this.edit_section(None, commands::SectionEdit::MoveUp, window, cx)
    }))
    .on_action(cx.listener(|this, _: &MoveSectionDown, window, cx| {
        this.edit_section(None, commands::SectionEdit::MoveDown, window, cx)
    }))
    .on_action(cx.listener(|this, _: &PromoteSection, window, cx| {
        this.edit_section(None, commands::SectionEdit::Promote, window, cx)
    }))
    .on_action(cx.listener(|this, _: &DemoteSection, window, cx| {
        this.edit_section(None, commands::SectionEdit::Demote, window, cx)
    }))
    .on_action(cx.listener(|this, _: &FormatTable, window, cx| this.format_table(window, cx)))
    .on_action(cx.listener(|this, _: &InsertTableRowAbove, window, cx| {
        this.edit_table(commands::TableEdit::RowAbove, window, cx)
    }))
    .on_action(cx.listener(|this, _: &InsertTableRowBelow, window, cx| {
        this.edit_table(commands::TableEdit::RowBelow, window, cx)
    }))
    .on_action(cx.listener(|this, _: &InsertTableColumnLeft, window, cx| {
        this.edit_table(commands::TableEdit::ColumnLeft, window, cx)
    }))
    .on_action(cx.listener(|this, _: &InsertTableColumnRight, window, cx| {
        this.edit_table(commands::TableEdit::ColumnRight, window, cx)
    }))
    .on_action(cx.listener(|this, _: &DeleteTableRow, window, cx| {
        this.edit_table(commands::TableEdit::DeleteRow, window, cx)
    }))
    .on_action(cx.listener(|this, _: &DeleteTableColumn, window, cx| {
        this.edit_table(commands::TableEdit::DeleteColumn, window, cx)
    }))
    .on_action(
        cx.listener(|this, _: &AddFrontMatterKey, window, cx| {
            this.add_front_matter_key(window, cx)
        }),
    )
    .on_action(cx.listener(|this, _: &InsertToc, window, cx| this.insert_toc(window, cx)))
    .on_action(cx.listener(|this, _: &InsertLink, window, cx| this.insert_link(false, window, cx)))
    .on_action(cx.listener(|this, _: &InsertImage, window, cx| this.insert_link(true, window, cx)))
    .on_action(cx.listener(|this, _: &InsertFootnote, window, cx| this.insert_footnote(window, cx)))
    .on_action(cx.listener(|_, _: &InsertTemplate, _, cx| cx.emit(mdi_core::TemplateWanted)))
    .on_action(cx.listener(|this, _: &FixAllLint, window, cx| this.fix_all_lint(window, cx)))
    .on_action(cx.listener(|this, correct: &Correct, window, cx| this.correct(correct, window, cx)))
    .on_action(cx.listener(|this, _: &CorrectSpelling, window, cx| {
        this.visual_selection_to_editor(cx);
        this.show_corrections(window, cx);
    }))
    .on_action(cx.listener(|this, _: &NextMisspelledWord, window, cx| {
        this.go_to_misspelled(true, window, cx)
    }))
    .on_action(cx.listener(|this, _: &PreviousMisspelledWord, window, cx| {
        this.go_to_misspelled(false, window, cx)
    }))
    .on_action(cx.listener(|this, _: &AddToDictionary, _, cx| this.add_word_at_cursor(cx)))
}
