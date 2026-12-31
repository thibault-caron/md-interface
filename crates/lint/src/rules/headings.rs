//! How headings are written.

use mdi_markdown::model::{BlockKind, Style};

use crate::{
    Detail, Fix, Insert, Sink,
    doc::{Doc, Heading, without_comments},
    rules::links,
};

/// `atx` (`# A`), `atx_closed` (`# A #`) or `setext` (underlined).
pub(super) fn style(doc: &Doc, h: &Heading) -> &'static str {
    if !h.atx {
        return "setext";
    }
    match closing(doc.text[h.range.clone()].trim_start()) {
        0 => "atx",
        _ => "atx_closed",
    }
}

/// Bytes of the closing `#`s of `line`, an atx heading: 0 if it has none.
fn closing(line: &str) -> usize {
    let content = line.trim_start_matches('#');
    let before = content.trim_end_matches('#');
    match before.is_empty() || before.ends_with([' ', '\t']) {
        true => content.len() - before.len(),
        false => 0,
    }
}

/// Every heading written the same way: the first one's, or `style`. No fix.
pub(super) fn md003(doc: &Doc, sink: &mut Sink) {
    let wanted = doc.opts.heading_style;
    let first = doc.headings.first().map_or("", |h| style(doc, h));
    for h in &doc.headings {
        let actual = style(doc, h);
        let expected = match (wanted, h.level) {
            ("", _) => first,
            ("setext_with_atx" | "setext_with_atx_closed", 1 | 2) => "setext",
            ("setext_with_atx", _) => "atx",
            ("setext_with_atx_closed", _) => "atx_closed",
            _ => wanted,
        };
        if actual != expected {
            sink.report(h.range.clone(), Detail::Style { expected, actual }, None);
        }
    }
}

/// `##B##`, `## B##`: a space is missing inside the hashes. A real heading
/// that ends with `#` (`# About C#`) gets no fix, unlike in markdownlint:
/// its `#` would no longer show. Nor does `##Learn C#`, for the same reason.
pub(super) fn md020(doc: &Doc, sink: &mut Sink) {
    for line in doc.body..doc.line_count() {
        let text = doc.line(line);
        if !text.starts_with('#') || doc.in_code[line] {
            continue;
        }
        let text = text.trim_end();
        if !text.ends_with('#') {
            continue;
        }
        let inner = text.trim_matches('#');
        let content = inner.trim_matches([' ', '\t']);
        if content.is_empty() || content.contains('#') || content.ends_with('\\') {
            continue;
        }
        let space = |s: &str| s.len() < inner.len();
        let left = space(inner.trim_start_matches([' ', '\t']));
        let right = space(inner.trim_end_matches([' ', '\t']));
        if left && right {
            continue;
        }
        let start = doc.line_start(line);
        let at = start + text.len() - text.trim_start_matches('#').len();
        let one = text.len() - text.trim_end_matches('#').len() == 1;
        let fix = match (left, right) {
            (false, false) if one => None,
            (true, _) => None,
            (false, true) => Some(Fix::new(at..at, Insert::Spaces(1))),
            (false, false) => Some(Fix::new(at..at + inner.len(), Insert::Around(b' ', b' '))),
        };
        sink.report(start..start + text.len(), Detail::None, fix);
    }
}

pub(super) fn md021(doc: &Doc, sink: &mut Sink) {
    for h in &doc.headings {
        let text = &doc.text[h.range.clone()];
        let line = text.trim_start();
        if style(doc, h) != "atx_closed" {
            continue;
        }
        let inner = line[..line.len() - closing(line)].trim_start_matches('#');
        let spaces = [' ', '\t'];
        let left = inner.len() - inner.trim_start_matches(spaces).len();
        let right = inner.len() - inner.trim_end_matches(spaces).len();
        if left == inner.len() {
            continue;
        }
        let from = h.range.end - closing(line) - inner.len();
        let to = from + inner.len();
        for range in [from..from + left, to - right..to] {
            if range.len() > 1 {
                let fix = Fix::new(range.clone(), Insert::Spaces(1));
                sink.report(range, Detail::None, Some(fix));
            }
        }
    }
}

/// Not in lists and block quotes yet.
pub(super) fn md023(doc: &Doc, sink: &mut Sink) {
    for h in doc.headings.iter().filter(|h| !h.nested) {
        let line = doc.line_of(h.range.start);
        let text = doc.line(line);
        let indent = text.len() - text.trim_start().len();
        if indent > 0 {
            let start = doc.line_start(line);
            let fix = Fix::new(start..start + indent, Insert::Nothing);
            sink.report(start..start + text.len(), Detail::None, Some(fix));
        }
    }
}

/// A heading ending with one of `punctuation`; not a character reference
/// (`&copy;`) or an emoji's name (`:smile:`). The fix deletes all of those
/// at the end (`...`); none where that would leave a `\`, a closing `#` or
/// an empty line.
pub(super) fn md026(doc: &Doc, sink: &mut Sink) {
    for h in &doc.headings {
        let text = &doc.text[h.range.clone()];
        let content = match h.atx {
            true => &text[..text.len() - closing(text.trim_start())],
            false => text.rsplit_once('\n').map_or(text, |(above, _)| above),
        }
        .trim_end();
        let Some(last) = content.chars().next_back() else {
            continue;
        };
        if !doc.opts.heading_punctuation.contains(last) || ends_with_name(content) {
            continue;
        }
        let mut kept = content;
        while let Some(c) = kept.chars().next_back()
            && doc.opts.heading_punctuation.contains(c)
            && !ends_with_name(kept)
        {
            kept = &kept[..kept.len() - c.len_utf8()];
        }
        let line = kept.rsplit_once('\n').map_or(kept, |(_, line)| line);
        let safe = !links::is_escaped(kept, kept.len())
            && !line.trim_matches([' ', '\t', '>', '#']).is_empty()
            && (!h.atx || closing(kept.trim_start()) == 0);
        let range = h.range.start + kept.len()..h.range.start + content.len();
        let fix = safe.then(|| Fix::new(range.clone(), Insert::Nothing));
        sink.report(range, Detail::Char(last), fix);
    }
}

/// `&copy;`, `&#169;`, `:smile:`, `:+1:` at the end of `s`.
fn ends_with_name(s: &str) -> bool {
    let (open, body) = match (s.strip_suffix(';'), s.strip_suffix(':')) {
        (Some(body), _) => ('&', body),
        (_, Some(body)) => (':', body),
        _ => return false,
    };
    let name = |c: char| match open {
        '&' => c.is_ascii_alphanumeric() || c == '#',
        _ => c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '+'),
    };
    let before = body.trim_end_matches(name);
    before.len() < body.len() && before.ends_with(open)
}

/// A one-line paragraph, all bold or all italic, is a heading in disguise;
/// not if it ends with one of `punctuation` (a sentence). No fix.
pub(super) fn md036(doc: &Doc, sink: &mut Sink) {
    for b in doc.parsed.blocks() {
        if b.kind != BlockKind::Paragraph || !b.is_top_level() {
            continue;
        }
        let source = doc.text[b.range.clone()].trim_end();
        let text = &b.inlines.text;
        let mut spans = b.inlines.spans.iter();
        // (Blank ones: before a comment.)
        let Some(span) = spans.next() else {
            continue;
        };
        let whole = span.range.start == 0 && text[span.range.end..].trim().is_empty();
        let plain = span.style == Style::BOLD || span.style == Style::ITALIC;
        if !whole || !plain {
            continue;
        }
        // (`<b>` is not markdown's.)
        let marks = ['*', '_'];
        let shown = without_comments(source);
        let marked = shown.starts_with(marks) && shown.trim_end().ends_with(marks);
        let sentence = text
            .trim_end()
            .ends_with(|c| doc.opts.emphasis_punctuation.contains(c));
        if marked && !sentence && !source.contains('\n') {
            let range = b.range.start..b.range.start + source.len();
            sink.report(range, Detail::None, None);
        }
    }
}

/// The document starts with a heading of `level` (1), HTML comments aside, or
/// its front matter has a `title:`. `<h1>` counts. `allow_preamble`: other
/// content may come before the first heading. No fix.
pub(super) fn md041(doc: &Doc, sink: &mut Sink) {
    let o = doc.opts;
    if doc.front_matter_title && o.first_front_matter_title {
        return;
    }
    let definition = doc.parsed.definitions().next().map(|d| d.range.start);
    for b in doc.parsed.blocks() {
        let source = &doc.text[b.range.clone()];
        let level = match b.kind {
            BlockKind::FrontMatter { .. } | BlockKind::Definition => continue,
            BlockKind::Html if source.trim_start().starts_with("<!--") => continue,
            BlockKind::Heading(level) if b.is_top_level() => Some(level),
            _ if b.is_html() => mdi_markdown::tags(source).next().and_then(|(_, tag)| {
                let level = tag.name().strip_prefix(['h', 'H'])?.parse::<u8>().ok()?;
                (1..=6).contains(&level).then_some(level)
            }),
            _ => None,
        };
        let first = definition.filter(|&d| d < b.range.start);
        if (first.is_some() || level.is_none()) && o.allow_preamble {
            if level.is_none() {
                continue;
            }
        } else if let Some(at) = first {
            sink.report(doc.line_range(doc.line_of(at)), Detail::None, None);
            return;
        }
        if level != Some(o.first_level) {
            let start = b.range.start + source.len() - source.trim_start().len();
            sink.report(doc.line_range(doc.line_of(start)), Detail::None, None);
        }
        return;
    }
    // Only definitions.
    if let Some(at) = definition.filter(|_| !o.allow_preamble) {
        sink.report(doc.line_range(doc.line_of(at)), Detail::None, None);
    }
}

/// The headings are those of `headings` (`## Text`), in order; `*`: any
/// number of others, `+`: at least one, `?`: exactly one. Reports the first
/// that does not fit, or the last line if some are missing. No fix.
pub(super) fn md043(doc: &Doc, sink: &mut Sink) {
    let Some(wanted) = &doc.opts.required_headings else {
        return;
    };
    let matches = |h: &Heading, wanted: &str| {
        let source = doc.text[h.range.clone()].trim_start();
        let text = if h.atx {
            let line = &source[..source.len() - closing(source)];
            line.trim_start_matches('#').trim().to_string()
        } else {
            let lines: Vec<_> = source.lines().map(str::trim).collect();
            lines[..lines.len() - 1].join(" ")
        };
        let actual = format!("{} {text}", "#".repeat(h.level.into()));
        match doc.opts.required_match_case {
            true => actual == wanted,
            false => actual.to_lowercase() == wanted.to_lowercase(),
        }
    };
    let mut next = 0;
    // After a `*` or `+`: other headings are fine until the next one wanted.
    let mut any = false;
    for h in &doc.headings {
        match wanted.get(next).map(String::as_str) {
            Some("*") => match wanted.get(next + 1) {
                Some(after) if matches(h, after) => next += 2,
                _ => (next, any) = (next + 1, true),
            },
            Some("+") => (next, any) = (next + 1, true),
            Some("?") => next += 1,
            Some(text) if matches(h, text) => (next, any) = (next + 1, false),
            _ if any => {}
            text => {
                let text = text.unwrap_or("no heading");
                sink.report(h.range.clone(), Detail::Expected(text.into()), None);
                return;
            }
        }
    }
    let missing = wanted[next.min(wanted.len())..].iter().find(|w| *w != "*");
    if let Some(text) = missing
        && doc.line_count() > 0
    {
        let last = doc.line_range(doc.line_count() - 1);
        sink.report(last, Detail::Expected(text.as_str().into()), None);
    }
}
