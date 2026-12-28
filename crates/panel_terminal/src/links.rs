//! Web addresses and files named in the terminal's text.

use std::{
    ops::Range,
    path::{Path, PathBuf},
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    Web(String),
    /// As written: it may not exist. The line is from 1.
    File(String, Option<usize>),
}

/// The link around the character `ix` of a line, and where it is.
pub fn at(line: &[char], ix: usize) -> Option<(Range<usize>, Target)> {
    web(line, ix).or_else(|| file(line, ix))
}

/// The target of a link marked by the program itself. Only the kinds that
/// are safe to open.
pub fn marked(uri: &str) -> Option<Target> {
    if let Some(rest) = uri.strip_prefix("file://") {
        // After the computer's name.
        let path = &rest[rest.find('/')?..];
        let (path, line) = match path.split_once('#') {
            Some((path, place)) => (path, number(place.trim_start_matches('L'))),
            None => (path, None),
        };
        return Some(Target::File(decode(path), line));
    }
    let known = ["https://", "http://", "mailto:"];
    known
        .iter()
        .any(|scheme| uri.starts_with(scheme))
        .then(|| Target::Web(uri.into()))
}

/// The characters around `ix` up to one that `ends` a link.
fn around(line: &[char], ix: usize, ends: impl Fn(char) -> bool) -> Option<Range<usize>> {
    if ends(*line.get(ix)?) {
        return None;
    }
    let start = line[..ix].iter().rposition(|c| ends(*c));
    let end = line[ix..].iter().position(|c| ends(*c));
    Some(start.map_or(0, |s| s + 1)..end.map_or(line.len(), |e| ix + e))
}

/// Spaces, and the lines of the boxes programs draw.
fn blank(c: char) -> bool {
    c.is_whitespace() || c.is_control() || ('\u{2500}'..='\u{259f}').contains(&c)
}

fn web(line: &[char], ix: usize) -> Option<(Range<usize>, Target)> {
    let word = around(line, ix, |c| blank(c) || "\"<>`".contains(c))?;
    let starts = |at: usize| {
        let mut schemes = ["https://", "http://"].into_iter();
        schemes.any(|s| {
            line[at..word.end]
                .iter()
                .copied()
                .take(s.len())
                .eq(s.chars())
        })
    };
    let start = (word.start..=ix).rev().find(|at| starts(*at))?;
    let mut end = word.end;
    // What belongs to the sentence around it.
    while let Some(last) = line[start..end].last() {
        let count = |c: char| line[start..end].iter().filter(|x| **x == c).count();
        let sentence = match last {
            ')' => count(')') > count('('),
            ']' => count(']') > count('['),
            c => ".,;:!?'*}".contains(*c),
        };
        if !sentence {
            break;
        }
        end -= 1;
    }
    let text: String = line[start..end].iter().collect();
    let named = !text.ends_with("//");
    (named && ix < end).then_some((start..end, Target::Web(text)))
}

fn file(line: &[char], ix: usize) -> Option<(Range<usize>, Target)> {
    let word = around(line, ix, |c| blank(c) || "\"'`<>()[]{}|,;=*".contains(c))?;
    let chars = &line[word.clone()];
    let drive = chars.len() > 2 && chars[1] == ':' && "\\/".contains(chars[2]);
    let from = if drive { 2 } else { 0 };
    let mark = chars[from..].iter().position(|c| ":#".contains(*c));
    let mut end = mark.map_or(chars.len(), |m| from + m);
    let path: String = chars[..end].iter().collect();
    let mut place = None;
    if mark.is_some() {
        // `:12` or `#L12`.
        let digits = end + 1 + (chars.get(end + 1) == Some(&'L')) as usize;
        let rest: String = chars.get(digits..).unwrap_or_default().iter().collect();
        place = number(&rest);
        if place.is_some() {
            end = digits + rest.chars().take_while(char::is_ascii_digit).count();
        }
    }
    let path = match place {
        Some(_) => path,
        None => {
            let trimmed = path.trim_end_matches(['.', '!', '?']);
            end = trimmed.chars().count();
            trimmed.to_string()
        }
    };
    let range = word.start..word.start + end;
    (!path.is_empty() && range.contains(&ix)).then_some((range, Target::File(path, place)))
}

/// The number `text` starts with.
fn number(text: &str) -> Option<usize> {
    let end = text.find(|c: char| !c.is_ascii_digit());
    text[..end.unwrap_or(text.len())].parse().ok()
}

/// `%20` and such.
fn decode(text: &str) -> String {
    let mut bytes = Vec::new();
    let mut rest = text.as_bytes();
    while let [first, after @ ..] = rest {
        let hex = after.get(..2).filter(|_| *first == b'%');
        let hex = hex.and_then(|h| std::str::from_utf8(h).ok());
        let byte = hex.and_then(|h| u8::from_str_radix(h, 16).ok());
        bytes.push(byte.unwrap_or(*first));
        rest = if byte.is_some() { &after[2..] } else { after };
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

/// The file `written` names, from the first of `folders` that has it. Reads
/// the disk: to call off the UI thread.
pub fn find(written: &str, folders: &[PathBuf]) -> Option<PathBuf> {
    let home = written.strip_prefix("~/");
    if let Some(rest) = home {
        let path = std::env::home_dir()?.join(rest);
        return path.is_file().then_some(path);
    }
    // As agents and `git diff` write them, if not the name itself.
    let short = ["@", "a/", "b/"]
        .iter()
        .find_map(|p| written.strip_prefix(p));
    let names = std::iter::once(written).chain(short);
    names
        .flat_map(|name| folders.iter().map(move |f| f.join(Path::new(name))))
        .find(|path| path.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The link at the `^` under the line, as its text and target.
    fn link(line: &str, under: &str) -> Option<(String, Target)> {
        let chars: Vec<char> = line.chars().collect();
        let (range, target) = at(&chars, under.chars().count() - 1)?;
        Some((chars[range].iter().collect(), target))
    }

    #[test]
    fn web_addresses() {
        for (line, under, expected) in [
            ("see https://x.io/a?b=c.", "      ^", "https://x.io/a?b=c"),
            ("(http://x.io/a_(b))", "     ^", "http://x.io/a_(b)"),
            ("[x](https://x.io/a)", "        ^", "https://x.io/a"),
            ("│https://x.io│", "   ^", "https://x.io"),
        ] {
            let expected = (expected.to_string(), Target::Web(expected.into()));
            assert_eq!(link(line, under), Some(expected), "{line}");
        }
        assert_eq!(link("https:// x", "  ^").map(|l| l.0), Some("https".into()));
    }

    #[test]
    fn files() {
        for (line, under, shown, path, place) in [
            ("in docs/a.md.", "    ^", "docs/a.md", "docs/a.md", None),
            (
                "Update(docs/a.md)",
                "         ^",
                "docs/a.md",
                "docs/a.md",
                None,
            ),
            (
                "é src/a.rs:12:5: error",
                "   ^",
                "src/a.rs:12",
                "src/a.rs",
                Some(12),
            ),
            ("`a.md#L7`", "  ^", "a.md#L7", "a.md", Some(7)),
            ("a.md:10-20", " ^", "a.md:10", "a.md", Some(10)),
            (r"C:\x\a.md:3", "  ^", r"C:\x\a.md:3", r"C:\x\a.md", Some(3)),
        ] {
            let expected = (shown.to_string(), Target::File(path.into(), place));
            assert_eq!(link(line, under), Some(expected), "{line}");
        }
        assert_eq!(link("a.rs:12: error", "       ^"), None, "after it");
        assert_eq!(link("a  b", "  ^"), None);
    }

    #[test]
    fn marked_links() {
        let file = |path: &str, line| Some(Target::File(path.into(), line));
        assert_eq!(
            marked("file://pc/a%20b/%C3%A9.md#L4"),
            file("/a b/é.md", Some(4))
        );
        assert_eq!(marked("file:///100%.md"), file("/100%.md", None));
        assert_eq!(
            marked("https://x.io"),
            Some(Target::Web("https://x.io".into()))
        );
        assert_eq!(marked("javascript:alert(1)"), None);
        assert_eq!(marked("smb://x/y"), None);
    }
}
