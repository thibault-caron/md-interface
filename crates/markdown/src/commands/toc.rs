//! Table of contents, as in Markdown All in One: a nested list of links to
//! the document's headings, between `<!-- toc -->` and `<!-- tocstop -->`.
//!
//! - If the markers exist (as HTML blocks, so not in code blocks), the list
//!   between them is replaced: the same command updates it.
//! - Otherwise markers and list are inserted at the start of the cursor's
//!   line, with blank lines around.
//!
//! Only top-level headings count (not in lists or quotes). A heading with
//! `<!-- omit from toc -->` (or `omit in toc`) is left out. Links use
//! GitHub's anchors. Parses the whole text.

use std::ops::Range;

use mdi_text::{Edit, Transaction};

use crate::model::BlockKind;

const START: &str = "<!-- toc -->";
const END: &str = "<!-- tocstop -->";

pub fn toc(text: &str, selection: Range<usize>) -> Transaction {
    let parsed = crate::parse(text);
    let mut entries = Vec::new();
    for (ix, id) in parsed.heading_ids() {
        let block = &parsed.blocks[ix];
        let BlockKind::Heading(level) = block.kind else {
            continue;
        };
        let source = &text[block.range.clone()];
        if block.depth > 0
            || block.quote > 0
            || source.contains("<!-- omit from toc -->")
            || source.contains("<!-- omit in toc -->")
        {
            continue;
        }
        let title = strip_comments(&block.inlines.text);
        let title = title.trim().replace('[', "\\[").replace(']', "\\]");
        entries.push((level, format!("[{title}](#{id})")));
    }
    let min = entries.iter().map(|&(level, _)| level).min().unwrap_or(1);
    let list: Vec<String> = entries
        .iter()
        .map(|(level, link)| format!("{}- {link}", "  ".repeat((level - min) as usize)))
        .collect();
    let body = if list.is_empty() {
        "\n\n".to_string()
    } else {
        format!("\n\n{}\n\n", list.join("\n"))
    };

    let marker = |m: &str| {
        parsed.blocks.iter().find_map(|b| {
            let s = &text[b.range.clone()];
            (b.kind == BlockKind::Html && s.trim() == m).then(|| b.range.start + s.find(m).unwrap())
        })
    };
    if let (Some(start), Some(end)) = (marker(START), marker(END))
        && start < end
    {
        let tx = Transaction::new(vec![Edit::new(start + START.len()..end, body)]);
        return super::keep_selection(tx, selection);
    }

    let at = text[..selection.start].rfind('\n').map_or(0, |i| i + 1);
    // The line above is blank (or there is none).
    let blank_before = at <= 1 || text[..at - 1].ends_with('\n');
    let rest = &text[at..];
    let line = &rest[..rest.find('\n').unwrap_or(rest.len())];
    let before = if blank_before { "" } else { "\n" };
    let after = if line.trim().is_empty() { "\n" } else { "\n\n" };
    let insert = format!("{before}{START}{body}{END}{after}");
    let cursor = at + insert.len();
    Transaction::new(vec![Edit::new(at..at, insert)]).with_selection(cursor..cursor)
}

/// `s` without `<!-- ... -->` comments.
fn strip_comments(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find("<!--") {
        out.push_str(&rest[..i]);
        rest = rest[i..].find("-->").map_or("", |j| &rest[i + j + 3..]);
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::test_util::run;

    const DOC: &str =
        "# Title\n\n## One\n\ntext\n\n### Sub [x]\n\n## One\n\n- # in list\n\n```\n# code\n```\n";

    #[test]
    fn inserts_at_the_cursor_line() {
        let out = run(toc, &format!("|{DOC}"));
        assert_eq!(
            out,
            format!(
                "<!-- toc -->\n\n- [Title](#title)\n  - [One](#one)\n    - [Sub \\[x\\]](#sub-x)\n  - [One](#one-1)\n\n<!-- tocstop -->\n\n|{DOC}"
            )
        );
    }

    #[test]
    fn updates_between_the_markers() {
        let doc = "# A\n\n<!-- toc -->\n\n- [Old](#old)\n\n<!-- tocstop -->\n\n## B|\n";
        assert_eq!(
            run(toc, doc),
            "# A\n\n<!-- toc -->\n\n- [A](#a)\n  - [B](#b)\n\n<!-- tocstop -->\n\n## B|\n"
        );
    }

    #[test]
    fn omits_marked_headings() {
        let doc = "# Contents <!-- omit from toc -->\n\n## Real\n|";
        assert_eq!(
            run(toc, doc),
            "# Contents <!-- omit from toc -->\n\n## Real\n\n<!-- toc -->\n\n- [Real](#real)\n\n<!-- tocstop -->\n|"
        );
    }
}
