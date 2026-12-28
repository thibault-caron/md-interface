//! What the user typed, as regexes that ignore case and accents (to
//! replace, they don't).

use regex::bytes::{Regex, RegexBuilder};

/// Words in any order, all required. `"a phrase"` stays whole, `-word`
/// leaves out the files that have it, `path:notes` / `-path:old` filter on
/// the file's path in the folder (`path:.md`: by extension).
#[derive(Debug, Default)]
pub struct Query {
    pub(crate) terms: Vec<Regex>,
    pub(crate) excluded: Vec<Regex>,
    pub(crate) path: Vec<Regex>,
    pub(crate) path_excluded: Vec<Regex>,
}

impl Query {
    pub fn parse(input: &str) -> Self {
        Self::read(input, |text| matcher(text.trim()))
    }

    /// To replace: the words are found only as typed, case, accents and
    /// (in quotes) spaces included. The filters are as in [`Self::parse`].
    pub fn exact(input: &str) -> Self {
        Self::read(input, |text| match text.trim() {
            "" => None,
            _ => Regex::new(&regex::escape(text)).ok(),
        })
    }

    /// `term` makes the regex of a word to find.
    fn read(input: &str, term: fn(&str) -> Option<Regex>) -> Self {
        let mut query = Self::default();
        let mut rest = input.trim_start();
        while !rest.is_empty() {
            let (negated, path, text);
            (negated, rest) = strip(rest, "-");
            (path, rest) = strip(rest, "path:");
            (text, rest) = match rest.strip_prefix('"') {
                // A quote still open runs to the end: it is being typed.
                Some(quoted) => quoted.split_once('"').unwrap_or((quoted, "")),
                None => rest.split_at(rest.find(char::is_whitespace).unwrap_or(rest.len())),
            };
            rest = rest.trim_start();
            // Too long for a regex: left out rather than failing.
            let regex = match (path, negated) {
                (false, false) => term(text),
                _ => matcher(text.trim()),
            };
            if let Some(regex) = regex {
                match (path, negated) {
                    (false, false) => query.terms.push(regex),
                    (false, true) => query.excluded.push(regex),
                    (true, false) => query.path.push(regex),
                    (true, true) => query.path_excluded.push(regex),
                }
            }
        }
        query
    }

    /// Nothing to look for (filters alone find nothing).
    pub fn is_empty(&self) -> bool {
        self.terms.is_empty()
    }

    /// One word or phrase to look for: what can be replaced.
    pub fn is_single(&self) -> bool {
        self.terms.len() == 1
    }

    pub fn has_several(&self) -> bool {
        self.terms.len() > 1
    }
}

fn strip<'a>(text: &'a str, prefix: &str) -> (bool, &'a str) {
    match text.strip_prefix(prefix) {
        // A lone `-` is text.
        Some(rest) if !rest.is_empty() && !rest.starts_with(char::is_whitespace) => (true, rest),
        _ => (false, text),
    }
}

fn matcher(text: &str) -> Option<Regex> {
    let pattern = pattern(text);
    // Also of accents alone: it would match everywhere.
    if pattern.is_empty() {
        return None;
    }
    RegexBuilder::new(&pattern)
        .case_insensitive(true)
        .build()
        .ok()
}

/// A letter with every accented form of it, the letters most languages in
/// Latin script use.
const FORMS: &[&str] = &[
    "aàáâãäåāăą",
    "cçćč",
    "dďđ",
    "eèéêëēėęě",
    "gğ",
    "iìíîïīįıİ",
    "lłľ",
    "nñńň",
    "oòóôõöøōő",
    "rřŕ",
    "sśşșš",
    "tţțť",
    "uùúûüūůűų",
    "yýÿ",
    "zźżž",
    "'’‘",
    "\"“”",
];

/// Accents as separate characters (`e` + U+0301), as some systems write them.
const MARKS: &str = "[\u{300}-\u{36f}]*";

fn pattern(text: &str) -> String {
    let mut out = String::new();
    let mut chars = text
        .chars()
        // First: `İ` gives an `i` and an accent.
        .flat_map(char::to_lowercase)
        .filter(|c| !('\u{300}'..='\u{36f}').contains(c))
        .peekable();
    while let Some(c) = chars.next() {
        // `cœur` and `coeur` find each other.
        let ligature = match (c, chars.peek()) {
            ('œ', _) => Some(('o', 'œ')),
            ('æ', _) => Some(('a', 'æ')),
            ('o', Some('e')) => Some(('o', 'œ')),
            ('a', Some('e')) => Some(('a', 'æ')),
            _ => None,
        };
        if let Some((first, joined)) = ligature {
            if c != joined {
                chars.next();
            }
            out.push_str("(?:");
            push_letter(&mut out, first);
            push_letter(&mut out, 'e');
            out.push('|');
            out.push(joined);
            out.push(')');
        } else if c.is_whitespace() {
            // Any run of spaces, also no-break ones, on one line.
            if !out.ends_with(SPACES) {
                out.push_str(SPACES);
            }
        } else {
            push_letter(&mut out, c);
        }
    }
    out
}

const SPACES: &str = r"[^\S\n]+";

fn push_letter(out: &mut String, c: char) {
    match FORMS.iter().find(|forms| forms.contains(c)) {
        Some(forms) => {
            out.push('[');
            out.push_str(forms);
            out.push(']');
            out.push_str(MARKS);
        }
        None => out.push_str(&regex::escape(c.encode_utf8(&mut [0; 4]))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn finds(query: &str, text: &str) -> bool {
        matcher(query).unwrap().is_match(text.as_bytes())
    }

    #[test]
    fn ignores_case_and_accents_both_ways() {
        for (query, text) in [
            ("ete", "Un ÉTÉ chaud"),
            ("été", "ete"),
            ("e\u{301}te\u{301}", "été"),
            ("été", "e\u{301}te\u{301}"),
            ("coeur", "Le CŒUR"),
            ("cœur", "coeur"),
            ("l'ete", "l’été"),
            ("a b", "a\u{a0} b"),
            ("c++ (x)", "C++ (x)"),
            ("İstanbul", "İstanbul"),
            ("istanbul", "İSTANBUL"),
            ("İstanbul", "istanbul"),
        ] {
            assert!(finds(query, text), "{query:?} in {text:?}");
        }
        assert!(!finds("a b", "a\nb"));
        assert!(!finds("a.c", "abc"));
    }

    #[test]
    fn reads_words_phrases_and_filters() {
        let q = Query::parse(r#"one "two three" -four path:notes -path:"old x" - "open"#);
        let counts = [&q.terms, &q.excluded, &q.path, &q.path_excluded].map(Vec::len);
        assert_eq!(counts, [4, 1, 1, 1]);
        for empty in ["", "  ", "\"\"", "-word", "path:x", "\u{301}"] {
            assert!(Query::parse(empty).is_empty(), "{empty:?}");
        }
        assert!(Query::parse("a -\u{301}").excluded.is_empty());
    }
}
