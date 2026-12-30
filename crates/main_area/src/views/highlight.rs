//! Markdown colors in the Source editor, from our own parser (the marks of
//! `mdi_markdown::Parsed`), so Source and Visual agree on what is bold, a
//! heading or HTML. See docs/editor.md ("Syntax highlighting").
//!
//! The parse is the tab's `SharedParse`, which `MainArea` keeps current on
//! each edit (the same one the view and the outline read); while a whole
//! parse runs off the UI thread, the old colors stay. Colors come from the
//! theme's syntax styles, by name, so they follow the app's light/dark theme.

use std::{
    cell::{Cell, RefCell},
    ops::Range,
    rc::Rc,
};

use gpui_kit::component::input::{
    EditorState, FoldRange, HighlightStyleResolver, InputEdit, InputHighlighter,
    InputHighlighterFactory, Rope,
};
use gpui_kit::component::{ActiveTheme as _, highlighter::HighlightTheme};
use gpui_kit::*;
use mdi_markdown::{
    Parsed,
    model::{Mark, MarkKind},
};
use mdi_markdown_view::{CodeColors, MarkupColors, SharedParse};

/// Installs the markdown highlighter on a Source editor, reading `parse`.
pub(crate) fn install(
    editor: &Entity<EditorState>,
    parse: SharedParse,
    (colors, code_colors): (Rc<Cell<MarkupColors>>, Rc<RefCell<CodeColors>>),
    spoken: Rc<Cell<Option<usize>>>,
    cx: &mut App,
) {
    let factory: InputHighlighterFactory = Rc::new(move |_language| {
        Some(Box::new(MarkdownHighlighter {
            parse: parse.clone(),
            colors: colors.clone(),
            code_colors: code_colors.clone(),
            spoken: spoken.clone(),
        }) as Box<dyn InputHighlighter>)
    });
    editor.update(cx, |editor, cx| editor.set_highlighter_factory(factory, cx));
}

/// The theme's syntax colors, by name.
struct Syntax(std::sync::Arc<HighlightTheme>);

impl HighlightStyleResolver for Syntax {
    fn style(&self, name: &str) -> Option<HighlightStyle> {
        self.0.style.syntax.style(name)
    }
}

/// Colors a part of a file as Source does, off the UI thread; given its
/// language, and its text. For git's diffs.
pub fn text_colors(
    cx: &App,
) -> impl Fn(&str, &str) -> Vec<(Range<usize>, HighlightStyle)> + Send + Sync + use<> {
    let colors = crate::colors::markup_colors(cx);
    let syntax = Syntax(cx.theme().highlight_theme.clone());
    move |language, text| {
        if language != "markdown" {
            return Vec::new();
        }
        let parsed = mdi_markdown::parse(text);
        let range = 0..text.len();
        let marks: Vec<Mark> = parsed.marks_in(range.clone()).collect();
        flatten(&range, &marks, |kind| style(kind, &colors, &syntax))
    }
}

struct MarkdownHighlighter {
    parse: SharedParse,
    colors: Rc<Cell<MarkupColors>>,
    code_colors: Rc<RefCell<CodeColors>>,
    /// Where the block read aloud starts.
    spoken: Rc<Cell<Option<usize>>>,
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
        let colors = self.colors.get();
        self.parse.read(|parsed| {
            let runs = runs(parsed, range, &colors, resolver, &self.code_colors.borrow());
            let spoken = self.spoken.get().zip(colors.spoken);
            match spoken.and_then(|(at, color)| Some((parsed.block_at(at)?.range, color))) {
                Some((block, color)) => with_background(runs, &block, color),
                None => runs,
            }
        })
    }

    fn fold_ranges(&self, text: &Rope) -> Vec<FoldRange> {
        self.parse
            .read(|parsed| crate::folding::ranges(parsed, text))
    }

    // `MainArea::update_folds` gives them all once the edit is parsed.
    fn fold_ranges_for_edit(&self, _range: Range<usize>, _text: &Rope) -> Vec<FoldRange> {
        Vec::new()
    }
}

/// The markup's colors in `range`, and those of the code in it.
fn runs(
    parsed: &Parsed,
    range: &Range<usize>,
    colors: &MarkupColors,
    resolver: &dyn HighlightStyleResolver,
    code: &CodeColors,
) -> Vec<(Range<usize>, HighlightStyle)> {
    let marks: Vec<Mark> = parsed.marks_in(range.clone()).collect();
    let runs = flatten(range, &marks, |kind| style(kind, colors, resolver));
    let mut ix = parsed.block_ix_at(range.start);
    let mut in_code = Vec::new();
    while let Some(block) = parsed.block(ix).filter(|b| b.range.start < range.end) {
        in_code.extend(code.in_source(&block, range));
        ix += 1;
    }
    replaced(runs, in_code)
}

/// `runs`, with those of `by` in their place where there are some. Both are
/// in order.
fn replaced(
    runs: Vec<(Range<usize>, HighlightStyle)>,
    by: Vec<(Range<usize>, HighlightStyle)>,
) -> Vec<(Range<usize>, HighlightStyle)> {
    if by.is_empty() {
        return runs;
    }
    let mut out = Vec::with_capacity(runs.len() + by.len());
    let mut by = by.into_iter().peekable();
    for (run, style) in runs {
        let mut at = run.start;
        while let Some((part, new)) = by.peek().filter(|(part, _)| part.start < run.end) {
            let (start, end) = (part.start.max(at), part.end.min(run.end));
            if at < start {
                out.push((at..start, style));
            }
            if start < end {
                out.push((start..end, *new));
                at = end;
            }
            if part.end > run.end {
                break;
            }
            by.next();
        }
        if at < run.end {
            out.push((at..run.end, style));
        }
    }
    out
}

/// `runs`, with a background over `block`.
fn with_background(
    runs: Vec<(Range<usize>, HighlightStyle)>,
    block: &Range<usize>,
    color: Hsla,
) -> Vec<(Range<usize>, HighlightStyle)> {
    let mut out = Vec::with_capacity(runs.len() + 2);
    for (run, style) in runs {
        let start = block.start.clamp(run.start, run.end);
        let end = block.end.clamp(start, run.end);
        let inside = HighlightStyle {
            background_color: Some(color),
            ..style
        };
        let parts = [
            (run.start..start, style),
            (start..end, inside),
            (end..run.end, style),
        ];
        out.extend(parts.into_iter().filter(|(part, _)| !part.is_empty()));
    }
    out
}

/// Turns nested `marks` into ordered, non-overlapping runs that cover
/// `range`, each with the styles of the marks over it merged (inner marks
/// win, e.g. a `**` delimiter keeps the bold but takes the delimiter color).
fn flatten(
    range: &Range<usize>,
    marks: &[Mark],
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

    // Sweep from point to point, keeping `open`: the marks over the current
    // run. A run never contains a point, so a mark covers all of it iff it
    // starts at or before the run and ends after its start. `marks` is
    // sorted by start (outer first), so marks join `open` in that order and
    // the fold below still applies inner marks last (they win). This costs
    // O(points x nesting depth) instead of O(points x marks): checking every
    // mark for every run took 230 ms per frame on a screen of dense table
    // rows (docs/performance.md, fix 6).
    let mut open: Vec<&Mark> = Vec::new();
    let mut next = 0; // First mark not yet reached by the sweep.
    let mut runs: Vec<(Range<usize>, HighlightStyle)> = Vec::new();
    for w in points.windows(2) {
        let (a, b) = (w[0], w[1]);
        open.retain(|m| m.range.end > a);
        while let Some(m) = marks.get(next).filter(|m| m.range.start <= a) {
            if m.range.end > a {
                open.push(m);
            }
            next += 1;
        }
        let merged = open.iter().fold(HighlightStyle::default(), |acc, m| {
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

/// The style of a mark, from `colors` or, for what the view does not
/// show, the theme's by syntax name (with a fallback name: the default
/// themes leave `punctuation.*` empty), plus the font weight or
/// style the mark always has.
fn style(
    kind: MarkKind,
    colors: &MarkupColors,
    resolver: &dyn HighlightStyleResolver,
) -> HighlightStyle {
    let colored = |color| HighlightStyle {
        color,
        ..Default::default()
    };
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
        MarkKind::Heading(_) => colored(colors.heading).highlight(bold),
        MarkKind::Strong => colored(colors.bold).highlight(bold),
        MarkKind::Emphasis => colored(colors.italic).highlight(italic),
        MarkKind::Strike => HighlightStyle {
            strikethrough: Some(StrikethroughStyle {
                thickness: px(1.),
                ..Default::default()
            }),
            ..colored(colors.strike)
        },
        MarkKind::Code => colored(colors.code),
        MarkKind::CodeBlock => named(&["text.literal", "string"]),
        MarkKind::Html => named(&["tag", "keyword"]),
        MarkKind::Link => colored(colors.link),
        MarkKind::LinkUrl => named(&["link_uri"]),
        MarkKind::ListMarker | MarkKind::TaskMarker | MarkKind::Alert => {
            colored(colors.list_marker)
        }
        MarkKind::QuoteMarker | MarkKind::Rule => named(&["punctuation.special", "comment"]),
        MarkKind::TableHeader => colored(colors.table_header).highlight(bold),
        MarkKind::Delimiter => named(&["punctuation.delimiter", "comment"]),
    }
}

#[cfg(test)]
mod tests {
    // Not `super::*`: GPUI's glob exports its own `test` macro.
    use super::{Mark, MarkKind, flatten, with_background};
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

    /// A different color per kind, so the merge order shows.
    fn style_per_kind(kind: MarkKind) -> HighlightStyle {
        color(format!("{kind:?}").len() as f32 / 20.)
    }

    /// The obvious version `flatten` must match: for each run, fold every
    /// mark that covers it.
    fn flatten_slow(
        range: &std::ops::Range<usize>,
        marks: &[Mark],
    ) -> Vec<(std::ops::Range<usize>, HighlightStyle)> {
        let mut points = vec![range.start, range.end];
        for m in marks {
            points.push(m.range.start.clamp(range.start, range.end));
            points.push(m.range.end.clamp(range.start, range.end));
        }
        points.sort_unstable();
        points.dedup();
        let mut runs: Vec<(std::ops::Range<usize>, HighlightStyle)> = Vec::new();
        for w in points.windows(2) {
            let merged = marks
                .iter()
                .filter(|m| m.range.start <= w[0] && m.range.end >= w[1])
                .fold(HighlightStyle::default(), |acc, m| {
                    acc.highlight(style_per_kind(m.kind))
                });
            match runs.last_mut() {
                Some((last, s)) if *s == merged => last.end = w[1],
                _ => runs.push((w[0]..w[1], merged)),
            }
        }
        if runs.is_empty() {
            runs.push((range.clone(), HighlightStyle::default()));
        }
        runs
    }

    /// Git's diffs, by hunk.
    #[gpui_kit::test]
    fn colors_of_a_text(cx: &mut gpui_kit::TestAppContext) {
        cx.update(gpui_kit::component::init);
        let colors = cx.update(|cx| super::text_colors(cx));
        let runs = colors("markdown", "# A\n\ntext\n");
        let bold = Some(gpui_kit::FontWeight::BOLD);
        assert!(
            runs.iter()
                .any(|(range, s)| range.contains(&2) && s.font_weight == bold)
        );
        assert!(colors("rust", "fn a() {}").is_empty());
    }

    /// Whatever part is asked, all of it is covered; the fences keep their
    /// color, the code has its own.
    #[gpui_kit::test]
    fn code_in_markdown(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::component::ActiveTheme as _;
        cx.update(gpui_kit::component::init);
        let text = "---\na: 1\n---\n\n**b**\n\n> ```toml\n> c = 2\n> ```\n\n```\nd = 3\n```\n";
        let parsed = mdi_markdown::parse(text);
        cx.update(|cx| {
            let theme = cx.theme().highlight_theme.clone();
            let colors = crate::colors::markup_colors(cx);
            let code = mdi_markdown_view::CodeColors::new(theme.clone());
            let syntax = super::Syntax(theme);
            let runs = |range| super::runs(&parsed, &range, &colors, &syntax, &code);
            let all = runs(0..text.len());
            let color = |what: &str| {
                let at = text.find(what).unwrap();
                all.iter()
                    .find(|(run, _)| run.contains(&at))
                    .unwrap()
                    .1
                    .color
            };
            assert_eq!(color("1"), color("2"));
            assert!(color("1").is_some() && color("1") != color("3"));
            assert_eq!(color("```toml"), color("---"));
            for start in 0..text.len() {
                for end in [start + 1, start + 9] {
                    let mut at = start;
                    for (run, style) in runs(start..end) {
                        assert_eq!(run.start, at);
                        at = run.end;
                        let whole = all.iter().find(|(r, _)| r.contains(&run.start));
                        assert_eq!(style, whole.unwrap().1, "{run:?}");
                    }
                    assert_eq!(at, end);
                }
            }
        });
    }

    #[test]
    fn runs_replaced() {
        let (a, b, c) = (color(0.1), color(0.2), color(0.3));
        let runs = vec![(2..6, a), (6..9, b)];
        let by = vec![(0..3, c), (4..7, c), (8..12, c)];
        let expected = [
            (2..3, c),
            (3..4, a),
            (4..6, c),
            (6..7, c),
            (7..8, b),
            (8..9, c),
        ];
        assert_eq!(super::replaced(runs.clone(), by), expected);
        assert_eq!(super::replaced(runs.clone(), Vec::new()), runs);
    }

    #[test]
    fn sweep_matches_the_obvious_merge() {
        let text = "# Head *it **bold `code`** it*\n\n- [ ] task **b *i* b**\n  - [link](url) ~~s~~\n\n> quote *e*\n\n| a | **b** |\n|---|---|\n| `c` | [l](u) |\n\n```rust\nlet x;\n```\n\n<b>html</b> ***both*** end\n";
        let parsed = mdi_markdown::parse(text);
        for start in (0..text.len()).step_by(7) {
            for end in [start + 1, start + 13, text.len()] {
                let range = start..end.min(text.len());
                let marks: Vec<Mark> = parsed.marks_in(range.clone()).collect();
                assert_eq!(
                    flatten(&range, &marks, style_per_kind),
                    flatten_slow(&range, &marks),
                    "range {range:?}"
                );
            }
        }
    }

    #[test]
    fn runs_cover_the_range_inner_marks_win() {
        let text = "a **b** c";
        let parsed = mdi_markdown::parse(text);
        let range = 0..text.len();
        let marks: Vec<Mark> = parsed.marks_in(range.clone()).collect();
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
        let marks: Vec<Mark> = parsed.marks_in(range.clone()).collect();
        let runs = flatten(&range, &marks, style_of);
        assert_eq!(runs, vec![(9..17, color(0.2))]);
    }

    #[test]
    fn a_background_over_part_of_the_runs() {
        let color = hsla(0., 1., 0.5, 1.);
        let plain = HighlightStyle::default();
        let runs = vec![(0..4, plain), (4..8, plain), (8..9, plain)];
        let marked: Vec<_> = with_background(runs, &(2..8), color)
            .into_iter()
            .map(|(run, style)| (run, style.background_color.is_some()))
            .collect();
        assert_eq!(
            marked,
            [(0..2, false), (2..4, true), (4..8, true), (8..9, false)]
        );
    }
}
