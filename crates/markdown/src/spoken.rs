//! What is said when a text is read aloud: no markup, nothing that only
//! makes sense to the eye.

use crate::model::{Block, BlockKind, Inlines};
use crate::parse::Parsed;

impl Parsed {
    /// What to say from the block at byte `from` on, one text per block. Not
    /// code blocks, front matter, HTML and images.
    pub fn spoken(&self, from: usize) -> Vec<String> {
        self.blocks_from(self.block_ix_at(from))
            .filter_map(|b| spoken(b.block))
            .collect()
    }

    /// The language the front matter gives: `lang: fr`, `lang = "fr"`.
    pub fn language(&self) -> Option<String> {
        let first = self.block(0)?.block;
        if first.kind != BlockKind::FrontMatter {
            return None;
        }
        first.inlines.text.lines().find_map(|line| {
            let value = line.strip_prefix("lang")?.trim_start();
            let value = value.strip_prefix([':', '='])?.trim();
            let value = value.trim_matches(['"', '\'']);
            (!value.is_empty()).then(|| value.to_string())
        })
    }
}

fn spoken(block: &Block) -> Option<String> {
    let text = match &block.kind {
        _ if block.is_blank() => return None,
        BlockKind::CodeBlock { .. }
        | BlockKind::Html
        | BlockKind::FrontMatter
        | BlockKind::Rule
        | BlockKind::Definition
        | BlockKind::Image(_) => return None,
        BlockKind::Table(table) => {
            let row = |row: &Vec<Inlines>| {
                let cells: Vec<_> = row.iter().map(said).filter(|c| !c.is_empty()).collect();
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
        _ => said(&block.inlines),
    };
    text.contains(char::is_alphanumeric).then_some(text)
}

/// Without the marks of footnotes.
fn said(inlines: &Inlines) -> String {
    let mut out = String::new();
    let mut at = 0;
    for note in inlines.links.iter().filter(|l| l.footnote) {
        out.push_str(&inlines.text[at..note.range.start]);
        at = note.range.end;
    }
    out.push_str(&inlines.text[at..]);
    out.trim().to_string()
}

#[cfg(test)]
mod tests {
    use crate::parse;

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
        assert_eq!(parsed.spoken(0), all);
        let from = text.find("two").unwrap();
        assert_eq!(parsed.spoken(from), all[3..]);
        assert_eq!(parsed.language().unwrap(), "fr");
        assert!(parse("").spoken(0).is_empty());
    }

    #[test]
    fn finds_the_language() {
        let language = |text: &str| parse(text).language();
        assert_eq!(language("+++\nlang = \"en-GB\"\n+++\n").unwrap(), "en-GB");
        assert_eq!(language("---\nlanguages: 2\nlang:\n---\n"), None);
        assert_eq!(language("lang: fr\n"), None);
    }
}
