//! Inserts a template (another file's text): its body at the cursor, its
//! front matter at the top. If the text has one, only the keys missing there
//! are added: nothing written is changed.

use super::*;
use mdi_text::Edit;

/// `{{title}}`, `{{date}}` and `{{time}}` replaced, as Obsidian does. Any
/// other `{{...}}` is kept.
pub fn fill_template(template: &str, title: &str, date: &str, time: &str) -> String {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(at) = rest.find("{{") {
        let (before, from) = rest.split_at(at);
        out.push_str(before);
        let value = from.find("}}").and_then(|end| {
            let value = match from[2..end].trim() {
                "title" => title,
                "date" => date,
                "time" => time,
                _ => return None,
            };
            Some((value, end + 2))
        });
        let (value, len) = value.unwrap_or(("{{", 2));
        out.push_str(value);
        rest = &from[len..];
    }
    out + rest
}

/// Inserts `template`, in place of the selection. The error says why nothing
/// can be, for the user.
pub fn insert_template(
    text: &str,
    selection: Range<usize>,
    template: &str,
) -> Result<Transaction, &'static str> {
    const NOTHING: &str = "The template has nothing to add here";
    if text.trim().is_empty() && !template.trim().is_empty() {
        let tx = Transaction::new(vec![Edit::new(0..text.len(), template)]);
        return Ok(tx.with_selection(template.len()..template.len()));
    }
    let front = |text: &str| crate::front_matter::end(text).unwrap_or(0);
    let old = &text[..front(text)];
    let (new, body) = template.split_at(front(template));

    let mut edits = Vec::new();
    // What goes at the very top.
    let mut top = String::new();
    if !new.is_empty() && old.is_empty() {
        top = format!("{}\n", new.trim_end_matches('\n'));
        if !text.starts_with('\n') {
            top.push('\n');
        }
    } else if !new.is_empty() {
        let missing = missing_keys(old, new)?;
        if !missing.is_empty() {
            let close = closing_line(old);
            edits.push(Edit::new(close..close, missing));
        }
    }

    // Never inside the front matter.
    let at = if selection.start < old.len() {
        old.len()..old.len()
    } else {
        selection.clone()
    };
    let after = &text[at.end..];
    let mut cursor = selection.end;
    let mut body = match new.is_empty() {
        true => body.to_string(),
        false => body.trim_start_matches('\n').to_string(),
    };
    if body.trim().is_empty() {
        body.clear();
    } else {
        cursor = at.end;
        if !old.is_empty() && at.start == old.len() {
            let gap = if old.ends_with('\n') { "\n" } else { "\n\n" };
            body = format!("{gap}{}\n", body.trim_matches('\n'));
            if !after.is_empty() && !after.starts_with('\n') {
                body.push('\n');
            }
        } else if after.starts_with('\n') && body.ends_with('\n') {
            body.pop();
        }
    }
    // One edit where both go at the same place.
    if !body.is_empty() && at.start == 0 {
        top.push_str(&body);
        edits.push(Edit::new(at, top));
    } else {
        if !top.is_empty() {
            edits.push(Edit::new(0..0, top));
        }
        if !body.is_empty() {
            edits.push(Edit::new(at, body));
        }
    }
    if edits.is_empty() {
        return Err(NOTHING);
    }
    let tx = Transaction::new(edits);
    let cursor = tx.map_offset_after(cursor);
    Ok(tx.with_selection(cursor..cursor))
}

/// Where the last line of a front matter starts.
fn closing_line(front: &str) -> usize {
    front.trim_end().rfind('\n').map_or(0, |at| at + 1)
}

/// The lines of `new`'s keys that `old` does not have.
fn missing_keys(old: &str, new: &str) -> Result<String, &'static str> {
    if !old.starts_with("---") || !new.starts_with("---") {
        return Err("Only YAML front matter can be completed from a template");
    }
    const UNREADABLE: &str = "Can't tell the keys of the front matter apart";
    let old = entries(old).ok_or(UNREADABLE)?;
    let new = entries(new).ok_or(UNREADABLE)?;
    let missing = new
        .into_iter()
        .filter(|(key, _)| old.iter().all(|(k, _)| k != key));
    Ok(missing.map(|(_, lines)| lines).collect())
}

/// The top-level keys of a YAML front matter, each with its lines: those of
/// its value, and the comments just above it. `None`: not written as one key
/// per line.
fn entries(front: &str) -> Option<Vec<(&str, String)>> {
    let from = front.find('\n')? + 1;
    let mut entries: Vec<(&str, String)> = Vec::new();
    // Comments and blank lines: of the next key, unless this one goes on.
    let mut above = String::new();
    for line in front[from..closing_line(front).max(from)].split_inclusive('\n') {
        if line.trim().is_empty() || line.starts_with('#') {
            above.push_str(line);
        } else if let Some(key) = key(line) {
            entries.push((key, std::mem::take(&mut above) + line));
        } else {
            let (_, lines) = entries.last_mut()?;
            lines.push_str(&std::mem::take(&mut above));
            lines.push_str(line);
        }
    }
    Some(entries)
}

/// The key that `line` starts with, if it is a top-level one.
fn key(line: &str) -> Option<&str> {
    let line = line.trim_end();
    if line.starts_with([' ', '\t', '{', '}', '[', ']']) || line == "-" || line.starts_with("- ") {
        return None;
    }
    if let Some(quote) = line.chars().next().filter(|c| matches!(c, '"' | '\'')) {
        let (key, rest) = line[1..].split_once(quote)?;
        return rest.trim_start().starts_with(':').then_some(key);
    }
    let key = line.split_once(": ").map(|(key, _)| key);
    key.or(line.strip_suffix(':')).map(str::trim_end)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `|` is the cursor, before and after.
    fn insert(input: &str, template: &str) -> String {
        let at = input.find('|').unwrap();
        let text = input.replacen('|', "", 1);
        let tx = insert_template(&text, at..at, template).unwrap();
        let (range, new) = tx.compose(&text).unwrap();
        let mut out = text.clone();
        out.replace_range(range, &new);
        out.insert(tx.selection.unwrap().start, '|');
        out
    }

    #[test]
    fn placeholders() {
        let fill = |t| fill_template(t, "{{date}} é", "2026-12-29", "14:05");
        assert_eq!(
            fill("title-link: \"[{{title}}](<./{{ title }}.md>)\""),
            "title-link: \"[{{date}} é](<./{{date}} é.md>)\""
        );
        assert_eq!(fill("{{date}}T{{time}}"), "2026-12-29T14:05");
        let kept = "{{other}} {{date:YYYY}} {{ {{";
        assert_eq!(fill(kept), kept);
        assert_eq!(fill("{{{date}}"), "{{{date}}");
    }

    #[test]
    fn whole_or_at_the_cursor() {
        assert_eq!(
            insert("|\n", "---\na: 1\n---\n\n# T\n"),
            "---\na: 1\n---\n\n# T\n|"
        );
        assert_eq!(insert("a\n|\nb\n", "- x\n- y\n"), "a\n- x\n- y|\nb\n");
        assert_eq!(insert("a|b\n", "x"), "ax|b\n");
    }

    #[test]
    fn front_matter_goes_to_the_top() {
        let template = "---\na: 1\n---\n\nbody\n";
        assert_eq!(
            insert("# H\n|\n", template),
            "---\na: 1\n---\n\n# H\nbody|\n"
        );
        assert_eq!(insert("|# H\n", template), "---\na: 1\n---\n\nbody\n|# H\n");
        assert_eq!(
            insert("# H|\n", "---\na: 1\n---"),
            "---\na: 1\n---\n\n# H|\n"
        );
    }

    #[test]
    fn only_missing_keys() {
        let template = "---\n# who\nauthor: me\ntitle: \n\"date\": 1\ncreator:\n  - role: x\n\n    text: y\ntags:\n- a\n---\n";
        assert_eq!(
            insert(
                "---\ntitle:   Mine # kept\ndate: 2\n---\n\ntext|\n",
                template
            ),
            "---\ntitle:   Mine # kept\ndate: 2\n# who\nauthor: me\ncreator:\n  - role: x\n\n    text: y\ntags:\n- a\n---\n\ntext|\n"
        );
        // All there: said, not done.
        let text = "---\na: 1\n---\n";
        assert!(insert_template(text, 0..0, "---\na: 2\n---\n").is_err());
    }

    /// The cursor is in the front matter when a file was just opened.
    #[test]
    fn body_goes_below_the_front_matter() {
        let template = "---\nb: 2\n---\n\n# T\n";
        assert_eq!(
            insert("|---\na: 1\n---\n\ntext\n", template),
            "---\na: 1\nb: 2\n---\n\n# T\n|\ntext\n"
        );
        assert_eq!(
            insert("---\na: 1\n---|", template),
            "---\na: 1\nb: 2\n---\n\n# T\n|"
        );
    }

    #[test]
    fn not_readable() {
        let err = |text, template| insert_template(text, 0..0, template).is_err();
        assert!(err("+++\na = 1\n+++\n", "+++\nb = 1\n+++\n"));
        assert!(err("---\n{a: 1}\n---\n", "---\nb: 1\n---\n"));
        // Nothing to complete: any kind.
        assert!(!err("text\n", "+++\nb = 1\n+++\n"));
    }
}
