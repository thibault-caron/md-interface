//! Changes a front matter's values (YAML): one-line ones, and the items of
//! lists. Touches only the value: quotes, comments and layout around it stay
//! as written.

use std::ops::Range;

use mdi_text::{Edit, Transaction};

use crate::{
    front_matter::{self, Field, List, Quotes, Scalar, Value, fields, is_tags, retyped, written},
    lines,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PropertyEdit {
    /// At the end. Of tags: several with commas between, `#` left out.
    Add(String),
    /// Counted without the empty ones, as they are drawn.
    Remove(usize),
    /// The one-line value, as it reads: quotes are added if it needs some.
    /// Blank: no value.
    Set(String),
    /// `true` to `false`, and back.
    Toggle,
    /// The key itself, not there yet: last, with no value. `list`: with `[]`.
    New { list: bool },
}

/// Edits the value of `key` in the front matter `text` starts with; for a list
/// edit, one value counts as a list of it. `None`: nothing to change, or not
/// such a field.
pub fn edit_property(text: &str, key: &str, edit: &PropertyEdit) -> Option<Transaction> {
    if let PropertyEdit::New { list } = edit {
        return new_key(text, key, *list);
    }
    let fields = fields(text)?;
    let field = fields.iter().find(|f| text[f.key.clone()] == *key)?;
    // Written twice: which one is meant is not known.
    let same = fields.iter().filter(|f| text[f.key.clone()] == *key);
    if same.count() > 1 {
        return None;
    }
    let edit = match edit {
        PropertyEdit::Add(typed) => add(text, field, &wanted(typed, is_tags(key)))?,
        PropertyEdit::Remove(item) => remove(text, field, *item)?,
        PropertyEdit::Set(typed) => set(text, field, typed)?,
        PropertyEdit::Toggle => toggle(text, field)?,
        PropertyEdit::New { .. } => return None,
    };
    Some(Transaction::new(vec![edit]))
}

fn new_key(text: &str, key: &str, list: bool) -> Option<Transaction> {
    let there = fields(text)?;
    let key = key.trim();
    let same = |f: &Field| text[f.key.clone()].eq_ignore_ascii_case(key);
    // No escapes in a key: they are not read.
    if key.is_empty() || key.contains(['"', '\\']) || there.iter().any(same) {
        return None;
    }
    let close = front_matter::body(&text[..front_matter::end(text)?]).end;
    let value = if list { " []" } else { "" };
    let line = format!("{}:{value}\n", written(key, false));
    Some(Transaction::new(vec![Edit::new(close..close, line)]))
}

const UNREADABLE: &str = "Only YAML front matter with a key per line can be completed";

/// Makes sure `text` starts with a front matter, empty if it had none, and
/// that the cursor is below it, as its rows are only drawn then: with the
/// edits to make, if any, where it goes. The error is for the user.
pub fn ensure_front_matter(
    text: &str,
    cursor: usize,
) -> Result<(Transaction, usize), &'static str> {
    const EMPTY: &str = "---\n---\n";
    let (end, added) = match front_matter::end(text) {
        None if text.starts_with('\n') => (0, EMPTY.to_string()),
        None => (0, format!("{EMPTY}\n")),
        Some(_) if fields(text).is_none() => return Err(UNREADABLE),
        Some(end) => {
            let has_break = text[..end].ends_with('\n');
            let added = match text[end..].starts_with('\n') {
                true => "",
                false if has_break => "\n",
                false => "\n\n",
            };
            // Nothing to move out of it.
            if cursor > end {
                return Ok((Transaction::new(Vec::new()), cursor));
            }
            let below = end + usize::from(!has_break) + 1;
            let edits = match added {
                "" => Vec::new(),
                _ => vec![Edit::new(end..end, added)],
            };
            return Ok((Transaction::new(edits), below));
        }
    };
    let cursor = (cursor + added.len()).max(EMPTY.len() + 1);
    let edit = Edit::new(end..end, added);
    Ok((
        Transaction::new(vec![edit]).with_selection(cursor..cursor),
        cursor,
    ))
}

/// An empty line at the end of the front matter, made if there is none, with
/// the cursor in it.
pub fn front_matter_line(text: &str) -> Result<Transaction, &'static str> {
    let (at, added) = match front_matter::end(text) {
        None if text.starts_with('\n') => (0, "---\n\n---\n"),
        None => (0, "---\n\n---\n\n"),
        Some(_) if fields(text).is_none() => return Err(UNREADABLE),
        Some(end) => (front_matter::body(&text[..end]).end, "\n"),
    };
    let cursor = at + if added.len() > 1 { 4 } else { 0 };
    let tx = Transaction::new(vec![Edit::new(at..at, added)]);
    Ok(tx.with_selection(cursor..cursor))
}

fn set(text: &str, field: &Field, typed: &str) -> Option<Edit> {
    let new = typed.trim();
    match &field.value {
        Value::Empty if new.is_empty() => None,
        // Nothing tells its type: a number or a date stays one.
        Value::Empty => {
            let new = retyped(new);
            Some(Edit::new(
                field.after_key..field.after_key,
                format!(" {new}"),
            ))
        }
        Value::Text(scalar) => {
            let said = scalar.text(text);
            if said == typed || said == new {
                return None;
            }
            if new.is_empty() && scalar.quotes == Quotes::None {
                return Some(Edit::new(field.after_key..scalar.range.end, ""));
            }
            // A number stays a number; a text that looks like one gets quotes.
            let new = match scalar.is_typed(text) {
                true => retyped(new),
                false => scalar.rewritten(text, new, false),
            };
            Some(Edit::new(scalar.range.clone(), new))
        }
        Value::List(_) | Value::Other(_) => None,
    }
}

fn toggle(text: &str, field: &Field) -> Option<Edit> {
    let Value::Text(scalar) = &field.value else {
        return None;
    };
    let new = match (scalar.checked(text)?, &text[scalar.range.clone()]) {
        (true, "True") => "False",
        (true, "TRUE") => "FALSE",
        (true, _) => "false",
        (false, "False") => "True",
        (false, "FALSE") => "TRUE",
        (false, _) => "true",
    };
    Some(Edit::new(scalar.range.clone(), new))
}

fn wanted(typed: &str, tags: bool) -> Vec<&str> {
    let mut out: Vec<&str> = Vec::new();
    let parts = typed.split(|c| tags && c == ',').map(|part| match tags {
        true => part.trim().trim_start_matches('#').trim_start(),
        false => part.trim(),
    });
    for part in parts {
        if !part.is_empty() && !out.contains(&part) {
            out.push(part);
        }
    }
    out
}

fn add(text: &str, field: &Field, new: &[&str]) -> Option<Edit> {
    let there = match &field.value {
        Value::Empty => &[],
        Value::Text(scalar) if is_null(text, scalar) => &[],
        Value::Text(scalar) => std::slice::from_ref(scalar),
        Value::List(list) => &list.items[..],
        Value::Other(_) => return None,
    };
    let is_new = |new: &&&str| there.iter().all(|item| item.text(text) != **new);
    let new: Vec<&str> = new.iter().filter(is_new).copied().collect();
    if new.is_empty() {
        return None;
    }
    let inline: Vec<String> = new.iter().map(|new| written(new, true)).collect();
    let inline = inline.join(", ");
    Some(match &field.value {
        Value::Text(scalar) if is_null(text, scalar) => {
            Edit::new(scalar.range.clone(), format!("[{inline}]"))
        }
        Value::Text(scalar) => {
            let old = scalar.rewritten(text, &scalar.text(text), true);
            Edit::new(scalar.range.clone(), format!("[{old}, {inline}]"))
        }
        Value::List(List {
            range,
            inline: true,
            items,
        }) => match items.last() {
            Some(last) => Edit::new(last.range.end..last.range.end, format!(", {inline}")),
            None => Edit::new(range.start + 1..range.start + 1, inline),
        },
        Value::List(list) => {
            // Under the last one, and its comment.
            let indent = &text[lines::start(text, list.range.start)..list.range.start];
            let last = lines::start(text, list.range.end);
            let end = last + lines::at(text, last).len();
            let new = new
                .iter()
                .map(|n| format!("\n{indent}- {}", written(n, false)));
            Edit::new(end..end, new.collect::<String>())
        }
        _ => Edit::new(field.after_key..field.after_key, format!(" [{inline}]")),
    })
}

/// `null`, `~`: no value, written out.
fn is_null(text: &str, scalar: &Scalar) -> bool {
    matches!(&text[scalar.range.clone()], "null" | "~")
}

fn remove(text: &str, field: &Field, item: usize) -> Option<Edit> {
    let list = match &field.value {
        Value::Text(scalar) if item == 0 => {
            return Some(Edit::new(field.after_key..scalar.range.end, ""));
        }
        Value::List(list) => list,
        _ => return None,
    };
    let drawn = |(_, item): &(usize, &Scalar)| !item.range.is_empty();
    let (at, item) = list.items.iter().enumerate().filter(drawn).nth(item)?;
    let item = item.range.clone();
    if !list.inline {
        // Its line.
        let start = lines::start(text, item.start);
        let end = lines::next(text, start).unwrap_or(text.len());
        return Some(Edit::new(start..end, ""));
    }
    // With the comma on one side, and the space up to the item there. Not if a
    // comment is between: the item alone then, and the comma after it.
    let comment = |range: Range<usize>| text[range].contains('#');
    let next = list.items.get(at + 1).map(|next| next.range.start);
    let before = at.checked_sub(1).map(|ix| list.items[ix].range.end);
    let range = match (next, before) {
        (Some(next), _) if !comment(item.end..next) => item.start..next,
        (None, Some(before)) if !comment(before..item.start) => before..item.end,
        // The only one: `[]`, on one line.
        (None, None) if !comment(list.range.clone()) => list.range.start + 1..list.range.end - 1,
        _ => {
            let rest = &text[item.end..next.unwrap_or(list.range.end - 1)];
            let space = rest.len() - rest.trim_start().len();
            match rest[space..].starts_with(',') {
                true => item.start..item.end + space + 1,
                // Maybe after the comment.
                false if rest.contains(',') => return None,
                false => item,
            }
        }
    };
    Some(Edit::new(range, ""))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `front` after `edit` of `key`, both without the `---` lines.
    fn edited(front: &str, key: &str, edit: PropertyEdit) -> Option<String> {
        let text = format!("---\n{front}\n---\n\nbody\n");
        let (range, new) = edit_property(&text, key, &edit)?.compose(&text)?;
        let out = format!("{}{new}{}", &text[..range.start], &text[range.end..]);
        assert!(fields(&out).is_some(), "{out}");
        let out = out.strip_prefix("---\n").unwrap();
        Some(out.strip_suffix("\n---\n\nbody\n").unwrap().into())
    }

    fn added(front: &str, new: &str) -> Option<String> {
        edited(front, "tags", PropertyEdit::Add(new.into()))
    }

    fn removed(front: &str, item: usize) -> Option<String> {
        edited(front, "tags", PropertyEdit::Remove(item))
    }

    #[test]
    fn adds() {
        for (front, out) in [
            ("tags:", "tags: [new]"),
            ("tags: # which?\na: 1", "tags: [new] # which?\na: 1"),
            ("tags: []", "tags: [new]"),
            ("tags: one", "tags: [one, new]"),
            ("tags: #one", "tags: [\"#one\", new]"),
            ("tags: 'a, b' # two", "tags: ['a, b', new] # two"),
            ("tags: [one, \"two\"]", "tags: [one, \"two\", new]"),
            (
                "tags: [\n  one, # 1\n  two,\n]",
                "tags: [\n  one, # 1\n  two, new,\n]",
            ),
            ("tags:\n- one\na: 1", "tags:\n- one\n- new\na: 1"),
            (
                "tags:\n  - one # 1\n\na: 1",
                "tags:\n  - one # 1\n  - new\n\na: 1",
            ),
        ] {
            assert_eq!(added(front, "new").as_deref(), Some(out), "{front}");
        }
    }

    #[test]
    fn new_keys() {
        let new = |front: &str, key: &str, list| edited(front, key, PropertyEdit::New { list });
        assert_eq!(new("a: 1", "b", false).unwrap(), "a: 1\nb:");
        assert_eq!(
            new("a:\n  c: 1", " b c ", true).unwrap(),
            "a:\n  c: 1\nb c: []"
        );
        for quoted in ["x: y", "#x", "- x", "2027", "[x]", "a #b"] {
            let out = new("a: 1", quoted, false).unwrap();
            assert_eq!(out, format!("a: 1\n\"{quoted}\":"));
            assert_eq!(new(&out, quoted, false), None, "there now");
        }
        for not in ["a", "A", " ", "x\"y", "x\\y"] {
            assert_eq!(new("a: 1", not, false), None, "{not}");
        }
        let tx = edit_property("---\n---\n", "a", &PropertyEdit::New { list: false });
        let (range, text) = tx.unwrap().compose("---\n---\n").unwrap();
        assert_eq!((range, &*text), (4..4, "a:\n"));
    }

    /// `|`: the cursor, before and after.
    #[test]
    fn makes_a_front_matter() {
        for (before, after) in [
            ("|", "---\n---\n\n|"),
            ("a|b\n", "---\n---\n\na|b\n"),
            ("|\na\n", "---\n---\n\n|a\n"),
            ("---\na: 1\n---\n\nb|\n", "---\na: 1\n---\n\nb|\n"),
            ("---\na|: 1\n---\n\nb\n", "---\na: 1\n---\n\n|b\n"),
            ("---\na|: 1\n---\nb\n", "---\na: 1\n---\n\n|b\n"),
            ("---\na: 1\n---\n|", "---\na: 1\n---\n\n|"),
            ("---\na: 1\n---|", "---\na: 1\n---\n\n|"),
            ("---\n---\n\n|", "---\n---\n\n|"),
        ] {
            let at = before.find('|').unwrap();
            let text = before.replace('|', "");
            let (tx, cursor) = ensure_front_matter(&text, at).unwrap();
            let mut out = match tx.compose(&text) {
                Some((r, new)) => format!("{}{new}{}", &text[..r.start], &text[r.end..]),
                None => text,
            };
            out.insert(cursor, '|');
            assert_eq!(out, after, "{before}");
        }
        assert!(ensure_front_matter("+++\na = 1\n+++\n", 0).is_err());
        assert!(ensure_front_matter("---\nno key\n---\n", 0).is_err());
    }

    #[test]
    fn a_line_for_a_key() {
        for (text, after) in [
            ("a\n", "---\n|\n---\n\na\n"),
            ("\na\n", "---\n|\n---\n\na\n"),
            ("---\na: 1\n---\nb\n", "---\na: 1\n|\n---\nb\n"),
        ] {
            let tx = front_matter_line(text).unwrap();
            let (r, new) = tx.compose(text).unwrap();
            let mut out = format!("{}{new}{}", &text[..r.start], &text[r.end..]);
            out.insert(tx.selection.as_ref().unwrap().start, '|');
            assert_eq!(out, after);
        }
        assert!(front_matter_line("+++\n+++\n").is_err());
    }

    #[test]
    fn sets() {
        for (front, new, out) in [
            ("k: a # c\nz: 1", "b c", Some("k: b c # c\nz: 1")),
            ("k: a", " b ", Some("k: b")),
            ("k: a", "x: y", Some("k: \"x: y\"")),
            ("k: a", "b #c", Some("k: \"b #c\"")),
            ("k: 'a'", "it's", Some("k: 'it''s'")),
            ("k: \"a\"", "b", Some("k: \"b\"")),
            ("k: [T](a.md)", "[U](a.md)", Some("k: \"[U](a.md)\"")),
            // The type stays.
            ("k: a", "2027", Some("k: \"2027\"")),
            ("k: 3", "4", Some("k: 4")),
            ("k: 2027-01-01", "2027-01-02", Some("k: 2027-01-02")),
            ("k: 3", "a: b", Some("k: \"a: b\"")),
            ("k: # c", "4", Some("k: 4 # c")),
            ("k:", "a", Some("k: a")),
            ("k: a # c", "", Some("k: # c")),
            ("k: 'a'", " ", Some("k: ''")),
            // Nothing to change, or not one line.
            ("k: a", "a ", None),
            ("k: ' a'", " a", None),
            ("k:", " ", None),
            ("k: [a]", "b", None),
            ("k:\n  a: 1", "b", None),
            ("k: a\nk: b", "c", None),
        ] {
            let set = edited(front, "k", PropertyEdit::Set(new.into()));
            assert_eq!(set.as_deref(), out, "{front}, {new}");
        }
    }

    #[test]
    fn toggles() {
        for (front, out) in [
            ("k: true # c", Some("k: false # c")),
            ("k: false", Some("k: true")),
            ("k: True", Some("k: False")),
            ("k: 'true'", None),
            ("k: yes", None),
            ("k:", None),
        ] {
            let toggled = edited(front, "k", PropertyEdit::Toggle);
            assert_eq!(toggled.as_deref(), out, "{front}");
        }
    }

    #[test]
    fn what_is_typed() {
        assert_eq!(
            added("tags: [a]", "#b, a, c ,b,").unwrap(),
            "tags: [a, b, c]"
        );
        // What YAML would read as something else gets quotes.
        assert_eq!(added("tags:", "2027").unwrap(), "tags: [\"2027\"]");
        assert_eq!(
            added("tags:\n  - a", "x: y").unwrap(),
            "tags:\n  - a\n  - \"x: y\""
        );
        for typed in ["2024-01-01", "0x1F", "1_000", "12:30", ".inf", "-.5", "no"] {
            let quoted = format!("tags: [\"{typed}\"]");
            assert_eq!(added("tags:", typed).unwrap(), quoted);
        }
        for text in ["2nd", "3d-print", "v1.2", "a-b"] {
            assert_eq!(added("tags:", text).unwrap(), format!("tags: [{text}]"));
        }
        let add = |new: &str| edited("aliases: [a]", "aliases", PropertyEdit::Add(new.into()));
        assert_eq!(add("b, c").unwrap(), "aliases: [a, \"b, c\"]");
        assert_eq!(add("[T](t.md)").unwrap(), "aliases: [a, \"[T](t.md)\"]");
        for nothing in ["a", " ", ""] {
            assert_eq!(add(nothing), None);
        }
        // Nested: not ours to write.
        assert_eq!(added("tags:\n  a: 1", "b"), None);
        assert_eq!(added("other: 1", "b"), None);
    }

    #[test]
    fn removes() {
        for (front, item, out) in [
            ("tags: one # x", 0, "tags: # x"),
            ("tags: [one]", 0, "tags: []"),
            ("tags: [a, 'b', c]", 0, "tags: ['b', c]"),
            ("tags: [a, 'b', c]", 1, "tags: [a, c]"),
            ("tags: [a, 'b', c]", 2, "tags: [a, 'b']"),
            (
                "tags: [\n  a, # 1\n  b # 2\n]",
                0,
                "tags: [\n   # 1\n  b # 2\n]",
            ),
            (
                "tags: [\n  a, # 1\n  b # 2\n]",
                1,
                "tags: [\n  a, # 1\n   # 2\n]",
            ),
            (
                "tags:\n  - a\n  -\n  - b\nz: 1",
                1,
                "tags:\n  - a\n  -\nz: 1",
            ),
            ("tags:\n  - a\nz: 1", 0, "tags:\nz: 1"),
        ] {
            assert_eq!(removed(front, item).as_deref(), Some(out), "{front}");
        }
        for (front, item, out) in [
            ("tags: [a,]", 0, "tags: []"),
            ("tags: [\n  a,\n]", 0, "tags: []"),
            ("tags: [a, b,]", 1, "tags: [a,]"),
            ("tags: [\n  a,\n  b,\n]", 1, "tags: [\n  a,\n]"),
            ("tags: [\n  a,\n  b,\n]", 0, "tags: [\n  b,\n]"),
            (
                "tags: [\n  a, # 1\n  b, # 2\n]",
                1,
                "tags: [\n  a, # 1\n   # 2\n]",
            ),
        ] {
            assert_eq!(removed(front, item).as_deref(), Some(out), "{front}");
        }
        assert_eq!(removed("tags: [a]", 1), None);
        assert_eq!(removed("tags: [\n  a # 1\n  ,\n]", 0), None);
        assert_eq!(removed("tags: [a]\ntags: [b]", 0), None, "which one?");
    }
}
