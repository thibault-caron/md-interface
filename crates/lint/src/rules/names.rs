//! Proper names.

use std::collections::BTreeMap;

use mdi_markdown::model::MarkKind;

use super::links::{Kind, links};
use crate::{
    Detail, Fix, Insert, Sink,
    doc::{Doc, touches},
};

/// The `names` (none by default) written with other capitals, in words of
/// their own: not in URLs. In code and HTML (`code_blocks`,
/// `html_elements`) without a fix, unlike markdownlint's: `npm i github` or
/// an `href` could stop working.
pub(super) fn md044(doc: &Doc, sink: &mut Sink) {
    let o = doc.opts;
    if o.names.is_empty() || doc.body >= doc.line_count() {
        return;
    }
    // (Same bytes, whatever the case.)
    let lower = doc.text.to_ascii_lowercase();
    let mut names = o.names.clone();
    // `GitHub Actions` before `GitHub`.
    names.sort_by(|a, b| b.len().cmp(&a.len()).then(a.cmp(b)));
    let urls = doc.covered(|m| match m.kind {
        MarkKind::LinkUrl => true,
        // `<url>`
        MarkKind::Link => doc.text[m.range.clone()].starts_with('<'),
        _ => false,
    });
    // `[text][label]`
    let labels: Vec<_> = links(doc)
        .filter(|l| l.kind == Kind::Full)
        .map(|l| l.range.end - 1 - l.to.len()..l.range.end - 1)
        .collect();
    let code = doc.covered(|m| matches!(m.kind, MarkKind::Code | MarkKind::CodeBlock));
    let html = doc.covered(|m| m.kind == MarkKind::Html);
    // The line that opens a code block: its language is no name.
    let starts = doc.fences().map(|f| f.range.start);
    let fences: Vec<_> = starts
        .map(|at| at..doc.line_range(doc.line_of(at)).end)
        .collect();
    // The matches so far, start to end.
    let mut taken: BTreeMap<usize, usize> = BTreeMap::new();
    let body = doc.line_start(doc.body);
    for name in &names {
        let starts_word = name.starts_with(|c: char| c.is_alphanumeric() || c == '_');
        let ends_word = name.ends_with(|c: char| c.is_alphanumeric() || c == '_');
        for (at, _) in lower.match_indices(&*name.to_ascii_lowercase()) {
            let range = at..at + name.len();
            let before = doc.text[..at].trim_end_matches('_').chars().next_back();
            let after = doc.text[range.end..].trim_start_matches('_').chars().next();
            let in_word = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
            if at < body || (starts_word && in_word(before)) || (ends_word && in_word(after)) {
                continue;
            }
            let last = taken.range(..range.end).next_back();
            if last.is_some_and(|(_, &end)| end > at) {
                continue;
            }
            taken.insert(at, range.end);
            let actual = &doc.text[range.clone()];
            let right = o.names.iter().any(|n| **n == *actual);
            if right || touches(&urls, &range) || touches(&labels, &range) {
                continue;
            }
            let line = doc.line_range(doc.line_of(at));
            let in_code = touches(&code, &range);
            let in_html = touches(&html, &range);
            // A URL as plain text, or an email.
            let ends = |c: char| c.is_whitespace() || "()[]<>\"'`".contains(c);
            let word = doc.text[line.start..at]
                .rfind(ends)
                .map_or(line.start, |i| line.start + i);
            let rest = &doc.text[range.end..line.end];
            let rest = &rest[..rest.find(ends).unwrap_or(rest.len())];
            let before = &doc.text[word..at];
            let in_url =
                ["://", "www.", "@"].iter().any(|s| before.contains(s)) || rest.contains('@');
            if (in_code && !o.names_in_code)
                || (in_html && !o.names_in_html)
                || touches(&fences, &range)
                || in_url
            {
                continue;
            }
            let fix =
                (!in_code && !in_html).then(|| Fix::new(range.clone(), Insert::Text(name.clone())));
            sink.report(range, Detail::Expected(name.clone()), fix);
        }
    }
}
