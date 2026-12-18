//! Markdown colors in the Source editor, from our own parser (the marks of
//! `mdi_markdown::Parsed`), so Source and Preview agree on what is bold, a
//! heading or HTML. See docs/editor.md ("Syntax highlighting").
//!
//! The parse is the tab's `SharedParse`, which `MainArea` keeps current on
//! each edit (the same one the Preview and the outline read); while a whole
//! parse runs off the UI thread, the old colors stay. Colors come from the
//! theme's syntax styles, by name, so they follow the app's light/dark theme.

use std::{ops::Range, rc::Rc};

use gpui_kit::component::input::{
    EditorState, FoldRange, HighlightStyleResolver, InputEdit, InputHighlighter,
    InputHighlighterFactory, Rope,
};
use gpui_kit::*;
use mdi_markdown::model::{Mark, MarkKind};
use mdi_markdown_view::SharedParse;

/// Installs the markdown highlighter on a Source editor, reading `parse`.
pub(crate) fn install(editor: &Entity<EditorState>, parse: SharedParse, cx: &mut App) {
    let factory: InputHighlighterFactory = Rc::new(move |_language| {
        Some(Box::new(MarkdownHighlighter {
            parse: parse.clone(),
        }) as Box<dyn InputHighlighter>)
    });
    editor.update(cx, |editor, cx| editor.set_highlighter_factory(factory, cx));
}

struct MarkdownHighlighter {
    parse: SharedParse,
}

impl InputHighlighter for MarkdownHighlighter {
    fn language(&self) -> SharedString {
        "markdown".into()
    }

    // Edits reach the parse through `MainArea` (it reparses before the next
    // frame asks for styles).
    fn update(
        &mut self,
        _edit: Option<InputEdit>,
        _text: &Rope,
        _folding: bool,
        _window: &mut Window,
        _cx: &mut Context<EditorState>,
    ) {
    }

    fn update_batch(
        &mut self,
        _edits: &[(InputEdit, Rope)],
        _folding: bool,
        _window: &mut Window,
        _cx: &mut Context<EditorState>,
    ) {
    }

    fn styles(
        &self,
        range: &Range<usize>,
        resolver: &dyn HighlightStyleResolver,
    ) -> Vec<(Range<usize>, HighlightStyle)> {
        self.parse.read(|parsed| {
            let marks: Vec<&Mark> = parsed.marks_in(range.clone()).collect();
            flatten(range, &marks, |kind| style(kind, resolver))
        })
    }

    fn fold_ranges(&self, _text: &Rope) -> Vec<FoldRange> {
        Vec::new()
    }
}

/// Turns nested `marks` into ordered, non-overlapping runs that cover
/// `range`, each with the styles of the marks over it merged (inner marks
/// win, e.g. a `**` delimiter keeps the bold but takes the delimiter color).
fn flatten(
    range: &Range<usize>,
    marks: &[&Mark],
    style: impl Fn(MarkKind) -> HighlightStyle,
) -> Vec<(Range<usize>, HighlightStyle)> {
    let mut points = Vec::with_capacity(marks.len() * 2 + 2);
    points.extend([range.start, range.end]);
    for m in marks {
        points.push(m.range.start.clamp(range.start, range.end));
        points.push(m.range.end.clamp(range.start, range.end));
    }
    points.sort_unstable();
    points.dedup();

    let mut runs: Vec<(Range<usize>, HighlightStyle)> = Vec::new();
    for w in points.windows(2) {
        let (a, b) = (w[0], w[1]);
        let merged = marks
            .iter()
            .filter(|m| m.range.start <= a && m.range.end >= b)
            .fold(HighlightStyle::default(), |acc, m| {
                acc.highlight(style(m.kind))
            });
        match runs.last_mut() {
            Some((last, s)) if *s == merged => last.end = b,
            _ => runs.push((a..b, merged)),
        }
    }
    if runs.is_empty() {
        runs.push((range.clone(), HighlightStyle::default()));
    }
    runs
}

/// The theme's style for a mark, by syntax name (with a fallback name: the
/// default themes leave `punctuation.*` empty), plus the font weight or
/// style the mark always has.
fn style(kind: MarkKind, resolver: &dyn HighlightStyleResolver) -> HighlightStyle {
    let named = |names: &[&str]| {
        names
            .iter()
            .find_map(|name| resolver.style(name))
            .unwrap_or_default()
    };
    let bold = HighlightStyle {
        font_weight: Some(FontWeight::BOLD),
        ..Default::default()
    };
    let italic = HighlightStyle {
        font_style: Some(FontStyle::Italic),
        ..Default::default()
    };
    match kind {
        MarkKind::Heading(_) => named(&["title"]).highlight(bold),
        MarkKind::Strong => named(&["emphasis.strong"]).highlight(bold),
        MarkKind::Emphasis => named(&["emphasis"]).highlight(italic),
        MarkKind::Strike => HighlightStyle {
            strikethrough: Some(StrikethroughStyle {
                thickness: px(1.),
                ..Default::default()
            }),
            ..Default::default()
        },
        MarkKind::Code => named(&["text.code.span", "string"]),
        MarkKind::CodeBlock => named(&["text.literal", "string"]),
        MarkKind::Html => named(&["tag", "keyword"]),
        MarkKind::Link => named(&["link_text"]),
        MarkKind::LinkUrl => named(&["link_uri"]),
        MarkKind::ListMarker | MarkKind::TaskMarker => {
            named(&["punctuation.list_marker", "keyword"])
        }
        MarkKind::QuoteMarker | MarkKind::Rule => named(&["punctuation.special", "comment"]),
        MarkKind::TableHeader => bold,
        MarkKind::Delimiter => named(&["punctuation.delimiter", "comment"]),
    }
}

#[cfg(test)]
mod tests {
    // Not `super::*`: GPUI's glob exports its own `test` macro.
    use super::{Mark, MarkKind, flatten};
    use gpui_kit::{HighlightStyle, hsla};

    fn color(n: f32) -> HighlightStyle {
        HighlightStyle {
            color: Some(hsla(n, 0.5, 0.5, 1.)),
            ..Default::default()
        }
    }

    fn style_of(kind: MarkKind) -> HighlightStyle {
        match kind {
            MarkKind::Strong => color(0.1),
            _ => color(0.2),
        }
    }

    #[test]
    fn runs_cover_the_range_inner_marks_win() {
        let text = "a **b** c";
        let parsed = mdi_markdown::parse(text);
        let range = 0..text.len();
        let marks: Vec<&Mark> = parsed.marks_in(range.clone()).collect();
        let runs = flatten(&range, &marks, style_of);
        let got: Vec<(&str, HighlightStyle)> =
            runs.iter().map(|(r, s)| (&text[r.clone()], *s)).collect();
        assert_eq!(
            got,
            vec![
                ("a ", HighlightStyle::default()),
                ("**", color(0.2)),
                ("b", color(0.1)),
                ("**", color(0.2)),
                (" c", HighlightStyle::default()),
            ]
        );
    }

    #[test]
    fn runs_are_clipped_to_the_range() {
        let text = "```\nline one\nline two\n```\n";
        let parsed = mdi_markdown::parse(text);
        let range = 9..17;
        let marks: Vec<&Mark> = parsed.marks_in(range.clone()).collect();
        let runs = flatten(&range, &marks, style_of);
        assert_eq!(runs, vec![(9..17, color(0.2))]);
    }
}
