//! A front matter's keys, and its values for one, to suggest them in other
//! files.

use super::{Value, fields, is_tags};

/// Each key of the front matter `text` starts with, and whether its value is
/// a list; `None` if it has none, or a nested one.
pub fn keys(text: &str) -> Vec<(String, Option<bool>)> {
    let fields = fields(text).unwrap_or_default();
    let keys = fields.iter().map(|field| {
        let list = match field.value {
            Value::List(_) => Some(true),
            Value::Text(_) => Some(false),
            Value::Empty | Value::Other(_) => None,
        };
        (text[field.key.clone()].to_string(), list)
    });
    keys.collect()
}

/// Each value of `key` in the front matter `text` starts with: its one-line
/// value, or the items of its list. Of tags, without `#`, and both keys
/// (`tag`, `tags`). Not a template's `{{...}}`.
pub fn values(text: &str, key: &str) -> Vec<String> {
    let tags = is_tags(key);
    let mut out = Vec::new();
    for field in fields(text).unwrap_or_default() {
        let name = &text[field.key.clone()];
        if !(name.eq_ignore_ascii_case(key) || tags && is_tags(name)) {
            continue;
        }
        let scalars = match &field.value {
            Value::Text(scalar) => std::slice::from_ref(scalar),
            Value::List(list) => &list.items,
            Value::Empty | Value::Other(_) => continue,
        };
        // `tags: a, b`: two, for most programs.
        let several = tags && matches!(field.value, Value::Text(_));
        for scalar in scalars {
            let said = scalar.text(text);
            for value in said.split(|c| several && c == ',') {
                let value = match tags {
                    true => value.trim().trim_start_matches('#').trim_start(),
                    false => value.trim(),
                };
                let one_line = !value.contains(char::is_control);
                if one_line && !matches!(value, "" | "~" | "null") && !value.contains("{{") {
                    out.push(value.to_string());
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{keys, values};

    #[test]
    fn of_one_line() {
        assert_eq!(values("---\na: [\"b\\nc\", d]\n---\n", "a"), ["d"]);
    }

    #[test]
    fn of_a_file() {
        let text = "---\na: 1\n\"b c\": [x]\nd:\ne:\n  f: 1\n---\n";
        let found = keys(text);
        let found: Vec<_> = found.iter().map(|(k, list)| (&**k, *list)).collect();
        let expected = [
            ("a", Some(false)),
            ("b c", Some(true)),
            ("d", None),
            ("e", None),
        ];
        assert_eq!(found, expected);
    }

    #[test]
    fn of_a_key() {
        let text = "---\ntags: [a, '#b', \"{{x}}\", \"c d\"]\nTag: e, f\nsubject:\n  - \"[T](a.md)\"\n  -\n  - g, h\nn: ~\no:\n  a: 1\n---\nbody\n";
        assert_eq!(values(text, "tags"), ["a", "b", "c d", "e", "f"]);
        assert_eq!(values(text, "Subject"), ["[T](a.md)", "g, h"]);
        for none in ["n", "o", "a", "other"] {
            assert!(values(text, none).is_empty(), "{none}");
        }
        assert!(values("tags: a\n", "tags").is_empty());
    }
}
