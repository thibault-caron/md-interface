//! Colors of the code in a document (code blocks, front matter), by
//! gpui-kit's grammars: those of its Cargo features the host turns on. For
//! the view, and for a host's Source editor.

use std::{cell::RefCell, collections::HashMap, ops::Range, rc::Rc, sync::Arc};

use gpui_kit::HighlightStyle;
use gpui_kit::component::highlighter::{HighlightTheme, Language, SyntaxHighlighter};
use gpui_kit::component::input::Rope;
use mdi_markdown::{
    BlockRef, Side,
    model::{Block, Style},
};

/// A longer block has no colors: it is colored whole at each change, on the
/// UI thread.
const MAX_BYTES: usize = 32 * 1024;
/// Kept, in bytes, all blocks together; over it, those seen again are colored
/// again. Each key typed in a block makes another one.
const MAX_KEPT: usize = 8 << 20;

type Runs = Rc<[(Range<usize>, HighlightStyle)]>;

/// Colors with one theme. Clones share what is done already.
#[derive(Clone)]
pub struct CodeColors(Rc<Inner>);

struct Inner {
    theme: Arc<HighlightTheme>,
    done: RefCell<Done>,
}

#[derive(Default)]
struct Done {
    /// Making one costs milliseconds.
    highlighters: HashMap<&'static str, SyntaxHighlighter>,
    blocks: HashMap<(&'static str, Arc<str>), Runs>,
    /// About what `blocks` takes.
    bytes: usize,
}

/// By the names used after a fence: the kit's, and some it does not know.
fn language(name: &str) -> Language {
    Language::from_str(match name {
        "shell" | "zsh" | "fish" => "bash",
        "htm" => "html",
        "h" => "c",
        "mjs" | "cjs" => "javascript",
        name => name,
    })
}

impl PartialEq for CodeColors {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

impl CodeColors {
    pub fn new(theme: Arc<HighlightTheme>) -> Self {
        let done = RefCell::default();
        Self(Rc::new(Inner { theme, done }))
    }

    /// Whether these are the colors of `theme`; else make new ones.
    pub fn are_of(&self, theme: &Arc<HighlightTheme>) -> bool {
        Arc::ptr_eq(&self.0.theme, theme)
    }

    /// The colors in the text of `block`, if it is code in a known language,
    /// and where the code is in it: not the fences, if they show.
    pub(crate) fn of(&self, block: &Block) -> Option<(Range<usize>, Runs)> {
        let language = language(&block.code_language()?.to_lowercase());
        if matches!(language, Language::Plain) {
            return None;
        }
        let text = &block.inlines.text;
        let mut code = 0..text.len();
        for span in block.inlines.spans.iter() {
            if span.style != Style::MARKUP {
                continue;
            }
            if span.range.start == code.start {
                code.start = span.range.end;
            } else if span.range.end == code.end {
                code.end = span.range.start;
            }
        }
        if code.is_empty() || code.len() > MAX_BYTES {
            return None;
        }
        let text = match code.len() == text.len() {
            true => text.clone(),
            false => text[code.clone()].into(),
        };
        Some((code, self.runs(language.name(), text)))
    }

    fn runs(&self, language: &'static str, text: Arc<str>) -> Runs {
        let done = &mut *self.0.done.borrow_mut();
        let key = (language, text);
        if let Some(runs) = done.blocks.get(&key) {
            return runs.clone();
        }
        let highlighter = done
            .highlighters
            .entry(language)
            .or_insert_with(|| SyntaxHighlighter::new(language));
        highlighter.update(None, &Rope::from(&*key.1), None);
        let runs = highlighter.styles(&(0..key.1.len()), &*self.0.theme);
        let colored = |(range, style): &(Range<usize>, HighlightStyle)| {
            !range.is_empty() && *style != HighlightStyle::default()
        };
        let runs: Runs = runs.into_iter().filter(colored).collect();
        let bytes = key.1.len() + size_of_val(&*runs) + size_of_val(&key);
        if done.bytes + bytes > MAX_KEPT {
            done.blocks.clear();
            done.bytes = 0;
        }
        done.bytes += bytes;
        done.blocks.insert(key, runs.clone());
        runs
    }

    /// For a Source editor: the runs that cover the code of `block` seen in
    /// `range`, bytes of the source. Not what starts its lines (`> `).
    pub fn in_source(
        &self,
        block: &BlockRef,
        range: &Range<usize>,
    ) -> Vec<(Range<usize>, HighlightStyle)> {
        let mut out = Vec::new();
        let Some((code, runs)) = self.of(block.block) else {
            return out;
        };
        let start = block.range.start;
        let inlines = &block.inlines;
        let from = inlines.text_at(range.start.saturating_sub(start));
        let to = inlines.text_at(range.end.saturating_sub(start));
        let mut push = |from: usize, to: usize, style: HighlightStyle| {
            let source = |at, side| start + inlines.source_at(at, side);
            let range = source(from, Side::After)..source(to, Side::Before);
            if from < to && !range.is_empty() {
                out.push((range, style));
            }
        };
        let mut line = code.start;
        for text in inlines.text[code.clone()].split_inclusive('\n') {
            let (mut at, next) = (line, line + text.len());
            let end = next - usize::from(text.ends_with('\n'));
            line = next;
            if end < from {
                continue;
            }
            if at > to {
                break;
            }
            let first = runs.partition_point(|(run, _)| code.start + run.end <= at);
            for (run, style) in &runs[first..] {
                let run = code.start + run.start..code.start + run.end;
                if run.start >= end {
                    break;
                }
                push(at, run.start, HighlightStyle::default());
                push(run.start.max(at), run.end.min(end), *style);
                at = run.end.min(end);
            }
            push(at, end, HighlightStyle::default());
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::component::ActiveTheme as _;

    fn colors(cx: &mut gpui_kit::TestAppContext) -> CodeColors {
        cx.update(gpui_kit::component::init);
        cx.update(|cx| CodeColors::new(cx.theme().highlight_theme.clone()))
    }

    /// One highlighter for all the texts: as with a new one for each.
    #[gpui_kit::test]
    fn as_a_new_highlighter(cx: &mut gpui_kit::TestAppContext) {
        let shared = colors(cx);
        for text in [
            "{\"a\": [1, true]}",
            "[\"b\"]",
            "{\n  \"c\": null\n}\n",
            "[1",
        ] {
            let runs = shared.runs("json", text.into());
            assert!(!runs.is_empty(), "{text}");
            let theme = shared.0.theme.clone();
            assert_eq!(runs, CodeColors::new(theme).runs("json", text.into()));
        }
    }

    /// Every run is on its text, whatever is before the lines.
    #[gpui_kit::test]
    fn in_the_source(cx: &mut gpui_kit::TestAppContext) {
        let colors = colors(cx);
        for text in [
            "a\n\n```json\n{\"é\": 1,\n \"b\": 2}\n```\n\nb\n",
            "> ```json\n> {\"é\": 1,\n>  \"b\": 2}\n> ```\n",
            "- a\n\n  ~~~JSON\n  {\"é\": 1,\n   \"b\": 2}\n  ~~~\n",
            "```json\r\n{\"é\": 1,\r\n \"b\": 2}\r\n```\r\n",
        ] {
            let parsed = mdi_markdown::parse(text);
            let block = parsed.blocks().find(|b| b.code_language().is_some());
            let runs = colors.in_source(&block.unwrap(), &(0..text.len()));
            assert!(runs.is_sorted_by(|a, b| a.0.end <= b.0.start), "{runs:?}");
            let covered: String = runs.iter().map(|(run, _)| &text[run.clone()]).collect();
            assert_eq!(covered.trim_end(), "{\"é\": 1, \"b\": 2}", "{text:?}");
            let one = |what: &str| {
                let at = text.find(what).unwrap();
                runs.iter().find(|(run, _)| run.contains(&at)).unwrap().1
            };
            assert!(one("1").color.is_some() && one("1") != one("é"));
        }
    }

    /// With the fences shown, at the cursor: only the code between.
    #[gpui_kit::test]
    fn between_the_fences(cx: &mut gpui_kit::TestAppContext) {
        let colors = colors(cx);
        for (text, code) in [
            ("```yaml\na: 1\n```\n", "a: 1"),
            ("---\na: 1\n---\n", "a: 1"),
            // Not closed yet.
            ("```yaml\na: 1", "a: 1"),
        ] {
            let parsed = mdi_markdown::parse(text);
            let hidden = colors.of(parsed.block(0).unwrap().block).unwrap();
            let reveal = parsed.reveal_at(text.find('1').unwrap(), text).unwrap();
            let parsed = parsed.revealed(&reveal, text);
            let block = parsed.block(0).unwrap();
            let (range, runs) = colors.of(block.block).unwrap();
            assert_eq!(block.inlines.text[range.clone()].trim(), code);
            assert_ne!(range, 0..block.inlines.text.len());
            assert_eq!(runs.len(), hidden.1.len());
        }
    }

    #[gpui_kit::test]
    fn only_known_languages(cx: &mut gpui_kit::TestAppContext) {
        let colors = colors(cx);
        let found = |text: &str| {
            let parsed = mdi_markdown::parse(text);
            colors.of(parsed.block(0).unwrap().block).is_some()
        };
        assert!(found("---\na: 1\n---\n") && found("+++\na = 1\n+++\n"));
        assert!(found("```yml\na: 1\n```\n"));
        assert!(found("```shell\nif a; then b; fi\n```\n"));
        assert!(!found("```\na: 1\n```\n") && !found("```nothing\na: 1\n```\n"));
        assert!(!found("    a: 1\n") && !found("a: 1\n"));
        let long = format!("```yaml\n{}```\n", "a: 1\n".repeat(MAX_BYTES / 5 + 1));
        assert!(!found(&long));
    }

    /// Typing in a long block: what is kept stays small.
    #[gpui_kit::test]
    fn little_is_kept(cx: &mut gpui_kit::TestAppContext) {
        let colors = colors(cx);
        let long = "[1, true],\n".repeat(1000);
        for n in 0..40 {
            colors.runs("json", format!("{n}{long}").into());
        }
        let done = colors.0.done.borrow();
        let kept = |(key, runs): (&(_, Arc<str>), &Runs)| key.1.len() + size_of_val(&**runs);
        let kept: usize = done.blocks.iter().map(kept).sum();
        assert!(kept <= done.bytes && done.bytes <= MAX_KEPT);
        assert!(
            (1..40).contains(&done.blocks.len()),
            "{}",
            done.blocks.len()
        );
    }
}
