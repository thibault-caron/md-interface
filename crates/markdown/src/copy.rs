//! The markdown of what is selected on the drawn text (Live mode's copy and
//! cut): a text keeps its markup, a block its marker.

use std::ops::Range;

use crate::{
    Parsed, Side, TextSource,
    drawn_edit::{is_prose, line_end, markers},
    model::BlockKind,
    selection::TextPos,
};

/// One end of a selection that goes over several blocks.
struct End {
    /// Where the source to copy starts or ends.
    at: usize,
    /// What the part copied needs there: `**`, a fence, a table's header.
    added: String,
}

impl Parsed {
    /// The markdown from `a` to `b` (`a` before `b`), which may be pasted
    /// elsewhere: half of a bold text is bold. Inside one text, only what is
    /// selected (a word of a heading is no heading); code is copied without
    /// the markers around, and cells of one table separated by tabs.
    pub fn copy_between(
        &self,
        a: TextPos,
        b: TextPos,
        source: &(impl TextSource + ?Sized),
    ) -> String {
        if a.block == b.block {
            return self.copy_in_block(a, b, source);
        }
        if a == TextPos::default() && b == self.end_pos() {
            return source.slice(0..source.len()).into_owned();
        }
        let (Some(start), Some(end)) = (self.copy_start(a, source), self.copy_end(b, source))
        else {
            return self.text_between(a, b, |_| true);
        };
        let text = source.slice(start.at..end.at.max(start.at));
        dedent(&format!("{}{text}{}", start.added, end.added))
    }

    fn copy_in_block(&self, a: TextPos, b: TextPos, source: &(impl TextSource + ?Sized)) -> String {
        let plain = || self.text_between(a, b, |_| true);
        let Some(block) = self.block(a.block) else {
            return plain();
        };
        if a.cell != b.cell {
            let last = block.texts().enumerate().last();
            let all = (a.cell, a.offset) == (0, 0)
                && last.is_some_and(|(cell, t)| (b.cell, b.offset) == (cell, t.text.len()));
            return match self.written_end(a.block, source) {
                Some(end) if all => source.slice(block.range.start..end).into_owned(),
                _ => plain(),
            };
        }
        if !matches!(block.kind, BlockKind::Table(_)) && !is_prose(block.block) {
            return plain();
        }
        let Some(range) = self.drawn_range(a, b, source) else {
            return plain();
        };
        let range = self.with_emptied_marks(range, false, source);
        let (before, after) = self.cut_marks(&range, source);
        let text = source.slice(range);
        // What starts the next lines (`> `, an indent) is not of the text.
        let mut lines = text.split('\n');
        let mut out = lines.next().unwrap_or("").to_string();
        for line in lines {
            out.push('\n');
            out.push_str(line.trim_start_matches([' ', '\t', '>']));
        }
        marked(&before, &out, &after)
    }

    /// The delimiters missing around `range`, of the markup it has one end
    /// of: what opens it, what closes it.
    fn cut_marks(
        &self,
        range: &Range<usize>,
        source: &(impl TextSource + ?Sized),
    ) -> (String, String) {
        let (mut before, mut after) = (String::new(), String::new());
        for (whole, content) in self.hidden_marks(range, source) {
            let starts = range.start <= whole.start;
            let ends = whole.end <= range.end;
            if ends && !starts && range.start < content.end {
                before.push_str(&source.slice(whole.start..content.start));
            } else if starts && !ends && range.end > content.start {
                after.insert_str(0, &source.slice(content.end..whole.end));
            }
        }
        (before, after)
    }

    fn copy_start(&self, a: TextPos, source: &(impl TextSource + ?Sized)) -> Option<End> {
        let block = self.block(a.block)?;
        let first = line_start(source, block.range.start);
        let whole = End {
            at: first,
            added: String::new(),
        };
        if (a.cell, a.offset) == (0, 0) {
            return Some(whole);
        }
        match &block.kind {
            BlockKind::Table(table) => {
                // Whole rows, under the header.
                let at = line_start(source, self.source_of(a, Side::After)?);
                let columns = table.rows.first()?.len().max(1);
                if a.cell < columns {
                    return Some(whole);
                }
                let delimiters = line_end(source, first) + 1;
                let body = line_end(source, delimiters) + 1;
                Some(End {
                    at,
                    added: source.slice(first..body.min(at)).into_owned(),
                })
            }
            BlockKind::CodeBlock { fenced: true, .. } => {
                let at = self.source_of(a, Side::After)?;
                // The markers its line starts with (`> `).
                let text = &block.inlines.text;
                let line = text.get(..a.offset)?.rfind('\n').map_or(0, |i| i + 1);
                let code = self.source_of(TextPos { offset: line, ..a }, Side::After)?;
                let markers = source.slice(line_start(source, code)..code);
                let fence = source.slice(first..line_end(source, first) + 1);
                Some(End {
                    at,
                    added: format!("{fence}{markers}"),
                })
            }
            _ if is_prose(block.block) => {
                let end = self.written_end(a.block, source)?;
                // At the end of the text, after what closes its markup.
                let at = match a.offset == block.inlines.text.len() {
                    true => end,
                    false => self.source_of(a, Side::After)?,
                };
                let (added, _) = self.cut_marks(&(at..end.max(at)), source);
                // `** b**` is not bold.
                let spaces = (at..end)
                    .take_while(|&i| !added.is_empty() && source.byte(i) == Some(b' '))
                    .count();
                Some(End {
                    at: at + spaces,
                    added,
                })
            }
            _ => Some(End {
                at: self.source_of(a, Side::After)?,
                added: String::new(),
            }),
        }
    }

    fn copy_end(&self, b: TextPos, source: &(impl TextSource + ?Sized)) -> Option<End> {
        let block = self.block(b.block)?;
        let (cell, len) = block
            .texts()
            .enumerate()
            .last()
            .map(|(cell, t)| (cell, t.text.len()))?;
        let plain = |at| End {
            at,
            added: String::new(),
        };
        if (b.cell, b.offset) == (cell, len) {
            return self.written_end(b.block, source).map(plain);
        }
        if (b.cell, b.offset) == (0, 0) {
            return Some(plain(line_start(source, block.range.start)));
        }
        let at = self.source_of(b, Side::Before)?;
        Some(match &block.kind {
            BlockKind::Table(table) => {
                // At least the header and the line under it.
                let first = line_start(source, block.range.start);
                let columns = table.rows.first()?.len().max(1);
                match b.cell < columns {
                    true => plain(line_end(source, line_end(source, first) + 1)),
                    false => plain(line_end(source, at)),
                }
            }
            BlockKind::CodeBlock { fenced: true, .. } => {
                let end = self.written_end(b.block, source)?;
                let last = source.slice(line_start(source, end)..end).into_owned();
                let fence = last.trim_start_matches([' ', '\t', '>']);
                let closed = fence.starts_with("```") || fence.starts_with("~~~");
                End {
                    at,
                    added: if closed {
                        format!("\n{last}")
                    } else {
                        String::new()
                    },
                }
            }
            _ if is_prose(block.block) => {
                let start = block.range.start;
                let (_, added) = self.cut_marks(&(start..at), source);
                let spaces = (start..at)
                    .rev()
                    .take_while(|&i| !added.is_empty() && source.byte(i) == Some(b' '))
                    .count();
                End {
                    at: at - spaces,
                    added,
                }
            }
            _ => plain(at),
        })
    }
}

/// `text` as pasted at byte `cursor`: without its first marker (`- `, `# `)
/// if the cursor is in an empty item or heading that has the same, as a cut
/// leaves it.
pub fn pasted<'a>(text: &'a str, cursor: usize, source: &(impl TextSource + ?Sized)) -> &'a str {
    if line_end(source, cursor) != cursor {
        return text;
    }
    let line = source.slice(line_start(source, cursor)..cursor);
    match markers(&line).last() {
        Some(last) if last.end == line.len() => {
            text.strip_prefix(&line[last.clone()]).unwrap_or(text)
        }
        _ => text,
    }
}

/// `text` between delimiters, which must touch a letter: spaces go out.
fn marked(before: &str, text: &str, after: &str) -> String {
    if before.is_empty() && after.is_empty() {
        return text.to_string();
    }
    let start = match before.is_empty() {
        true => 0,
        false => text.len() - text.trim_start().len(),
    };
    let end = match after.is_empty() {
        true => text.len(),
        false => text.trim_end().len().max(start),
    };
    format!(
        "{}{before}{}{after}{}",
        &text[..start],
        &text[start..end],
        &text[end..]
    )
}

pub(crate) fn line_start(source: &(impl TextSource + ?Sized), at: usize) -> usize {
    (0..at)
        .rev()
        .find(|&i| source.byte(i) == Some(b'\n'))
        .map_or(0, |i| i + 1)
}

/// `text` moved left by the indent of its first line, down to a line with
/// less: a nested item copied alone must not become code.
fn dedent(text: &str) -> String {
    let indent = |line: &str| line.len() - line.trim_start_matches(' ').len();
    let by = indent(text);
    if by == 0 {
        return text.to_string();
    }
    let mut same = true;
    text.split_inclusive('\n')
        .map(|line| {
            let blank = line.trim().is_empty();
            same &= blank || indent(line) >= by;
            if same {
                &line[by.min(indent(line))..]
            } else {
                line
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::pasted;
    use crate::{Side, parse};

    /// What is copied of the text between two `^`.
    fn copied(text: &str) -> String {
        let a = text.find('^').unwrap();
        let b = text.rfind('^').unwrap() - 1;
        let source = text.replace('^', "");
        let parsed = parse(&source);
        let (a, b) = (
            parsed.text_pos_at(a).unwrap(),
            parsed.text_pos_at(b).unwrap(),
        );
        assert!(parsed.source_of(a, Side::After).is_some());
        parsed.copy_between(a, b, source.as_str())
    }

    #[test]
    fn a_text_keeps_its_markup() {
        assert_eq!(copied("a ^**b** `c`^ d\n"), "**b** `c`");
        assert_eq!(copied("a **^b^** c\n"), "**b**");
        assert_eq!(copied("a **b^c^d** e\n"), "c", "inside one");
        assert_eq!(copied("a **b ^c** d^ e\n"), "**c** d");
        assert_eq!(copied("a **b^ c** d^ e\n"), " **c** d");
        assert_eq!(copied("^a **b ^c** d\n"), "a **b** ");
        assert_eq!(copied("^x [a^b](u) c\n"), "x [a](u)");
        assert_eq!(copied("***a^b*** c^\n"), "***b*** c");
        assert_eq!(copied("# ^T^\n"), "T");
        assert_eq!(copied("> ^a\n> b^\n"), "a\nb");
        assert_eq!(copied("a &amp; ^&lt;^ b\n"), "&lt;");
        assert_eq!(copied("a ^\\*b^ c\n"), "\\*b");
        assert_eq!(copied("^a\n^**b** c\n"), "a\n");
        for text in ["**b^**", "`b^`", "[b^](u)", "\\*b\\*^"] {
            assert_eq!(copied(&format!("a {text}\n\nnext^\n")), "\n\nnext");
        }
    }

    #[test]
    fn blocks_keep_their_markers() {
        assert_eq!(copied("# ^T\n\na **b^c**\n"), "# T\n\na **b**");
        assert_eq!(copied("# T^u\n\na^\n"), "u\n\na");
        assert_eq!(copied("- ^a\n- [ ] b^\n- c\n"), "- a\n- [ ] b");
        assert_eq!(copied("- x\n  - ^a\n    - b\n- c^\n"), "- a\n  - b\n- c");
        assert_eq!(copied("> ^a\n>\n> b^\n\nc\n"), "> a\n>\n> b");
        assert_eq!(copied("^a\n\n\n\n**b**^\n\nc\n"), "a\n\n\n\n**b**");
        assert_eq!(copied("^a\n\nb^\n"), "a\n\nb\n", "everything");
    }

    #[test]
    fn code_keeps_its_fences() {
        assert_eq!(copied("```rs\n^x\ny^\n```\n"), "x\ny");
        assert_eq!(copied("> ```\n> ^x\n> y^\n> ```\n"), "x\ny");
        assert_eq!(copied("a^b\n\n```\nx\ny^z\n```\n"), "b\n\n```\nx\ny\n```");
        assert_eq!(copied("```rs\nx\ny^z\n```\n\na^b\n"), "```rs\nz\n```\n\na");
        assert_eq!(
            copied("> ```\n> x\n> y^z\n> ```\n>\n> a^b\n"),
            "> ```\n> z\n> ```\n>\n> a"
        );
        assert_eq!(copied("a^b\n\n```\nx^\n```\n\nc\n"), "b\n\n```\nx\n```");
    }

    #[test]
    #[cfg(feature = "gfm")]
    fn tables_keep_their_header() {
        let head = "| a | b |\n|---|---|\n";
        let text = |rows: &str| copied(&format!("x\n\n{head}{rows}"));
        assert_eq!(text("| **^c** | d^ |\n"), "c\td", "cells of one");
        assert_eq!(text("| **^c^** | d |\n"), "**c**");
        assert_eq!(
            copied(&format!("^{head}| c | d^ |\n\nx\n")),
            format!("{head}| c | d |")
        );
        assert_eq!(
            text("| c | d |\n| e | ^f |\n\ny^z\n"),
            format!("{head}| e | f |\n\ny")
        );
        assert_eq!(
            copied(&format!("x^y\n\n{head}| c^c | d |\n| e | f |\n")),
            format!("y\n\n{head}| cc | d |")
        );
        assert_eq!(
            copied("x^y\n\n| a^a | b |\n|---|---|\n| c | d |\n"),
            "y\n\n| aa | b |\n|---|---|"
        );
    }

    #[test]
    fn a_marker_is_not_pasted_twice() {
        assert_eq!(pasted("- a\n- b", 2, "- "), "a\n- b");
        assert_eq!(pasted("- a", 4, "x\n- \ny"), "a");
        assert_eq!(pasted("# a", 2, "# "), "a");
        assert_eq!(pasted("- a", 2, "- b"), "- a");
        assert_eq!(pasted("- a", 0, ""), "- a");
        assert_eq!(pasted("1. a", 2, "- "), "1. a");
    }

    /// Any selection: no panic, and nothing of it is lost.
    #[test]
    fn every_selection() {
        let source = "# T *i*\n\n- a **b**\n  - c\n\n> q é\n> r\n\n| a | `b` |\n|---|---|\n| c | |\n\n```\nx\n y\n```\n\n    ind\n\n<b>h</b>\n\n---\n\nend [l](u)";
        let parsed = parse(source);
        let places: Vec<_> = (0..=source.len())
            .filter(|&i| source.is_char_boundary(i))
            .filter_map(|i| parsed.text_pos_at(i))
            .collect();
        for (i, &a) in places.iter().enumerate() {
            for &b in &places[i..] {
                let (a, b) = (a.min(b), a.max(b));
                let copy = parsed.copy_between(a, b, source);
                for word in parsed.text_between(a, b, |_| true).split_whitespace() {
                    assert!(copy.contains(word), "{word:?} not in {copy:?}");
                }
            }
        }
    }
}
