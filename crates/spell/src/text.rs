//! The words of a parsed text. Read as drawn, so `**b**old` is one word and
//! code, URLs and HTML are left out.

use std::{collections::HashMap, ops::Range, sync::Arc};

use mdi_markdown::{
    Parsed, Side,
    model::{BlockKind, Inlines, Style},
};

use crate::Speller;

/// A word no dictionary knows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mistake {
    /// In the source. Its text is not `word` if there is markup in it
    /// (`**b**old`, `caf&eacute;`): then it can't just be replaced.
    pub range: Range<usize>,
    pub word: Arc<str>,
}

/// The mistakes of a whole text, in order. Not on the UI thread for a big one.
pub fn mistakes(parsed: &Parsed, speller: &Speller) -> Vec<Mistake> {
    // Each word is looked up once, and kept once if it is wrong.
    let mut known = HashMap::<&str, Option<Arc<str>>>::new();
    let mut out = vec![];
    for (start_of_block, inlines) in prose(parsed) {
        words(inlines, |at, word, whole| {
            let mut wrong = |word| {
                let look_up = || (!speller.check(word)).then(|| Arc::from(word));
                known.entry(word).or_insert_with(look_up).clone()
            };
            let Some(mistake) = wrong(word) else {
                return;
            };
            if whole != word && wrong(whole).is_none() {
                return;
            }
            let start = inlines.source_at(at, Side::After);
            let end = inlines.source_at(at + word.len(), Side::Before);
            // Empty: all of it is one entity.
            if start < end {
                out.push(Mistake {
                    range: start_of_block + start..start_of_block + end,
                    word: mistake,
                });
            }
        });
    }
    // Blocks are, but not promised by the parser.
    out.sort_by_key(|m| m.range.start);
    out
}

/// The texts to check, each with where its block starts.
pub(crate) fn prose(parsed: &Parsed) -> impl Iterator<Item = (usize, &Inlines)> {
    parsed.blocks().flat_map(|block| {
        let (rows, own) = match &block.block.kind {
            BlockKind::CodeBlock { .. }
            | BlockKind::Html
            | BlockKind::FrontMatter { .. }
            | BlockKind::Definition
            // Its text is ours, not the source's.
            | BlockKind::Details { titled: false, .. } => (&[][..], None),
            BlockKind::Table(table) => (&table.rows[..], None),
            _ => (&[][..], Some(&block.block.inlines)),
        };
        let start = block.range.start;
        rows.iter().flatten().chain(own).map(move |i| (start, i))
    })
}

/// Calls `found` with each word to check, where it is in the text, and what it
/// is a part of: `week` of `week-end`, which may be right as a whole.
fn words<'a>(inlines: &'a Inlines, mut found: impl FnMut(usize, &'a str, &'a str)) {
    let unread = Style::CODE.0 | Style::HTML.0 | Style::KBD.0 | Style::SCRIPT.0 | Style::SMALL.0;
    let spans = inlines.spans.iter();
    let spans = spans.filter(|s| s.style.0 & unread != 0).map(|s| &s.range);
    let notes = inlines.links.iter().filter(|l| l.footnote);
    let skipped: Vec<_> = spans.chain(notes.map(|l| &l.range)).collect();

    let text = &*inlines.text;
    let skips = |r: Range<usize>| skipped.iter().any(|s| s.start < r.end && r.start < s.end);
    for chunk in text.split_whitespace() {
        // Most words, several times faster (docs/performance.md).
        if let Some(word) = plain(chunk) {
            let at = chunk.as_ptr() as usize - text.as_ptr() as usize;
            if !skips(at..at + word.len()) {
                found(at, word, word);
            }
            continue;
        }
        if is_address(chunk) {
            continue;
        }
        for run in chunk.split(|c| !in_word(c)) {
            let run = run.trim_matches(['\'', '’', '-']);
            let at = run.as_ptr() as usize - text.as_ptr() as usize;
            let end = at + run.len();
            if run.is_empty() || skips(at..end) {
                continue;
            }
            for part in run.split('-').filter(|p| is_checked(p)) {
                let start = part.as_ptr() as usize - run.as_ptr() as usize;
                found(at + start, part, run);
            }
        }
    }
}

/// `chunk` without the punctuation after it, if that leaves one word to check as
/// it is: ASCII letters, small but for the first.
fn plain(chunk: &str) -> Option<&str> {
    let word = chunk.trim_end_matches([',', '.', ';', ':', '!', '?', ')']);
    let (first, rest) = word.as_bytes().split_first()?;
    let small = !rest.is_empty() && rest.iter().all(u8::is_ascii_lowercase);
    (small && first.is_ascii_alphabetic()).then_some(word)
}

/// A URL, an email, a file's name, an identifier. Not `and/or`, `wait...what`.
fn is_address(chunk: &str) -> bool {
    let dotted = || {
        chunk.match_indices('.').any(|(i, _)| {
            chunk[..i].ends_with(char::is_alphanumeric)
                && chunk[i + 1..].starts_with(char::is_alphanumeric)
        })
    };
    chunk.contains("://") || chunk.contains(['@', '\\', '_']) || dotted()
}

/// Where a word may be cut at the end of a line; not drawn.
pub(crate) const SOFT_HYPHEN: char = '\u{AD}';

fn in_word(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '\'' | '’' | '-' | SOFT_HYPHEN) || is_combining(c)
}

/// An accent apart from its letter.
fn is_combining(c: char) -> bool {
    matches!(c, '\u{300}'..='\u{36F}')
}

/// Not a lone letter, `mp3`, `HTML`, `iPhone`; nor what dictionaries can't
/// tell: accents apart from their letters, scripts without spaces.
fn is_checked(word: &str) -> bool {
    let unspaced = |c| matches!(c, '\u{E00}'..='\u{EFF}' | '\u{1000}'..='\u{109F}' | '\u{1780}'..='\u{17FF}' | '\u{2E80}'..='\u{D7FF}' | '\u{F900}'..='\u{FAFF}' | '\u{20000}'..);
    let inner_capital = |part: &str| part.chars().skip(1).any(char::is_uppercase);
    word.chars().nth(1).is_some()
        && !word.contains(|c: char| c.is_numeric() || is_combining(c) || unspaced(c))
        && !word.split(['\'', '’']).any(inner_capital)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Dictionary;
    use mdi_markdown::parse;

    /// Every word checked, as a dictionary without words finds them.
    fn found(text: &str) -> Vec<(String, String)> {
        let speller = Speller {
            dictionaries: vec![Dictionary::new("SET UTF-8\n", "1\nzzz\n").unwrap().into()],
            ..Default::default()
        };
        let found = mistakes(&parse(text), &speller).into_iter();
        found
            .map(|m| (m.word.to_string(), text[m.range].to_string()))
            .collect()
    }

    fn words(text: &str) -> Vec<String> {
        found(text).into_iter().map(|(word, _)| word).collect()
    }

    #[test]
    fn only_the_prose() {
        let text = "---\ntitle: front\n---\n# Head `code`\n\n[link](http://x.yy)[^note] <b>bold</b> \
                    <https://au.to>\n\n```\nfence\n```\n\n<div>\nhtml\n</div>\n\n- [ ] item\n\n\
                    > quote\n\n| cell | `no` |\n|---|---|\n| été | |\n\n[^note]: foot\n\n[ref]: url\n";
        let all = [
            "Head", "link", "bold", "item", "quote", "cell", "été", "foot",
        ];
        assert_eq!(words(text), all);
        // Each is where it says.
        assert!(found(text).iter().all(|(word, source)| word == source));
    }

    /// `week-end` is in the dictionary, `week` is not. A soft hyphen is not
    /// read.
    #[test]
    fn right_as_a_whole() {
        let words = "3\nweek-end\nhello\nfoo\n";
        let speller = Speller {
            dictionaries: vec![Dictionary::new("SET UTF-8\n", words).unwrap().into()],
            ..Default::default()
        };
        let found = mistakes(&parse("week-end foo-baz he\u{ad}llo week"), &speller);
        let found: Vec<_> = found.iter().map(|m| &*m.word).collect();
        assert_eq!(found, ["baz", "week"]);
    }

    #[test]
    fn what_a_word_is() {
        for (text, all) in [
            ("don't l’homme 'quoted' dogs'", "don't l’homme quoted dogs"),
            (
                "well-known - and/or wait...what",
                "well known and or wait what",
            ),
            (
                "www.site.org me@mail.org src/main.rs snake_case C:\\dir",
                "",
            ),
            ("mp3 HTML iPhone L'OMS a x86-64 2nd", ""),
            ("cafe\u{301} 漢字 (ok), «oui»", "ok oui"),
        ] {
            assert_eq!(words(text).join(" "), all, "{text}");
        }
    }

    /// [`plain`] changes nothing: a `-` before a word is cut, but not by it.
    #[test]
    fn plain_words() {
        for word in [
            "word", "Word", "WORD", "wOrd", "a", "I", "no1", "l'eau", "été",
        ] {
            for end in ["", ",", ".", "...", "?!", ").", ":", "'", "-", "/"] {
                let chunk = format!("{word}{end}");
                assert_eq!(words(&chunk), words(&format!("-{chunk}")), "{chunk}");
            }
        }
        assert_eq!(plain("Word)."), Some("Word"));
        assert_eq!(words("`code`word code"), ["code"]);
    }

    #[test]
    fn markup_inside_a_word() {
        let pair = |a: &str, b: &str| (a.to_string(), b.to_string());
        assert_eq!(
            found("a **b**old **word**"),
            [pair("bold", "b**old"), pair("word", "word")]
        );
        assert_eq!(found("ro&eacute;le"), [pair("roéle", "ro&eacute;le")]);
    }
}
