//! What is said when a text is read aloud: no markup, nothing that only
//! makes sense to the eye.

use std::ops::Range;

use crate::model::{Block, BlockKind, Inlines};
use crate::parse::Parsed;
use crate::selection::{TextPos, selected_range};

impl Parsed {
    /// What to say, one text per block, with where the block starts. Not code
    /// blocks, front matter, HTML and images.
    pub fn spoken(&self) -> Vec<(usize, String)> {
        let end = TextPos::new(usize::MAX, 0, 0);
        self.spoken_between(TextPos::new(0, 0, 0), end, |_| true)
    }

    /// The same between two places in order, only of the blocks (by index)
    /// that `shown` tells.
    pub fn spoken_between(
        &self,
        a: TextPos,
        b: TextPos,
        shown: impl Fn(usize) -> bool,
    ) -> Vec<(usize, String)> {
        self.blocks_from(a.block)
            .take_while(|block| block.ix <= b.block)
            .filter(|block| shown(block.ix))
            .filter_map(|block| {
                let part = |cell, len| selected_range(a, b, block.ix, cell, len);
                Some((block.range.start, spoken(block.block, part)?))
            })
            .collect()
    }

    /// The language the front matter gives (the first one): `lang: fr`,
    /// `lang = "fr"`.
    pub fn language(&self) -> Option<String> {
        self.languages().into_iter().next()
    }

    /// All of them: `lang: [en, fr]`, or one `- en` per line.
    pub fn languages(&self) -> Vec<String> {
        let first = self.block(0).map(|b| b.block);
        let front = first.filter(|b| matches!(b.kind, BlockKind::FrontMatter { .. }));
        let mut lines = front.map_or("", |b| &b.inlines.text).lines();
        let value = lines.find_map(|line| {
            let value = line.strip_prefix("lang")?.trim_start();
            let value = value.strip_prefix([':', '='])?;
            Some(value.split(" #").next().unwrap_or(value).trim())
        });
        let items: Vec<_> = match value {
            None => vec![],
            Some("") => lines.map_while(|l| l.trim().strip_prefix('-')).collect(),
            Some(value) => {
                let list = value.strip_prefix('[').and_then(|v| v.strip_suffix(']'));
                list.map_or(vec![value], |list| list.split(',').collect())
            }
        };
        let items = items
            .into_iter()
            .map(|i| i.trim().trim_matches(['"', '\'']));
        items.filter(|i| !i.is_empty()).map(Into::into).collect()
    }
}

/// `part`: what to say of a cell, from its index and its length.
fn spoken(block: &Block, part: impl Fn(usize, usize) -> Range<usize>) -> Option<String> {
    let said = |cell, inlines: &Inlines| said(inlines, part(cell, inlines.text.len()));
    let text = match &block.kind {
        _ if block.is_blank() => return None,
        BlockKind::Alert(kind) => kind.label().to_string(),
        BlockKind::CodeBlock { .. }
        | BlockKind::Html
        | BlockKind::FrontMatter { .. }
        | BlockKind::Rule
        | BlockKind::Definition
        | BlockKind::Image(_) => return None,
        BlockKind::Table(table) => {
            let mut cells = 0..;
            let row = |row: &Vec<Inlines>| {
                let cells = row.iter().zip(&mut cells).map(|(c, ix)| said(ix, c));
                let cells: Vec<_> = cells.filter(|c| !c.is_empty()).collect();
                cells.join(", ")
            };
            let rows: Vec<_> = table
                .rows
                .iter()
                .map(row)
                .filter(|r| !r.is_empty())
                .collect();
            rows.join(". ")
        }
        _ => said(0, &block.inlines),
    };
    text.contains(char::is_alphanumeric).then_some(text)
}

/// `part` of a text, without the marks of footnotes.
fn said(inlines: &Inlines, part: Range<usize>) -> String {
    let mut out = String::new();
    let mut at = part.start;
    for note in inlines.links.iter().filter(|l| l.footnote) {
        let start = note.range.start.clamp(at, part.end);
        out.push_str(&inlines.text[at..start]);
        at = note.range.end.clamp(start, part.end);
    }
    out.push_str(&inlines.text[at..part.end]);
    out
}

#[cfg(test)]
mod tests {
    use crate::parse;
    use crate::selection::TextPos;

    #[test]
    fn says_the_text_only() {
        let text = "---\nlang: fr\n---\n# A *b*\n\nsee [this](http://x.y)[^1] and `c`\n\n\
                    ```rust\nlet a;\n```\n\n- one\n- [ ] two\n\n| a | b |\n|---|---|\n| 1 |   |\n\n\
                    ---\n\n<!-- no -->\n\n![alt](a.png)\n\n***\n\n> end\n\n[^1]: note\n";
        let parsed = parse(text);
        let all = [
            "A b",
            "see this and c",
            "one",
            "two",
            "a, b. 1",
            "end",
            "note",
        ];
        let (starts, said): (Vec<_>, Vec<_>) = parsed.spoken().into_iter().unzip();
        assert_eq!(said, all);
        assert_eq!(starts[5], text.find("> end").unwrap() + 2);
        assert_eq!(parsed.language().unwrap(), "fr");
        assert!(parse("").spoken().is_empty());
    }

    #[test]
    fn finds_the_language() {
        let language = |text: &str| parse(text).language();
        assert_eq!(language("+++\nlang = \"en-GB\"\n+++\n").unwrap(), "en-GB");
        assert_eq!(language("---\nlanguages: 2\nlang:\n---\n"), None);
        assert_eq!(language("lang: fr\n"), None);
        for text in [
            "---\nlang: [en, 'fr']\n---\n",
            "---\nlang: # two\n  - en\n  - \"fr\"\ntitle: x\n---\n",
            "+++\nlang = [\"en\", \"fr\"]\n+++\n",
        ] {
            assert_eq!(parse(text).languages(), ["en", "fr"], "{text}");
        }
    }

    #[test]
    fn says_a_part() {
        let parsed = parse("one two\n\n```\ncode\n```\n\n| a | b |\n|---|---|\n| c | d |\n");
        let table = parsed.blocks().last().unwrap().ix;
        let from = TextPos::new(0, 0, 4);
        let said = parsed.spoken_between(from, TextPos::new(table, 2, 1), |_| true);
        let said: Vec<_> = said.into_iter().map(|s| s.1).collect();
        assert_eq!(said, ["two", "a, b. c"]);
        assert!(parsed.spoken_between(from, from, |_| false).is_empty());
    }
}
