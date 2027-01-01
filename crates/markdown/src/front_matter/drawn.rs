//! The front matter as Visual draws it: a row per key, its values without
//! their quotes, links as their text.

use std::ops::Range;

use super::fields::{Field, Quotes, Scalar, Value, closing, fields, link_len};
use crate::{
    link_targets::target_len,
    model::{Inlines, InlinesBuf, Link, Property, PropertyKind, Style},
    source_map::Origin,
};

/// The rows of the front matter `text` starts with. Empty: to be shown as it
/// is written.
pub(crate) fn properties(text: &str) -> Box<[Property]> {
    let fields = fields(text).unwrap_or_default();
    fields.iter().map(|field| property(text, field)).collect()
}

/// Whether `key` is for tags.
pub fn is_tags(key: &str) -> bool {
    key.eq_ignore_ascii_case("tags") || key.eq_ignore_ascii_case("tag")
}

/// Whether `key` can be added: no escapes, which are not read in one.
pub fn can_be_key(key: &str) -> bool {
    !key.contains(['"', '\\'])
}

/// Whether `key` is for a list, even with one value or none.
pub fn is_list(key: &str) -> bool {
    let lists = ["aliases", "categories", "keywords"];
    is_tags(key) || lists.iter().any(|l| key.eq_ignore_ascii_case(l))
}

/// How none or one value of `key` is drawn.
fn one_value(key: &str) -> PropertyKind {
    match is_list(key) {
        true => PropertyKind::List,
        false => PropertyKind::Text,
    }
}

fn property(text: &str, field: &Field) -> Property {
    let name = &text[field.key.clone()];
    let mut cells = vec![copied(text, field.key.clone())];
    let mut said = String::new();
    let kind = match &field.value {
        Value::Empty => one_value(name),
        Value::Text(scalar) => {
            cells.push(value(text, scalar));
            said = scalar.text(text).into_owned();
            match (one_value(name), scalar.checked(text)) {
                (PropertyKind::Text, Some(checked)) => PropertyKind::Checkbox(checked),
                // A field of one line would lose them.
                (PropertyKind::Text, _) if said.contains(char::is_control) => PropertyKind::Raw,
                (kind, _) => kind,
            }
        }
        Value::List(list) => {
            let items = list.items.iter().filter(|item| !item.range.is_empty());
            cells.extend(items.map(|item| value(text, item)));
            PropertyKind::List
        }
        Value::Other(range) => {
            // From its first line, indent included.
            let written = &text[range.clone()];
            let blank = written.len() - written.trim_start_matches(['\r', '\n']).len();
            cells.push(copied(text, range.start + blank..range.end));
            PropertyKind::Raw
        }
    };
    let said = said.into();
    Property { cells, said, kind }
}

fn copied(text: &str, range: Range<usize>) -> Inlines {
    let mut buf = InlinesBuf::default();
    let from = Origin::Copied(range.start);
    buf.push(&text[range], Style::PLAIN, from);
    buf.finish(0, &mut Vec::new())
}

fn value(text: &str, scalar: &Scalar) -> Inlines {
    let quote = usize::from(scalar.quotes != Quotes::None);
    let inner = scalar.range.start + quote..scalar.range.end - quote;
    let said = scalar.text(text);
    let s = &*said;
    // With escapes, each part stands for all of it.
    let as_written = *s == text[inner.clone()];
    let from = |at: usize| match as_written {
        true => Origin::Copied(inner.start + at),
        false => Origin::Replaced(inner.clone()),
    };
    let mut buf = InlinesBuf::default();
    if s.is_empty() {
        // `''`: the cursor goes between them.
        buf.note(from(0));
    }
    let link = |buf: &mut InlinesBuf, label: Range<usize>, url: &str| {
        let start = buf.text.len();
        buf.push(&s[label.clone()], Style::LINK, from(label.start));
        buf.links.push(Link {
            range: start..buf.text.len(),
            url: url.into(),
            footnote: false,
        });
    };
    let web = s.starts_with("https://") || s.starts_with("http://");
    if web && !s.contains(char::is_whitespace) {
        link(&mut buf, 0..s.len(), s);
        return buf.finish(0, &mut Vec::new());
    }
    let mut done = 0;
    while let Some(open) = s[done..].find('[').map(|i| done + i) {
        let found = link_len(&s[open..]).and_then(|len| {
            let close = open + closing(&s[open..], 0, b'[', b']')?;
            let target = close + 2..close + 2 + target_len(&s[close + 2..])?;
            Some((close, target, open + len))
        });
        let Some((close, target, end)) = found else {
            buf.push(&s[done..=open], Style::PLAIN, from(done));
            done = open + 1;
            continue;
        };
        // An image: its text, as a link.
        let before = s[done..open].strip_suffix('!').unwrap_or(&s[done..open]);
        buf.push(before, Style::PLAIN, from(done));
        let label = match open + 1 == close {
            true => target.clone(),
            false => open + 1..close,
        };
        let url = s[target].trim_start_matches('<').trim_end_matches('>');
        link(&mut buf, label, url);
        done = end;
    }
    buf.push(&s[done..], Style::PLAIN, from(done));
    buf.finish(0, &mut Vec::new())
}

#[cfg(test)]
mod tests {
    use crate::{Side, model::BlockKind, parse, selection::TextPos};

    /// A row per line: `key: a | b`, links as `text<url>`.
    fn drawn(yaml: &str) -> String {
        let parsed = parse(&format!("---\n{yaml}---\n\nafter\n"));
        let BlockKind::FrontMatter { properties, .. } = &parsed.block(0).unwrap().kind else {
            panic!()
        };
        let rows = properties.iter().map(|p| {
            let cells = p.cells.iter().map(|cell| {
                let mut text = cell.text.to_string();
                for link in cell.links.iter().rev() {
                    text.insert_str(link.range.end, &format!("<{}>", link.url));
                }
                text
            });
            cells.collect::<Vec<_>>().join("|")
        });
        rows.collect::<Vec<_>>().join("\n")
    }

    #[test]
    fn rows() {
        assert_eq!(
            drawn("title: 'It''s'\ntags:\n  - a\n  - \"b c\"\nn:\n"),
            "title|It's\ntags|a|b c\nn"
        );
        assert_eq!(
            drawn(
                "s: [[T](a.md), \"[O](<b c.md>)\"]\nu: see [X](x.md \"T\"), [1] and ![i](p.png)\n"
            ),
            "s|T<a.md>|O<b c.md>\nu|see X<x.md>, [1] and i<p.png>"
        );
        assert_eq!(
            drawn("w: https://a.b/c#d\ne: \"[\\u00e9](a.md) x\"\nr: [](b.md)\n"),
            "w|https://a.b/c#d<https://a.b/c#d>\ne|é<a.md> x\nr|b.md<b.md>"
        );
        assert_eq!(drawn("m:\n  a: 1\n  b: 2\nz: 1\n"), "m|  a: 1\n  b: 2\nz|1");
        // Shown as it is written.
        assert_eq!(drawn("no key\n"), "");
    }

    /// Each place drawn leads to its source, and back.
    #[test]
    fn places() {
        let text = "---\ntags: [é, \"b\"]\ns: \"[Doc](a.md)\"\nk: v\n---\n\nafter\n";
        let parsed = parse(text);
        let block = parsed.block(0).unwrap();
        for (cell, inlines) in block.texts().enumerate() {
            for (at, c) in inlines.text.char_indices() {
                let pos = TextPos::new(0, cell, at);
                let source = parsed.source_of(pos, Side::After).unwrap();
                assert!(text[source..].starts_with(c), "{pos:?}");
                assert_eq!(parsed.text_pos_at(source), Some(pos));
            }
        }
        let all = (TextPos::new(0, 0, 0), TextPos::new(0, 6, 1));
        assert_eq!(
            parsed.text_between(all.0, all.1),
            "tags\té\tb\ns\tDoc\nk\tv"
        );
        let source = parsed.copy_between(all.0, all.1, text);
        assert_eq!(source, text[..text.find("\n\nafter").unwrap()]);
    }

    /// With the cursor in it: all of its source, as one text.
    #[test]
    fn the_source_at_the_cursor() {
        let text = "---\ntags: [a] # c\ns: \"[D](a.md)\"\n---\n\nafter\n";
        let parsed = parse(text);
        for cursor in [0, 5, 12, 20, 30] {
            let reveal = parsed.reveal_at(cursor, text).unwrap();
            let shown = parsed.revealed(&reveal, text);
            let block = shown.block(0).unwrap();
            assert_eq!(block.texts().count(), 1);
            assert_eq!(*block.inlines.text, text[..text.find("\n\nafter").unwrap()]);
            let pos = shown.text_pos_at(cursor).unwrap();
            assert_eq!(pos, TextPos::new(0, 0, cursor));
        }
        assert_eq!(parsed.reveal_at(text.len() - 2, text), None);
    }
}
