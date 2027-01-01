//! Whether the front matter is YAML at all: other programs read nothing of it
//! if not. Ours, but on by default: an error is no matter of taste.

use std::ops::Range;

use mdi_markdown::front_matter::{self, Field, Value, body};
use saphyr_parser::{Event, Parser};

use super::preferences::{has_invalid, requoted};
use crate::{Detail, Fix, Insert, Sink, doc::Doc};

/// The parser stops at the first error: one report at most, but for keys
/// written twice.
pub(super) fn mdi005(doc: &Doc, sink: &mut Sink) {
    let Some(end) = front_matter::end(doc.text).filter(|_| doc.text.starts_with("---")) else {
        return;
    };
    let front = &doc.text[..end];
    let body = body(front);
    let fields = front_matter::fields(front).unwrap_or_default();
    match check(&front[body.clone()]) {
        Ok(true) => twice(front, &fields, sink),
        Ok(false) => {
            let range = body.start..body.start + front[body].trim_end().len();
            sink.report(range, Detail::Note("no `key: value`"), None);
        }
        Err(error) => report(
            doc,
            front,
            body.start + error.at,
            error.message,
            &fields,
            sink,
        ),
    }
}

struct Error {
    /// A byte of the text checked.
    at: usize,
    message: String,
}

/// Whether `yaml` has keys, or nothing at all.
fn check(yaml: &str) -> Result<bool, Error> {
    let found = parse(yaml, yaml);
    // A `]` at the start of a line, after a value in quotes: the parser
    // refuses it, though not after one without. Programs read both.
    match &found {
        Err(error) if error.message == "invalid indentation" => {
            let moved = yaml.replace("\n]", "\n ]").replace("\n}", "\n }");
            parse(&moved, yaml)
        }
        _ => found,
    }
}

/// `written`: `yaml` as it is in the file, with the same lines, for the place of
/// an error.
fn parse(yaml: &str, written: &str) -> Result<bool, Error> {
    let mut first = None;
    for event in Parser::new_from_str(yaml) {
        match event {
            Ok((event, _)) => {
                let start = matches!(event, Event::StreamStart | Event::DocumentStart(_));
                if !start && first.is_none() {
                    first = Some(matches!(event, Event::MappingStart(..) | Event::StreamEnd));
                }
            }
            Err(error) => {
                let place = error.marker();
                // (Its index counts characters.)
                let lines = written.split_inclusive('\n');
                let line: usize = lines.take(place.line().max(1) - 1).map(str::len).sum();
                let mut chars = written[line..].char_indices();
                return Err(Error {
                    at: line
                        + chars
                            .nth(place.col())
                            .map_or(written.len() - line, |(i, _)| i),
                    message: error.info().to_string(),
                });
            }
        }
    }
    Ok(first.unwrap_or(true))
}

fn report(doc: &Doc, front: &str, at: usize, message: String, fields: &[Field], sink: &mut Sink) {
    let ix = fields.partition_point(|f| f.lines.start <= at);
    let field = ix.checked_sub(1).map(|ix| &fields[ix]);
    // `a: [b` is found out on the next key's line.
    let open = ix.checked_sub(2).map(|ix| &fields[ix]).filter(|f| {
        matches!(&f.value, Value::Other(r) if front[r.clone()].starts_with(['[', '{']))
            && field.is_some_and(|next| !matches!(next.value, Value::Other(_)))
    });
    if let Some(Value::Other(range)) = open.map(|f| &f.value) {
        let note = Detail::Note("a `[` or `{` is not closed");
        return sink.report(range.clone(), note, None);
    }
    // MDI003 tells it.
    if doc.prefers.quotes && field.is_some_and(has_invalid) {
        return;
    }
    if let Some((field, (range, new))) = field.and_then(|f| Some((f, quoted(doc, front, f)?))) {
        let fixed = format!("{}{new}{}", &front[..range.start], &front[range.end..]);
        let good = match check(&fixed[body(&fixed)]) {
            Ok(_) => true,
            // Another one, below.
            Err(error) => {
                body(&fixed).start + error.at >= field.lines.end + new.len() - range.len()
            }
        };
        if good {
            let fix = Fix::new(range.clone(), Insert::Text(new.into()));
            return sink.report(range, Detail::Note("needs quotes"), Some(fix));
        }
    }
    if let Some(range) = tab_indented(front, at) {
        return sink.report(range, Detail::Note("indented with a tab, not spaces"), None);
    }
    let range = match field.map(|f| &f.value) {
        Some(Value::Other(range)) if !front[range.clone()].contains('\n') => range.clone(),
        // Its line, or the last one before that has something.
        _ => {
            let line_end = front[at..].find('\n').map_or(front.len(), |i| at + i);
            let end = front[..line_end].trim_end().len();
            let line = front[..end].rfind('\n').map_or(0, |i| i + 1);
            end - front[line..end].trim_start().len()..end
        }
    };
    sink.report(range, Detail::Text(message.into()), None);
}

/// The line at `at`, or the next one, if a tab is in its indentation: the
/// parser may blame the value above.
fn tab_indented(front: &str, at: usize) -> Option<Range<usize>> {
    let mut start = front[..at].rfind('\n').map_or(0, |i| i + 1);
    for line in front[start..].split_inclusive('\n').take(2) {
        let text = line.trim();
        let indent = line.len() - line.trim_start().len();
        if !text.is_empty() && line[..indent].contains('\t') {
            return Some(start + indent..start + indent + text.len());
        }
        start += line.len();
    }
    None
}

/// The value of `field` with the quotes it lacks, if that is what is wrong:
/// links, or a text on one line with a `: ` in it, or starting with a `@`.
fn quoted(doc: &Doc, front: &str, field: &Field) -> Option<(Range<usize>, String)> {
    if has_invalid(field) {
        return requoted(doc, field);
    }
    let Value::Other(range) = &field.value else {
        return None;
    };
    let text = &front[range.clone()];
    let other = text.starts_with(['"', '\'', '[', '{', '}', '&', '*', '!', '|', '>', '-', '?']);
    if other
        || text.contains('\n')
        || text.contains(" #")
        || text.contains("\t#")
        || text.contains("{{")
    {
        return None;
    }
    Some((range.clone(), front_matter::written(text, false)))
}

/// Keys written more than once: programs refuse the file or keep one.
fn twice(front: &str, fields: &[Field], sink: &mut Sink) {
    let mut seen = std::collections::HashSet::new();
    for field in fields {
        if !seen.insert(&front[field.key.clone()]) {
            let note = Detail::Note("this key is there twice");
            sink.report(field.key.clone(), note, None);
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{Config, fix_all, lint};

    /// What is underlined, and why.
    fn found(yaml: &str, config: &Config) -> Vec<(String, String)> {
        let text = format!("---\n{yaml}---\n\n# T\n");
        let found = lint(&text, config).into_iter();
        let ours = found.filter(|d| d.rule.id == "MDI005");
        ours.map(|d| {
            let message = d.message();
            let why = message.split_once('[').unwrap().1;
            (
                text[d.range.clone()].into(),
                why.trim_end_matches(']').into(),
            )
        })
        .collect()
    }

    fn one(yaml: &str) -> (String, String) {
        let found = found(yaml, &Config::default());
        assert_eq!(found.len(), 1, "{yaml}: {found:?}");
        found.into_iter().next().unwrap()
    }

    fn fixed(yaml: &str) -> String {
        let text = format!("---\n{yaml}---\n");
        let fixes = fix_all(&lint(&text, &Config::default()));
        let Some((span, new)) = fixes.compose(&text) else {
            return yaml.into();
        };
        let out = format!("{}{new}{}", &text[..span.start], &text[span.end..]);
        out[4..out.len() - 4].into()
    }

    #[test]
    fn valid() {
        for yaml in [
            "",
            "# only a comment\n",
            "title: A\ntags: [a, b]\nl:\n  - a: 1\n    b: 2\nt: |\n  a: b: c\n",
            "{ a: 1 }\n",
            "color: #fff\n",
            "a: \"[T](<b c.md>)\"\n",
            "tags: [\n  'a',\n  \"b\",\n]\no: {\n  \"a\": 'b'\n}\nz: 1\n",
        ] {
            assert_eq!(found(yaml, &Config::default()), [], "{yaml}");
        }
        // Not YAML, or no front matter.
        for text in ["+++\na = [\n+++\n", "# T\n\na: b: c\n"] {
            assert!(
                !lint(text, &Config::default())
                    .iter()
                    .any(|d| d.rule.id == "MDI005")
            );
        }
    }

    #[test]
    fn needs_quotes() {
        let why = "needs quotes".to_string();
        assert_eq!(
            one("é: 1\ntitle: Été: no\n"),
            ("Été: no".into(), why.clone())
        );
        assert_eq!(
            fixed("é: 1\ntitle: Été: no\nz: 1\n"),
            "é: 1\ntitle: \"Été: no\"\nz: 1\n"
        );
        assert_eq!(fixed("by: @me\n"), "by: \"@me\"\n");
        assert_eq!(fixed("s: [T](a.md)\n"), "s: \"[T](a.md)\"\n");
        assert_eq!(
            fixed("s: [[T](a.md), [O](b.md)]\n"),
            "s: [\"[T](a.md)\", \"[O](b.md)\"]\n"
        );
        assert_eq!(
            fixed("s:\n  - [T](a.md)\n  - b\n"),
            "s:\n  - \"[T](a.md)\"\n  - b\n"
        );
        // One at a time, each run.
        assert_eq!(fixed("a: b: c\nd: e: f\n"), "a: \"b: c\"\nd: e: f\n");
        // Which part is the comment?
        assert_eq!(fixed("a: b: c # d\n"), "a: b: c # d\n");
    }

    #[test]
    fn other_errors() {
        assert_eq!(one("a: 1\ntags: [a, b\nz: 1\n").0, "[a, b");
        assert_eq!(one("tags: [a, b\n").0, "[a, b");
        assert_eq!(one("title: \"abc\nz: 1\n").0, "\"abc");
        // The `]` is fine, what follows is not.
        assert_eq!(one("t: [\n  'a'\n]\nby: @me\n").0, "@me");
        assert_eq!(one("a: 'b'\n]\n").0, "]");
        let tab = "indented with a tab, not spaces".to_string();
        assert_eq!(one("a:\n  é: 1\n\tb: 1\n"), ("b: 1".into(), tab.clone()));
        assert_eq!(one("a:\n\tb: 1\n"), ("b: 1".into(), tab));
        assert_eq!(
            one("just text\n"),
            ("just text".into(), "no `key: value`".into())
        );
        assert_eq!(one("- a\n- b\n").0, "- a\n- b");
        assert_eq!(
            one("a: 1\nb: 2\n\"a\": 3\n"),
            ("a".into(), "this key is there twice".into())
        );
    }

    #[test]
    fn with_the_other_rules() {
        let all = Config::from_keys([("mdi", true)]);
        // Told by MDI003.
        assert_eq!(found("s: [T](a.md)\n", &all), []);
        assert_eq!(found("s: a: b\n", &all).len(), 1);
        let off = Config::from_keys([("MDI005", false)]);
        assert_eq!(found("s: a: b\n", &off), []);
        assert_eq!(
            found("s: a: b\n", &Config::from_keys([("default", false)])),
            []
        );
    }

    /// Anything typed: no panic, and a fix leaves no error on its line.
    #[test]
    fn any_text() {
        let pieces = [
            "a", "é", ": ", ":", "\n", "- ", "[", "]", "](", ")", "{", "}", ",", "#", " ", "'",
            "\"", "\\", "!", "&", "*", "|", ">", "?", "%", "@", "\t", "\n  - ", "\nk: ", "...",
        ];
        let mut seed = 7usize;
        for n in 0..30_000 {
            let mut text = String::from("---\nk: ");
            for _ in 0..n % 17 {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
                text += pieces[(seed >> 33) % pieces.len()];
            }
            text += "\n---\n";
            for d in lint(
                &text,
                &Config::from_keys([("default", false), ("MDI005", true)]),
            ) {
                assert!(text.get(d.range.clone()).is_some(), "{text:?}");
                d.message();
                assert!(
                    d.fix().is_none_or(|fix| fix.compose(&text).is_some()),
                    "{text:?}"
                );
            }
        }
    }
}
