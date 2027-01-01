//! Adds and removes items of a front matter's lists (YAML), touching only
//! the item: quotes, comments and layout around it stay as written.

use std::ops::Range;

use mdi_text::{Edit, Transaction};

use crate::{
    front_matter::{Field, List, Scalar, Value, fields, is_tags, written},
    lines,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ListEdit {
    /// At the end. Of tags: several with commas between, `#` left out.
    Add(String),
    /// Counted without the empty ones, as they are drawn.
    Remove(usize),
}

/// Edits the list of `key` in the front matter `text` starts with; one value
/// counts as a list of it. `None`: nothing to change, or not such a field.
pub fn edit_list(text: &str, key: &str, edit: &ListEdit) -> Option<Transaction> {
    let fields = fields(text)?;
    let field = fields.iter().find(|f| text[f.key.clone()] == *key)?;
    // Written twice: which one is meant is not known.
    let same = fields.iter().filter(|f| text[f.key.clone()] == *key);
    if same.count() > 1 {
        return None;
    }
    let edit = match edit {
        ListEdit::Add(typed) => add(text, field, &wanted(typed, is_tags(key)))?,
        ListEdit::Remove(item) => remove(text, field, *item)?,
    };
    Some(Transaction::new(vec![edit]))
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
    fn edited(front: &str, key: &str, edit: ListEdit) -> Option<String> {
        let text = format!("---\n{front}\n---\n\nbody\n");
        let (range, new) = edit_list(&text, key, &edit)?.compose(&text)?;
        let out = format!("{}{new}{}", &text[..range.start], &text[range.end..]);
        assert!(fields(&out).is_some(), "{out}");
        let out = out.strip_prefix("---\n").unwrap();
        Some(out.strip_suffix("\n---\n\nbody\n").unwrap().into())
    }

    fn added(front: &str, new: &str) -> Option<String> {
        edited(front, "tags", ListEdit::Add(new.into()))
    }

    fn removed(front: &str, item: usize) -> Option<String> {
        edited(front, "tags", ListEdit::Remove(item))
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
        let add = |new: &str| edited("aliases: [a]", "aliases", ListEdit::Add(new.into()));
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
