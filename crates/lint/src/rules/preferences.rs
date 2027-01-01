//! The user's preferences (tag `mdi`, off unless asked for): the front
//! matter's tags, lists and links, and link targets with spaces.
//!
//! Their fixes touch the same values, so each one writes a value as all the
//! preferences that are on want it: "fix all" needs one run.

use std::{borrow::Cow, ops::Range};

use mdi_markdown::{
    front_matter::{self, Field, List, Scalar, Value},
    link_targets,
    model::MarkKind,
};

use crate::{
    Detail, Fix, Insert, Sink,
    doc::{Doc, touches},
};

/// The fields of the front matter; none if it is TOML.
fn fields(doc: &Doc) -> Vec<Field> {
    front_matter::fields(doc.text).unwrap_or_default()
}

fn is_tags(doc: &Doc, field: &Field) -> bool {
    let key = &doc.text[field.key.clone()];
    key.eq_ignore_ascii_case("tags") || key.eq_ignore_ascii_case("tag")
}

/// The value, or those of the list. `true`: in `[a, b]`.
fn scalars(field: &Field) -> (&[Scalar], bool) {
    match &field.value {
        Value::Text(scalar) => (std::slice::from_ref(scalar), false),
        Value::List(list) => (&list.items, list.inline),
        Value::Empty | Value::Other(_) => (&[], false),
    }
}

/// `tags: a b`, `tags: a, b`: several tags for some programs, one for others.
fn is_unclear(field: &Field, value: &str) -> bool {
    matches!(field.value, Value::Text(_)) && value.contains([' ', ','])
}

/// `value` as a tag: letters, digits, `_`, `-` and `/`. `None`: nothing would
/// be left, or a template's `{{...}}`.
fn tag(value: &str) -> Option<String> {
    if value.contains("{{") {
        return None;
    }
    let mut out = String::with_capacity(value.len());
    let mut replaced = false;
    for c in value.trim().trim_start_matches('#').trim_start().chars() {
        // Accents and emoji stay (joined ones too), typographic signs don't.
        let sign = ('\u{2000}'..='\u{206f}').contains(&c) && c != '\u{200d}';
        let kept = c.is_ascii_alphanumeric()
            || "_-/".contains(c)
            || !c.is_ascii() && !c.is_whitespace() && !c.is_control() && !sign;
        if kept {
            out.push(c);
        } else if !replaced {
            out.push('_');
        }
        replaced = !kept;
    }
    out.contains(|c| !"_-/".contains(c)).then_some(out)
}

/// `value` with its links' targets as MDI004 wants them.
fn with_targets(value: &str) -> Option<String> {
    let mut out = String::new();
    let mut done = 0;
    for (range, target) in link_targets::to_bracket(value) {
        out.push_str(&value[done..range.start]);
        out.push_str(&target);
        done = range.end;
    }
    (done > 0).then(|| out + &value[done..])
}

/// What `scalar` should say, with the preferences that are on.
fn wanted<'a>(doc: &Doc<'a>, field: &Field, scalar: &Scalar) -> Cow<'a, str> {
    let value = scalar.text(doc.text);
    if doc.prefers.tags && is_tags(doc, field) && !is_unclear(field, &value) {
        return tag(&value).map_or(value, Cow::Owned);
    }
    match doc.prefers.brackets.then(|| with_targets(&value)).flatten() {
        Some(new) => Cow::Owned(new),
        None => value,
    }
}

fn rewrite(doc: &Doc, field: &Field, scalar: &Scalar, inline: bool) -> Fix {
    let new = scalar.rewritten(doc.text, &wanted(doc, field, scalar), inline);
    Fix::new(scalar.range.clone(), Insert::Text(new.into()))
}

/// Tags with spaces or other characters a tag can't have.
pub(super) fn mdi001(doc: &Doc, sink: &mut Sink) {
    for field in fields(doc).iter().filter(|f| is_tags(doc, f)) {
        let (items, inline) = scalars(field);
        for item in items {
            let value = item.text(doc.text);
            let range = item.range.clone();
            if is_unclear(field, &value) {
                let note = Detail::Note("one tag or several? Write [a, b]");
                sink.report(range, note, None);
            } else if let Some(tag) = tag(&value).filter(|tag| *tag != *value) {
                let fix = rewrite(doc, field, item, inline);
                sink.report(range, Detail::Expected(tag.into()), Some(fix));
            }
        }
    }
}

/// Lists on several lines: `[a, b]` instead.
pub(super) fn mdi002(doc: &Doc, sink: &mut Sink) {
    for field in &fields(doc) {
        let Value::List(list) = &field.value else {
            continue;
        };
        if field.comments || list.inline && !doc.text[list.range.clone()].contains('\n') {
            continue;
        }
        let Some(new) = on_one_line(doc, field, list) else {
            continue;
        };
        let limit = doc.opts.front_matter_list_length as usize;
        let key = &doc.text[field.lines.start..field.after_key];
        if limit > 0 && key.chars().count() + new.chars().count() > limit {
            continue;
        }
        let fix = Fix::new(field.after_key..list.range.end, Insert::Text(new.into()));
        sink.report(field.key.clone(), Detail::None, Some(fix));
    }
}

/// ` [a, b]`. `None`: has an item with nothing in it, or a comment that may
/// be meant as one (`- #a`).
fn on_one_line(doc: &Doc, field: &Field, list: &List) -> Option<String> {
    let mut items = Vec::with_capacity(list.items.len());
    for item in &list.items {
        if item.range.is_empty() || is_maybe_comment(doc, field, item) {
            return None;
        }
        items.push(item.rewritten(doc.text, &wanted(doc, field, item), true));
    }
    Some(format!(" [{}]", items.join(", ")))
}

/// `color: #fff`, `note: #todo`: YAML reads nothing there, and quotes would
/// make it a value. Tags are always meant.
fn is_maybe_comment(doc: &Doc, field: &Field, item: &Scalar) -> bool {
    !item.valid && doc.text[item.range.clone()].starts_with('#') && !is_tags(doc, field)
}

/// Has a link without quotes: not YAML (a `#tag` is a comment there).
#[cfg(feature = "yaml")]
pub(super) fn has_invalid(field: &Field) -> bool {
    scalars(field).0.iter().any(|item| !item.valid)
}

/// The value of `field` with quotes around each link that needs them.
#[cfg(feature = "yaml")]
pub(super) fn requoted(doc: &Doc, field: &Field) -> Option<(Range<usize>, String)> {
    let (items, inline) = scalars(field);
    let whole = items.first()?.range.start..items.last()?.range.end;
    let mut new = String::new();
    let mut done = whole.start;
    for item in items.iter().filter(|item| !item.valid) {
        if is_maybe_comment(doc, field, item) {
            return None;
        }
        new.push_str(&doc.text[done..item.range.start]);
        new.push_str(&item.rewritten(doc.text, &wanted(doc, field, item), inline));
        done = item.range.end;
    }
    new.push_str(&doc.text[done..whole.end]);
    Some((whole, new))
}

/// Links and tags without quotes: not YAML, or nothing for it.
pub(super) fn mdi003(doc: &Doc, sink: &mut Sink) {
    for field in &fields(doc) {
        let (items, inline) = scalars(field);
        for item in items.iter().filter(|item| !item.valid) {
            let value = item.text(doc.text);
            // MDI001 takes the `#` away.
            let by_tags = doc.prefers.tags && is_tags(doc, field) && !is_unclear(field, &value);
            if by_tags && tag(&value).is_some() {
                continue;
            }
            let fix =
                (!is_maybe_comment(doc, field, item)).then(|| rewrite(doc, field, item, inline));
            sink.report(item.range.clone(), Detail::None, fix);
        }
    }
}

/// Link targets with spaces, as they are or as `%20`: `<my file.md>` instead.
pub(super) fn mdi004(doc: &Doc, sink: &mut Sink) {
    for field in &fields(doc) {
        let (items, inline) = scalars(field);
        for item in items {
            if doc.prefers.tags && is_tags(doc, field) {
                continue;
            }
            if with_targets(&item.text(doc.text)).is_some() {
                let fix = rewrite(doc, field, item, inline);
                sink.report(item.range.clone(), Detail::None, Some(fix));
            }
        }
    }
    let mut code: Option<Vec<Range<usize>>> = None;
    for line in doc.lines_with(&["]("]) {
        if doc.in_code[line] {
            continue;
        }
        let start = doc.line_start(line);
        for (range, target) in link_targets::to_bracket(doc.line(line)) {
            let range = start + range.start..start + range.end;
            let code = code.get_or_insert_with(|| {
                doc.covered(|m| matches!(m.kind, MarkKind::Code | MarkKind::Html))
            });
            if touches(code, &range) {
                continue;
            }
            let fix = Fix::new(range.clone(), Insert::Text(target.as_str().into()));
            sink.report(range, Detail::Expected(target.into()), Some(fix));
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{Config, OptionValue, fix_all, lint};

    fn config(on: &[&str]) -> Config {
        let keys = on.iter().map(|key| (*key, true));
        Config::from_keys([("default", false)].into_iter().chain(keys))
    }

    fn fixed_with(text: &str, config: &Config) -> String {
        let found = lint(text, config);
        match fix_all(&found).compose(text) {
            Some((span, new)) => format!("{}{new}{}", &text[..span.start], &text[span.end..]),
            None => text.to_string(),
        }
    }

    /// The front matter `yaml` fixed with the rules `on`. One run is enough.
    fn front(on: &[&str], yaml: &str) -> String {
        let config = config(on);
        let out = fixed_with(&format!("---\n{yaml}---\n"), &config);
        assert_eq!(fixed_with(&out, &config), out, "a second run");
        out["---\n".len()..out.len() - "---\n".len()].to_string()
    }

    #[test]
    fn off_unless_asked_for() {
        let text = "---\ntags:\n  - a b\ns: [T](a b.md)\n---\n\n# T\n\n[a](b%20c.md)\n";
        let mdi = |config: &Config| {
            let found = lint(text, config).into_iter();
            found.filter(|d| d.rule.has_tag("mdi")).count()
        };
        assert_eq!(mdi(&Config::default()), 0);
        assert_eq!(mdi(&Config::from_keys([("default", true)])), 0);
        assert!(mdi(&Config::from_keys([("mdi", true)])) >= 4);
        assert_eq!(
            mdi(&Config::from_keys([("mdi", true), ("MDI002", false)])),
            4
        );
        // A comment for every rule is for markdownlint's.
        let text = format!(
            "{text}\n<!-- markdownlint-enable-file -->\n<!-- markdownlint-enable -->\n\n[a](b%20c.md)\n"
        );
        assert!(
            !lint(&text, &Config::default())
                .iter()
                .any(|d| d.rule.has_tag("mdi"))
        );
    }

    #[test]
    fn tags() {
        let fix = |yaml| front(&["MDI001"], yaml);
        assert_eq!(
            fix("tags: [my tag, 'R & D', #a, \"#b c\", été/l’eau, ok-1]\n"),
            "tags: [my_tag, 'R_D', a, \"b_c\", été/l_eau, ok-1]\n"
        );
        assert_eq!(
            fix("tags:\n  - a  b # c\n  - #d\n"),
            "tags:\n  - a_b # c\n  - d\n"
        );
        assert_eq!(fix("Tag: #x\n"), "Tag: x\n");
        // Would be a number, no longer a text.
        assert_eq!(fix("tags: [#2024]\n"), "tags: [\"2024\"]\n");
        for kept in [
            "subject: [my subject]\n",
            "tags: a b\n",
            "tags: a, b\n",
            "tags: [\"{{title}} x\", \"!?\"]\n",
            "tags: [👩‍💻]\n",
            "tags: [[a b], c]\n",
        ] {
            assert_eq!(fix(kept), kept);
        }
    }

    #[test]
    fn lists() {
        let fix = |yaml| front(&["MDI002"], yaml);
        assert_eq!(
            fix("tags:\n  - a\n  - b c\n\nsubject: \n- x\nz: 1\n"),
            "tags: [a, b c]\n\nsubject: [x]\nz: 1\n"
        );
        assert_eq!(fix("t: [\n  a,\n  b,\n]\n"), "t: [a, b]\n");
        assert_eq!(fix("t:\r\n  - a\r\n  - b\r\n"), "t: [a, b]\r\n");
        // What needs quotes there only.
        assert_eq!(
            fix("t:\n  - a, b\n  - 'c, d'\n  - x [1]\n  - 1\n"),
            "t: [\"a, b\", 'c, d', \"x [1]\", 1]\n"
        );
        assert_eq!(
            fix("s:\n  - [T](a.md)\n  - \"[O](b.md)\"\n"),
            "s: [\"[T](a.md)\", \"[O](b.md)\"]\n"
        );
        for kept in [
            "t: [a, b]\n",
            "t:\n  - a # why\n",
            "t:\n  - a\n  # no\n  - b\n",
            "t:\n  - a\n  -\n",
            "t:\n  - a: 1\n",
            "t:\n  - #a\n",
            "t:\n  a: 1\n",
        ] {
            assert_eq!(fix(kept), kept);
        }
    }

    #[test]
    fn list_length() {
        let long = format!("t:\n{}", "  - abcdefgh\n".repeat(50));
        assert_eq!(front(&["MDI002"], &long).lines().count(), 1);
        let mut config = config(&["MDI002"]);
        config
            .set_option("MDI002", "line_length", &OptionValue::Int(10))
            .unwrap();
        let fix = |yaml| fixed_with(&format!("---\n{yaml}---\n"), &config);
        assert_eq!(fix("t:\n  - é\n  - bc\n"), "---\nt: [é, bc]\n---\n");
        assert_eq!(
            fix("t:\n  - é\n  - bcd\n"),
            "---\nt:\n  - é\n  - bcd\n---\n"
        );
    }

    #[test]
    fn quotes() {
        let fix = |yaml| front(&["MDI003"], yaml);
        assert_eq!(
            fix("s: [[T](a.md), [O](b.md)]\nu: [say \"hi\"](a.md) # c\n"),
            "s: [\"[T](a.md)\", \"[O](b.md)\"]\nu: \"[say \\\"hi\\\"](a.md)\" # c\n"
        );
        assert_eq!(fix("tags: [#a]\n"), "tags: [\"#a\"]\n");
        // Maybe a comment: told, not changed.
        assert_eq!(fix("color: #fff\n"), "color: #fff\n");
        assert_eq!(fix("s: see [T](a.md)\n"), "s: see [T](a.md)\n");
    }

    #[test]
    fn all_in_one_run() {
        assert_eq!(
            front(
                &["mdi"],
                "tags:\n  - #my tag\n  - b\nsource: [Doc](my file.md)\nl:\n  - [A](a%20b.md)\n"
            ),
            "tags: [my_tag, b]\nsource: \"[Doc](<my file.md>)\"\nl: [\"[A](<a b.md>)\"]\n"
        );
    }

    #[test]
    fn targets_in_the_body() {
        let fix = |text: &str| fixed_with(text, &config(&["MDI004"]));
        assert_eq!(
            fix("é [a](b c.md) ![i](p%20q.png \"T\"), [x](y.md)\n"),
            "é [a](<b c.md>) ![i](<p q.png> \"T\"), [x](y.md)\n"
        );
        assert_eq!(
            fix("| [a](b%20c.md) |\n| - |\n"),
            "| [a](<b c.md>) |\n| - |\n"
        );
        for kept in [
            "`[a](b c.md)`\n",
            "```\n[a](b c.md)\n```\n",
            "[1](see the note)\n",
            "[a](https://x.org/a%20b.md)\n",
            "<!-- [a](b c.md) -->\n",
        ] {
            assert_eq!(fix(kept), kept);
        }
    }
}
