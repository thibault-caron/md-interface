//! Link targets with spaces: `[a](<my file.md>)`, not `my%20file.md`, nor
//! `my file.md`, which makes no link.

use std::ops::Range;

/// `target`, a path with spaces as they are or escaped, in `<>`. `None`: it
/// has none, is a URL (`https:`, `file:`) or can't be written so. Of the
/// escapes only those of spaces and parentheses go: others (`%23`, `%25`)
/// mean something.
pub fn bracketed(target: &str) -> Option<String> {
    let path = target
        .strip_prefix('<')
        .and_then(|t| t.strip_suffix('>'))
        .unwrap_or(target);
    let scheme = path.split_once(':').is_some_and(|(s, _)| {
        s.len() > 1
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"+.-".contains(&b))
    });
    let escaped = path.contains("%20");
    let spaced = path.contains(' ') && path.len() == target.len();
    if scheme || !escaped && !spaced || path.contains(['<', '>', '\n']) {
        return None;
    }
    let new = path
        .replace("%20", " ")
        .replace("%28", "(")
        .replace("%29", ")");
    // (Spaces at the ends are not the target's in a link.)
    (new.trim() == new).then(|| format!("<{new}>"))
}

/// The targets of the links in the line `s` that [`bracketed`] changes, with
/// what they become, in order. With spaces, only what looks like a file
/// (`a b.md`, `my dir/a`): `[1](see there)` is text.
pub fn to_bracket(s: &str) -> Vec<(Range<usize>, String)> {
    let mut found = Vec::new();
    let mut done = 0;
    for (at, _) in s.match_indices("](") {
        let open = at + 2;
        if at < done || s[..at].ends_with('\\') || !s[..at].contains('[') {
            continue;
        }
        let Some(len) = target_len(&s[open..]) else {
            continue;
        };
        let range = open..open + len;
        let target = &s[range.clone()];
        if target.contains(' ') && !target.starts_with('<') && !is_file(target) {
            continue;
        }
        if let Some(new) = bracketed(target) {
            done = range.end;
            found.push((range, new));
        }
    }
    found
}

/// How long the target at the start of `s` is, up to its title or its `)`.
pub(crate) fn target_len(s: &str) -> Option<usize> {
    if s.starts_with('<') {
        return Some(s.find('>')? + 1);
    }
    let b = s.as_bytes();
    let mut depth = 0;
    let mut i = 0;
    let end = loop {
        match *b.get(i)? {
            b'\\' => i += 1,
            b'(' => depth += 1,
            b')' if depth == 0 => break i,
            b')' => depth -= 1,
            b' ' | b'\t' if title_follows(s, i) => break i,
            _ => {}
        }
        i += 1;
    };
    Some(s[..end].trim_end().len()).filter(|&len| len > 0)
}

/// Whether from the space at `at` on, `s` is a link's title and its `)`:
/// `"T")`, `'T')`. Also `(T))`, if no space is before: `a (1)` may be a name.
fn title_follows(s: &str, at: usize) -> bool {
    let title = s[at..].trim_start_matches([' ', '\t']);
    let close = match title.bytes().next() {
        Some(quote @ (b'"' | b'\'')) => quote,
        Some(b'(') if !s[..at].contains([' ', '\t']) => b')',
        _ => return false,
    };
    let b = title.as_bytes();
    let mut i = 1;
    while i < b.len() && b[i] != close {
        i += 1 + usize::from(b[i] == b'\\');
    }
    // (A byte of ASCII: the next one starts a character.)
    i < b.len() && title[i + 1..].trim_start().starts_with(')')
}

/// Has a folder or an extension.
fn is_file(target: &str) -> bool {
    let path = target.split('#').next().unwrap_or(target);
    let extension = path.rsplit_once('.').map(|(_, ext)| ext);
    path.contains('/')
        || extension.is_some_and(|ext| {
            (1..=5).contains(&ext.len()) && ext.bytes().all(|b| b.is_ascii_alphanumeric())
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_target() {
        let some = |target| bracketed(target).unwrap();
        assert_eq!(some("my%20file.md"), "<my file.md>");
        assert_eq!(some("my file.md#a%20b"), "<my file.md#a b>");
        assert_eq!(some("<my%20file.md>"), "<my file.md>");
        assert_eq!(some("été%20%281%29%205%25.png"), "<été (1) 5%25.png>");
        for kept in [
            "file.md",
            "<file.md>",
            "<my file.md>",
            "a%281%29.md",
            "https://a.b/c%20d",
            "file:///D:/a%20b.png",
            "a%20<b.md",
            "%20a.md",
            "",
        ] {
            assert_eq!(bracketed(kept), None, "{kept}");
        }
    }

    #[test]
    fn in_a_line() {
        let fix = |s: &str| {
            let found = to_bracket(s);
            let shown = found
                .iter()
                .map(|(r, new)| format!("{}={new}", &s[r.clone()]));
            shown.collect::<Vec<_>>().join("|")
        };
        assert_eq!(
            fix("[a](b c.md) ![d](e%20f.png 'T')"),
            "b c.md=<b c.md>|e%20f.png=<e f.png>"
        );
        assert_eq!(fix("[a](b (1).md)"), "b (1).md=<b (1).md>");
        assert_eq!(fix("[a](d/my b (1))"), "d/my b (1)=<d/my b (1)>");
        assert_eq!(fix("[a](it's here.md)"), "it's here.md=<it's here.md>");
        assert_eq!(
            fix("[![i](a%20b.png)](c%20d.md)"),
            "a%20b.png=<a b.png>|c%20d.md=<c d.md>"
        );
        for none in [
            "[a](b.md \"T u.md\")",
            "[a](<b c.md>)",
            "[a](see there)",
            "[a](dir/b.md (My title))",
            r#"[a](dir/b.md "a \"b\" c")"#,
            "[a](dir/a.md\t\"t u\")",
            "a](b c.md)",
            r"[a\](b c.md)",
            "[a](b c.md",
            "[a]()",
        ] {
            assert_eq!(fix(none), "", "{none}");
        }
    }
}
