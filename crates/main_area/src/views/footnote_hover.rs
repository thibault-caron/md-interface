//! Source: hovering a footnote reference `[^1]` shows its note in the
//! editor's hover pop-up (rendered as markdown, its size capped by the
//! editor). The note is found in the whole parse, wherever it is written.

use std::rc::Rc;

use gpui_kit::component::input::{EditorState, HoverProvider, Rope, RopeExt as _};
use gpui_kit::*;
use lsp_types::{Hover, HoverContents, MarkupContent, MarkupKind};
use mdi_markdown::footnotes::{note_markdown, reference_at};
use mdi_markdown_view::SharedParse;

/// The note's blocks shown at most (a long note is cut).
const MAX_BLOCKS: usize = 20;

pub(crate) fn install(editor: &Entity<EditorState>, parse: SharedParse, cx: &mut App) {
    editor.update(cx, |state, cx| {
        state.lsp_mut().hover_provider = Some(Rc::new(FootnoteHover { parse }));
        state.refresh(cx);
    });
}

struct FootnoteHover {
    parse: SharedParse,
}

impl HoverProvider for FootnoteHover {
    fn hover(
        &self,
        text: &Rope,
        offset: usize,
        _: &mut Window,
        _: &mut App,
    ) -> Task<anyhow::Result<Option<Hover>>> {
        Task::ready(Ok(self.note_at(text, offset)))
    }
}

impl FootnoteHover {
    fn note_at(&self, text: &Rope, offset: usize) -> Option<Hover> {
        let row = text.offset_to_point(offset).row;
        let line_start = text.line_start_offset(row);
        let line = text
            .slice(line_start..text.line_end_offset(row))
            .to_string();
        let (range, label) = reference_at(&line, offset - line_start)?;
        // Only a parse of this very text: its ranges are read in it.
        let parsed = self.parse.current()?;
        let blocks = parsed.footnote_blocks(label, MAX_BLOCKS);
        let value = match (blocks.first(), blocks.last()) {
            (Some(first), Some(last)) => {
                let end = last.range.end.min(text.len());
                let note = note_markdown(&text.slice(first.range.start..end).to_string());
                if note.is_empty() {
                    "*Empty note.*".to_string()
                } else {
                    note
                }
            }
            _ => "*No note written yet.*".to_string(),
        };
        let at = |o: usize| text.offset_to_position(line_start + o);
        Some(Hover {
            contents: HoverContents::Markup(MarkupContent {
                kind: MarkupKind::Markdown,
                value,
            }),
            range: Some(lsp_types::Range::new(at(range.start), at(range.end))),
        })
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::TestAppContext;
    use gpui_kit::component::input::Rope;
    use lsp_types::HoverContents;
    use mdi_markdown_view::SharedParse;

    use super::FootnoteHover;

    #[gpui_kit::test]
    fn the_note_of_the_reference_under_the_pointer(cx: &mut TestAppContext) {
        let mut text = "See[^1], [^2] and [^e].\n\n".to_string();
        for i in 0..200 {
            text.push_str(&format!("Far {i}.\n\n"));
        }
        text.push_str("[^1]: The *far* note.\n\n    More.\n\n[^e]:\n");
        let parse = SharedParse::default();
        cx.update(|cx| assert!(parse.sync(text.clone(), cx, |_| {})));
        let hover = FootnoteHover { parse };
        let rope = Rope::from(text.as_str());
        let note = |offset: usize| {
            hover.note_at(&rope, offset).map(|h| match h.contents {
                HoverContents::Markup(m) => m.value,
                _ => unreachable!(),
            })
        };
        assert_eq!(note(4).as_deref(), Some("The *far* note.\n\nMore."));
        assert_eq!(note(10).as_deref(), Some("*No note written yet.*"));
        assert_eq!(note(19).as_deref(), Some("*Empty note.*"));
        assert_eq!(note(0), None);
        // The pop-up is anchored on `[^1]`.
        let range = hover.note_at(&rope, 4).unwrap().range.unwrap();
        assert_eq!((range.start.character, range.end.character), (3, 7));
    }
}
