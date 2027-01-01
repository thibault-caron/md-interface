//! Reads a YAML front matter's fields, each piece with its place in the
//! text, so that it can be drawn and edited without touching the rest.
//!
//! Not a YAML parser: one-line values and lists of them. Anything else is
//! [`Value::Other`], to be shown as it is and never rewritten. On purpose it
//! also reads what is often written but is not YAML: a Markdown link or a
//! `#tag` without quotes ([`Scalar::valid`] is then false).

use std::borrow::Cow;
use std::ops::Range;

/// A top-level `key: value`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Field {
    /// Without its quotes.
    pub key: Range<usize>,
    /// Just after the `:`.
    pub after_key: usize,
    /// Its lines, the last one's break included. Not the blank lines around,
    /// nor the comments, but for indented ones below.
    pub lines: Range<usize>,
    pub value: Value,
    /// Has comments, which rewriting the value would lose. Not told for
    /// [`Value::Other`].
    pub comments: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Value {
    Empty,
    Text(Scalar),
    List(List),
    /// Nested, on several lines, or not understood.
    Other(Range<usize>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct List {
    /// From the `[` or the first `-` to the `]` or the last item's end.
    pub range: Range<usize>,
    /// `[a, b]`, not one `- a` per line.
    pub inline: bool,
    pub items: Vec<Scalar>,
}

/// A value on one line. An item with nothing in it has an empty range.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scalar {
    /// Its quotes included.
    pub range: Range<usize>,
    pub quotes: Quotes,
    /// False for what YAML would refuse or read as something else, and needs
    /// quotes: `[text](url)`, `#tag`.
    pub valid: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Quotes {
    None,
    Single,
    Double,
}

impl Scalar {
    /// What it says: no quotes, escapes replaced. `text`: the whole text it
    /// was read from.
    pub fn text<'a>(&self, text: &'a str) -> Cow<'a, str> {
        let raw = &text[self.range.clone()];
        match self.quotes {
            Quotes::None => Cow::Borrowed(raw),
            Quotes::Single => match &raw[1..raw.len() - 1] {
                s if s.contains("''") => Cow::Owned(s.replace("''", "'")),
                s => Cow::Borrowed(s),
            },
            Quotes::Double => match &raw[1..raw.len() - 1] {
                s if s.contains('\\') => Cow::Owned(unescape(s)),
                s => Cow::Borrowed(s),
            },
        }
    }

    /// Whether YAML takes it for a number, a date, a boolean or nothing.
    pub fn is_typed(&self, text: &str) -> bool {
        self.quotes == Quotes::None && is_typed(&text[self.range.clone()])
    }

    /// Of a boolean, which one. Not of `yes` or `no`: a text for YAML 1.2.
    pub fn checked(&self, text: &str) -> Option<bool> {
        match &text[self.range.clone()] {
            "true" | "True" | "TRUE" => Some(true),
            "false" | "False" | "FALSE" => Some(false),
            _ => None,
        }
    }

    /// The source for `new` in this value's place, with its quotes, or some
    /// if they are needed. `inline`: in a list `[a, b]`. As it is written if
    /// `new` is what it says already and that can stay.
    pub fn rewritten(&self, text: &str, new: &str, inline: bool) -> String {
        let same = self.text(text) == new;
        let breaks = new.contains(char::is_control);
        match self.quotes {
            Quotes::None if is_plain(new, inline) && (same || !is_typed(new)) => new.into(),
            Quotes::Single | Quotes::Double if same => text[self.range.clone()].into(),
            Quotes::Single if !breaks => format!("'{}'", new.replace('\'', "''")),
            _ => double_quoted(new),
        }
    }
}

/// The source for a new value, with quotes if it needs some.
pub fn written(value: &str, inline: bool) -> String {
    match is_plain(value, inline) && !is_typed(value) {
        true => value.into(),
        false => double_quoted(value),
    }
}

/// [`written`], where a number, a date or a boolean is meant as one.
pub(crate) fn retyped(value: &str) -> String {
    match is_plain(value, false) {
        true => value.into(),
        false => double_quoted(value),
    }
}

/// Whether `value` can be written without quotes.
fn is_plain(value: &str, inline: bool) -> bool {
    !value.is_empty()
        && !value.starts_with(['"', '\'', ' ', '\t'])
        && !value.contains(char::is_control)
        && plain_len(value, inline) == Some((value.len(), true))
}

/// YAML takes it for a number, a date, a boolean or nothing if it has no
/// quotes.
fn is_typed(value: &str) -> bool {
    let words = ["true", "false", "null", "yes", "no", "on", "off", "~"];
    let number = value.trim_start_matches(['+', '-']);
    let digits = number.trim_start_matches('.');
    let dated = digits.starts_with(|c: char| c.is_ascii_digit())
        && value
            .chars()
            .all(|c| c.is_ascii_digit() || "_:.+-TZ".contains(c));
    let based = number.strip_prefix("0x").or(number.strip_prefix("0o"));
    let based = based.is_some_and(|n| n.chars().all(|c| c.is_ascii_hexdigit()));
    let special = [".inf", ".nan"]
        .iter()
        .any(|n| number.eq_ignore_ascii_case(n));
    dated
        || based
        || special
        || value.parse::<f64>().is_ok()
        || words.iter().any(|w| value.eq_ignore_ascii_case(w))
}

fn double_quoted(value: &str) -> String {
    let mut out = String::from("\"");
    for c in value.chars() {
        match c {
            '"' | '\\' => out.extend(['\\', c]),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => out.push_str(&format!("\\x{:02X}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// The fields of the YAML front matter at the start of `text`, in order.
/// `None`: no front matter, a TOML one (not read yet), or one that does not
/// start with a key.
pub fn fields(text: &str) -> Option<Vec<Field>> {
    let end = super::end(text)?;
    if !text.starts_with("---") {
        return None;
    }
    let std::ops::Range { start, end: close } = super::body(&text[..end]);
    let mut at = start;
    let mut fields: Vec<Field> = Vec::new();
    while at < close {
        let next = line_end(text, at);
        let line = &text[at..next];
        let start = line.trim_start();
        // Of the field above only if it goes on below. An indented `#` may be
        // text, in a `|` block.
        let comment = start.starts_with('#') && (line.len() == start.len() || fields.is_empty());
        if start.is_empty() || comment {
        } else if let Some((key, after)) = key(line) {
            fields.push(Field {
                key: at + key.start..at + key.end,
                after_key: at + after,
                lines: at..next,
                value: Value::Empty,
                comments: false,
            });
        } else {
            fields.last_mut()?.lines.end = next;
        }
        at = next;
    }
    for field in &mut fields {
        // Nothing read goes past the field.
        let text = &text[..field.lines.end];
        (field.value, field.comments) = value(text, field.after_key).unwrap_or_else(|| {
            let start = skip_spaces(text, field.after_key);
            (Value::Other(start..text.trim_end().len()), false)
        });
    }
    Some(fields)
}

/// The top-level key `line` starts with, without its quotes, and where its
/// value starts.
pub(crate) fn key(line: &str) -> Option<(Range<usize>, usize)> {
    let line = line.trim_end();
    if line.starts_with([' ', '\t', '{', '}', '[', ']']) || line == "-" || line.starts_with("- ") {
        return None;
    }
    if let Some(quote) = line.chars().next().filter(|c| matches!(c, '"' | '\'')) {
        let close = 1 + line[1..].find(quote)?;
        let colon = skip_spaces(line, close + 1);
        return line[colon..]
            .starts_with(':')
            .then_some((1..close, colon + 1));
    }
    let name = match line.split_once(": ") {
        Some((name, _)) => name,
        None => line.strip_suffix(':')?,
    };
    Some((0..name.trim_end().len(), name.len() + 1))
}

/// The value from `at` to the end of `text`, and whether it has comments.
fn value(text: &str, at: usize) -> Option<(Value, bool)> {
    let first_end = line_end(text, at);
    if let Some(comment) = rest_of_line(text, at) {
        if first_end == text.len() {
            return Some((Value::Empty, comment));
        }
        let (list, comments) = block_list(text, first_end)?;
        return Some((Value::List(list), comment || comments));
    }
    let start = skip_spaces(text, at);
    // A list first: `["a](b)"]` is no link. `[a](b)` is no list, as
    // something follows its `]`.
    let list = text[start..].starts_with('[').then(|| {
        let (list, comments) = inline_list(text, start)?;
        let comment = last_line(text, list.range.end)?;
        Some((Value::List(list), comments || comment))
    });
    list.flatten().or_else(|| {
        let scalar = scalar(text, start, false)?;
        let comment = last_line(text, scalar.range.end)?;
        Some((Value::Text(scalar), comment))
    })
}

/// [`rest_of_line`], on the last line of `text`.
fn last_line(text: &str, at: usize) -> Option<bool> {
    rest_of_line(text, at).filter(|_| line_end(text, at) == text.len())
}

/// One `- item` per line, from the line at `at` to the end of `text`.
fn block_list(text: &str, mut at: usize) -> Option<(List, bool)> {
    let mut items: Vec<Scalar> = Vec::new();
    let mut comments = false;
    let mut first = None;
    while at < text.len() {
        let next = line_end(text, at);
        let dash = skip_spaces(text, at);
        let rest = &text[dash..next];
        if rest.starts_with('#') {
            comments = true;
        } else if !rest.trim().is_empty() {
            let after = rest.strip_prefix('-')?;
            let indent = *first.get_or_insert((dash, dash - at));
            if !after.starts_with([' ', '\t', '\r', '\n']) && !after.is_empty()
                || indent.1 != dash - at
            {
                return None;
            }
            let item = match rest_of_line(text, dash + 1) {
                Some(_) => Scalar {
                    range: dash + 1..dash + 1,
                    quotes: Quotes::None,
                    valid: true,
                },
                None => scalar(text, skip_spaces(text, dash + 1), false)?,
            };
            comments |= rest_of_line(text, item.range.end)?;
            items.push(item);
        }
        at = next;
    }
    let range = first?.0..items.last()?.range.end;
    let inline = false;
    Some((
        List {
            range,
            inline,
            items,
        },
        comments,
    ))
}

/// `[a, b]` at `start`, on one line or several.
fn inline_list(text: &str, start: usize) -> Option<(List, bool)> {
    let mut items = Vec::new();
    let mut comments = false;
    let mut at = start + 1;
    loop {
        at = skip_lines(text, at, &mut comments);
        if !text[at..].starts_with(']') {
            let item = scalar(text, at, true)?;
            at = skip_lines(text, item.range.end, &mut comments);
            items.push(item);
            if text[at..].starts_with(',') {
                at += 1;
                continue;
            }
        }
        if !text[at..].starts_with(']') {
            return None;
        }
        let range = start..at + 1;
        let inline = true;
        return Some((
            List {
                range,
                inline,
                items,
            },
            comments,
        ));
    }
}

/// The value at `at`, up to its end on that line. In a list `[a, b]`
/// (`inline`), up to the `,` or `]`. `None`: not a simple value.
fn scalar(text: &str, at: usize, inline: bool) -> Option<Scalar> {
    let s = &text[at..line_end(text, at)];
    let (len, quotes, valid) = match s.as_bytes().first()? {
        b'"' => (quoted_len(s, b'"')?, Quotes::Double, true),
        b'\'' => (quoted_len(s, b'\'')?, Quotes::Single, true),
        _ => {
            let (len, valid) = plain_len(s, inline)?;
            (len, Quotes::None, valid)
        }
    };
    Some(Scalar {
        range: at..at + len,
        quotes,
        valid,
    })
}

/// The length of the quoted text `s` starts with, quotes included.
fn quoted_len(s: &str, quote: u8) -> Option<usize> {
    let b = s.as_bytes();
    let mut i = 1;
    while i < b.len() {
        if b[i] == b'\\' && quote == b'"' {
            i += 2;
        } else if b[i] != quote {
            i += 1;
        } else if quote == b'\'' && b.get(i + 1) == Some(&quote) {
            i += 2;
        } else {
            return Some(i + 1);
        }
    }
    None
}

/// The length of the unquoted text the line `s` starts with, and whether it
/// is valid YAML.
fn plain_len(s: &str, inline: bool) -> Option<(usize, bool)> {
    let b = s.as_bytes();
    let space = |i: usize| b.get(i).is_none_or(u8::is_ascii_whitespace);
    let image = s.starts_with("![") && link_len(&s[1..]).is_some();
    let mut valid = !image;
    match b[0] {
        b'!' if image => {}
        b'&' | b'*' | b'!' | b'|' | b'>' | b'%' | b'@' | b'`' | b'{' | b'}' | b']' | b',' => {
            return None;
        }
        b'-' | b'?' if space(1) => return None,
        b'#' => valid = false,
        _ => {}
    }
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'\n' => break,
            b'#' if i > 0 && space(i - 1) => break,
            b',' | b']' if inline => break,
            b'{' | b'}' if inline => return None,
            // A key in the value.
            b':' if space(i + 1) || inline && b",[]{}".contains(&b[i + 1]) => return None,
            b'[' => match link_len(&s[i..]) {
                Some(len) => {
                    let link = &s[i..i + len];
                    valid &= i > 0 && !inline && !link.contains(": ") && !link.contains(" #");
                    i += len;
                    continue;
                }
                None if i == 0 || inline => return None,
                None => {}
            },
            _ => {}
        }
        i += 1;
    }
    Some((s[..i].trim_end().len(), valid))
}

/// The length of the Markdown link `s` starts with (`[text](url)`), if it
/// does, on its first line.
pub(super) fn link_len(s: &str) -> Option<usize> {
    let close = closing(s, 0, b'[', b']')?;
    let open = close + 1;
    if s.as_bytes().get(open) != Some(&b'(') {
        return None;
    }
    if s[open + 1..].starts_with('<') {
        let line = &s[..line_end(s, 0)];
        let end = open + line[open..].find('>')?;
        // A title may follow the url.
        return Some(end + line[end..].find(')')? + 1);
    }
    Some(closing(s, open, b'(', b')')? + 1)
}

/// Where the bracket at `at` closes, on the same line.
pub(super) fn closing(s: &str, at: usize, open: u8, close: u8) -> Option<usize> {
    let b = s.as_bytes();
    let mut depth = 0usize;
    let mut i = at;
    while i < b.len() && b[i] != b'\n' {
        match b[i] {
            b'\\' => i += 1,
            c if c == open => depth += 1,
            c if c == close => {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

/// Nothing more on the line from `at`: whether a comment is there. `None`:
/// something is.
fn rest_of_line(text: &str, at: usize) -> Option<bool> {
    let rest = &text[at..line_end(text, at)];
    let trimmed = rest.trim();
    if trimmed.is_empty() {
        return Some(false);
    }
    // `key: #tag` is a comment too, but is not meant as one.
    let after = trimmed.strip_prefix('#')?;
    let spaced = rest.starts_with([' ', '\t']);
    let tag =
        text[..at].ends_with([':', '-']) && !after.is_empty() && !after.starts_with([' ', '#']);
    (spaced && !tag).then_some(true)
}

/// Past spaces, line breaks and comments.
fn skip_lines(text: &str, mut at: usize, comments: &mut bool) -> usize {
    let mut line_start = false;
    loop {
        at = skip_spaces(text, at);
        let rest = &text[at..];
        if rest.starts_with(['\r', '\n']) {
            at += 1;
            line_start = true;
        } else if rest.starts_with('#') && (line_start || rest[1..].starts_with([' ', '\r', '\n']))
        {
            *comments = true;
            at = line_end(text, at);
        } else {
            return at;
        }
    }
}

fn skip_spaces(text: &str, at: usize) -> usize {
    text.len() - text[at..].trim_start_matches([' ', '\t']).len()
}

/// After the break of the line `at` is in.
fn line_end(text: &str, at: usize) -> usize {
    text[at..].find('\n').map_or(text.len(), |nl| at + nl + 1)
}

/// The escapes of a double-quoted YAML text. An unknown one is kept.
fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(at) = rest.find('\\') {
        out.push_str(&rest[..at]);
        let escape = &rest[at..];
        let hex = |digits: usize| {
            let code = escape.get(2..2 + digits)?;
            let c = char::from_u32(u32::from_str_radix(code, 16).ok()?)?;
            Some((c, 2 + digits))
        };
        let found = match escape.as_bytes().get(1) {
            Some(&c @ (b'"' | b'\\' | b'/' | b' ')) => Some((c as char, 2)),
            Some(b'n') => Some(('\n', 2)),
            Some(b't') => Some(('\t', 2)),
            Some(b'r') => Some(('\r', 2)),
            Some(b'0') => Some(('\0', 2)),
            Some(b'_') => Some(('\u{a0}', 2)),
            Some(b'x') => hex(2),
            Some(b'u') => hex(4),
            Some(b'U') => hex(8),
            _ => None,
        };
        let (c, len) = found.unwrap_or(('\\', 1));
        out.push(c);
        rest = &escape[len..];
    }
    out + rest
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each field on a line: `key=text`, `key=[a|b]` (`-[` for one item per
    /// line), `key?raw` for what is not read. `!`: not valid, `#`: comments.
    fn read(yaml: &str) -> String {
        let text = format!("---\n{yaml}---\n# After\n");
        let fields = fields(&text).expect("fields");
        let item = |s: &Scalar| format!("{}{}", s.text(&text), if s.valid { "" } else { "!" });
        let shown = fields.iter().map(|f| {
            let value = match &f.value {
                Value::Empty => "=".into(),
                Value::Text(s) => format!("={}", item(s)),
                Value::List(l) => {
                    let items: Vec<_> = l.items.iter().map(item).collect();
                    let dash = if l.inline { "" } else { "-" };
                    format!("={dash}[{}]", items.join("|"))
                }
                Value::Other(range) => format!("?{}", &text[range.clone()]),
            };
            let comments = if f.comments { " #" } else { "" };
            format!("{}{value}{comments}", &text[f.key.clone()])
        });
        shown.collect::<Vec<_>>().join("\n")
    }

    #[test]
    fn simple_values() {
        assert_eq!(read("title: Été: no\n"), "title?Été: no");
        assert_eq!(read("title: A b  \nn:\n"), "title=A b\nn=");
        assert_eq!(read("a: 1 # one\nb: # none\n"), "a=1 #\nb= #");
        assert_eq!(read("a: x#y\nu: http://a.b/#c\n"), "a=x#y\nu=http://a.b/#c");
        assert_eq!(read("\"a b\": 1\n'c' : 2\nd : 3\n"), "a b=1\nc=2\nd=3");
        assert_eq!(read("a: 1\r\nb: 'x'\r\n"), "a=1\nb=x");
        assert_eq!(read("a: -1\nb: a [1] c\n"), "a=-1\nb=a [1] c");
        assert_eq!(read(""), "");
    }

    #[test]
    fn quotes_and_escapes() {
        assert_eq!(read("a: 'it''s: #1' # c\n"), "a=it's: #1 #");
        assert_eq!(
            read("a: \"x \\\"y\\\" \\u00e9\\\\ \\q\"\n"),
            "a=x \"y\" é\\ \\q"
        );
        assert_eq!(read("a: 'x' y\n"), "a?'x' y");
        assert_eq!(read("a: \"x\n  y\"\n"), "a?\"x\n  y\"");
    }

    #[test]
    fn lists() {
        assert_eq!(read("tags: [a, 'b, c', d e]\n"), "tags=[a|b, c|d e]");
        assert_eq!(read("tags: []\na: [x, ]\n"), "tags=[]\na=[x]");
        assert_eq!(read("tags:\n  - a\n  - \"b\"\nc: 1\n"), "tags=-[a|b]\nc=1");
        assert_eq!(read("tags:\n- a\n-\n- b\n"), "tags=-[a||b]");
        assert_eq!(read("tags: [\n  a,\n  b\n]\nc: 1\n"), "tags=[a|b]\nc=1");
        assert_eq!(read("tags:\r\n  - a\r\n  -\r\n"), "tags=-[a|]");
    }

    #[test]
    fn comments_in_lists() {
        assert_eq!(read("t:\n  - a\n  # no\n  - b\n"), "t=-[a|b] #");
        assert_eq!(read("t:\n  - a # why\n"), "t=-[a] #");
        assert_eq!(read("t: [\n  a, # why\n  b ]\n"), "t=[a|b] #");
        assert_eq!(read("t:\n  - a\n  # no\nb: 1\n"), "t=-[a] #\nb=1");
        assert_eq!(read("  # c\nb: é\n"), "b=é");
        // Of the next key.
        assert_eq!(read("t:\n  - a\n\n# next\nb: 1\n"), "t=-[a]\nb=1");
    }

    #[test]
    fn links_and_tags_without_quotes() {
        assert_eq!(read("s: [T](a.md)\n"), "s=[T](a.md)!");
        assert_eq!(read("s: \"[T](a.md)\"\n"), "s=[T](a.md)");
        assert_eq!(read("s: see [T](a.md)\n"), "s=see [T](a.md)");
        assert_eq!(
            read("s: [[T, u](a.md), [O](<b (1.md>), \"[P](c)\"]\n"),
            "s=[[T, u](a.md)!|[O](<b (1.md>)!|[P](c)]"
        );
        assert_eq!(read("s:\n  - [T: u](a_(b).md)\n"), "s=-[[T: u](a_(b).md)!]");
        assert_eq!(read("s: ![i](a.png)\n"), "s=![i](a.png)!");
        assert_eq!(read("s: [\"a](b\", \"c)\"]\n"), "s=[a](b|c)]");
        assert_eq!(read("s: [\"a\"](b)\n"), "s=[\"a\"](b)!");
        assert_eq!(read("tags: [#a, b]\n"), "tags=[#a!|b]");
        assert_eq!(read("tags:\n  - #a\n  - # no\n"), "tags=-[#a!|] #");
        assert_eq!(read("color: #fff\n"), "color=#fff!");
    }

    #[test]
    fn not_simple() {
        for value in [
            " {a: 1}",
            " [[a, b], c]",
            " [[Page]]",
            " [a: 1]",
            " [a, , b]",
            " [a",
            " [a] b",
            " &x y",
            " *x",
            " {{title}}",
            " |\n  a\n  # b",
            " a\n  b",
        ] {
            let yaml = format!("k:{value}\nz: 1\n");
            assert_eq!(read(&yaml), format!("k?{}\nz=1", &value[1..]));
        }
        assert_eq!(read("k:\n  a: 1\n  b: 2\n"), "k?\n  a: 1\n  b: 2");
        assert_eq!(read("k:\n  - a: 1\n    b: 2\n"), "k?\n  - a: 1\n    b: 2");
        assert_eq!(read("k:\n  - a\n    - b\n"), "k?\n  - a\n    - b");
        assert_eq!(fields("---\njust text\n---\n"), None);
        assert_eq!(fields("+++\na = 1\n+++\n"), None);
        assert_eq!(fields("# No\n"), None);
    }

    #[test]
    fn places() {
        let text = "---\n# c\ntags:\n  - é\n  - b\n\nz: 'q' # c\n---\n";
        let fields = fields(text).unwrap();
        let [tags, z] = &fields[..] else { panic!() };
        assert_eq!(&text[tags.lines.clone()], "tags:\n  - é\n  - b\n");
        assert_eq!(&text[..tags.after_key], "---\n# c\ntags:");
        let Value::List(list) = &tags.value else {
            panic!()
        };
        assert_eq!(&text[list.range.clone()], "- é\n  - b");
        let Value::Text(q) = &z.value else { panic!() };
        assert_eq!(&text[q.range.clone()], "'q'");
        assert_eq!(&text[z.lines.clone()], "z: 'q' # c\n");
    }

    /// What is written is read back the same, wherever it goes.
    #[test]
    fn rewritten_values() {
        let pieces = [
            "a", "é", ": ", "#", " ", "'", "\"", "\\", ",", "[", "](", ")", "{", "-", "1", "\n",
        ];
        let mut seed = 7usize;
        for n in 0..20_000 {
            let mut new = String::new();
            for _ in 0..n % 7 {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
                new += pieces[(seed >> 33) % pieces.len()];
            }
            for old in ["x", "'x'", "\"x\""] {
                let text = format!("---\nk: {old}\n---\n");
                let Value::Text(old) = fields(&text).unwrap().remove(0).value else {
                    panic!()
                };
                let one = old.rewritten(&text, &new, false);
                let two = old.rewritten(&text, &new, true);
                let text = format!("---\nk: {one}\nl: [{two}, {two}]\nm:\n  - {one}\n---\n");
                for field in fields(&text).unwrap() {
                    let items = match field.value {
                        Value::Text(s) => vec![s],
                        Value::List(l) => l.items,
                        other => panic!("{text}: {other:?}"),
                    };
                    for item in items {
                        assert!(item.valid && item.text(&text) == new, "{text}");
                    }
                }
            }
        }
    }

    /// Anything typed: no panic, and places in order.
    #[test]
    fn any_text() {
        let pieces = [
            "a", "é", ": ", ":", "\n", "\r\n", "- ", "-", "[", "]", "](", ")", "<", ">", ",", "#",
            " ", "'", "\"", "\\", "!", "{", "\n  - ", "\nk: ",
        ];
        let mut seed = 7usize;
        for n in 0..50_000 {
            let mut text = String::from("---\nk: ");
            for _ in 0..n % 17 {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
                text += pieces[(seed >> 33) % pieces.len()];
            }
            text += "\n---\n";
            let mut at = 0;
            for f in fields(&text).unwrap_or_default() {
                assert!(at <= f.lines.start && f.key.end < f.after_key, "{text:?}");
                at = f.lines.end;
                let items = match f.value {
                    Value::Empty => vec![],
                    Value::Text(s) => vec![s],
                    Value::List(l) => l.items,
                    Value::Other(range) => {
                        assert!(text.get(range).is_some(), "{text:?}");
                        vec![]
                    }
                };
                let mut from = f.after_key;
                for item in items {
                    assert!(from <= item.range.start && item.range.end <= at, "{text:?}");
                    from = item.range.end;
                    item.text(&text);
                }
            }
        }
    }
}
