//! Heading anchors, for `[text](#some-heading)` links: GitHub's rules.

use std::borrow::Cow;

use crate::{BlockRef, Parsed};

/// GitHub's anchor for a heading text: lowercase, spaces to `-`, and only
/// letters, digits, `-` and `_` kept. (Repeated headings get `-1`, `-2`...:
/// see [`Parsed::find_anchor`].)
pub(crate) fn slug(heading: &str) -> String {
    slug_chars(heading).collect()
}

/// The characters of [`slug`], without building it.
fn slug_chars(heading: &str) -> impl Iterator<Item = char> + '_ {
    heading
        .trim()
        .chars()
        .filter_map(|c| match c {
            ' ' => Some('-'),
            '-' | '_' => Some(c),
            c if c.is_alphanumeric() => Some(c),
            _ => None,
        })
        .flat_map(char::to_lowercase)
}

/// The path a `file://` URL names, its escapes still there; `None` for
/// another address. On Windows without the `/` before a drive, and with the
/// `//` before a server's name.
pub fn file_url_path(url: &str) -> Option<Cow<'_, str>> {
    let rest = url.strip_prefix("file://")?;
    Some(match rest.as_bytes() {
        [b'/', _, b':', ..] if cfg!(windows) => rest[1..].into(),
        [first, ..] if cfg!(windows) && *first != b'/' => format!("//{rest}").into(),
        _ => rest.into(),
    })
}

/// A link's target with its `%XX` escapes decoded: `my%20notes.md` ->
/// `my notes.md`. A `%` not followed by two hex digits stays; unchanged if
/// the result is not UTF-8.
pub fn percent_decode(s: &str) -> Cow<'_, str> {
    if !s.contains('%') {
        return s.into();
    }
    let hex = |b: Option<&u8>| b.and_then(|&b| (b as char).to_digit(16));
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match (bytes[i], hex(bytes.get(i + 1)), hex(bytes.get(i + 2))) {
            (b'%', Some(high), Some(low)) => {
                out.push((high * 16 + low) as u8);
                i += 3;
            }
            (b, _, _) => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8(out).map_or(s.into(), Cow::Owned)
}

impl Parsed {
    /// Every heading block with its anchor id, in order: GitHub numbers
    /// repeated ones `-1`, `-2`...
    pub fn heading_ids(&self) -> impl Iterator<Item = (BlockRef<'_>, String)> {
        let mut seen: std::collections::HashMap<String, usize> = Default::default();
        self.headings().map(move |block| {
            let base = slug(&block.inlines.written());
            let n = seen.entry(base.clone()).or_insert(0);
            let id = if *n == 0 { base } else { format!("{base}-{n}") };
            *n += 1;
            (block, id)
        })
    }

    /// The block `#anchor` points to (`anchor` without the `#`): a heading,
    /// or else where an HTML tag has it as `id` (or `<a name>`). Same ids as [`Self::heading_ids`], without building them: each
    /// heading's slug is compared as it is produced (most stop at the
    /// first character), and only the two slugs the anchor can come from
    /// are counted: the anchor itself, and its base before a `-N`.
    pub fn find_anchor(&self, anchor: &str) -> Option<usize> {
        let anchor = anchor.to_lowercase();
        // `intro-2`: the third `intro` (or a heading whose slug is `intro-2`).
        let numbered = anchor.rsplit_once('-').and_then(|(base, n)| {
            // As `heading_ids` writes it: digits, no leading zero.
            let all_digits =
                !n.starts_with('0') && !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit());
            let n: usize = n.parse().ok().filter(|_| all_digits)?;
            (n > 0).then_some((base, n))
        });
        let (mut whole_seen, mut base_seen) = (0, 0);
        for block in self.headings() {
            let text = &*block.inlines.written();
            if slug_chars(text).eq(anchor.chars()) {
                if whole_seen == 0 {
                    return Some(block.ix);
                }
                whole_seen += 1;
            }
            if let Some((base, n)) = numbered
                && slug_chars(text).eq(base.chars())
            {
                if base_seen == n {
                    return Some(block.ix);
                }
                base_seen += 1;
            }
        }
        let (at, _) = self.targets().find(|(_, id)| id.to_lowercase() == anchor)?;
        let ix = self.block_ix_at(at);
        (ix < self.block_count()).then_some(ix)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse;

    /// Against the obvious count, in a text of several chunks.
    #[test]
    fn heading_ix_at_finds_the_section() {
        let mut text = "intro\n\n".to_string();
        for i in 0..300 {
            text += &format!("# H{i}\n\npara\n\n> ## Q\n\n- a\n- b\n\n");
        }
        let doc = crate::parse(&text);
        let starts: Vec<usize> = doc.headings().map(|b| b.range.start).collect();
        assert_eq!(starts.len(), 600);
        for at in 0..=text.len() {
            let before = starts.iter().filter(|&&s| s <= at).count();
            assert_eq!(doc.heading_ix_at(at), before.checked_sub(1), "byte {at}");
        }
        assert_eq!(crate::parse("").heading_ix_at(0), None);
    }

    #[test]
    fn slugs() {
        assert_eq!(slug("Hello, World!"), "hello-world");
        assert_eq!(slug("  Step 3: the `list`  "), "step-3-the-list");
        assert_eq!(slug("Ünïcode_and-dash"), "ünïcode_and-dash");
    }

    /// Tags shown as text are not part of the id.
    #[test]
    fn ids_leave_out_tags() {
        for (source, id) in [
            ("## The <code>x</code> option\n", "the-x-option"),
            ("## <b>Bold</b> t\n", "bold-t"),
            ("## <img src=\"x.png\" width=\"20\"> Logo\n", "logo"),
            ("## a <u>b</u>  c\n", "a-b--c"),
        ] {
            let doc = parse(source);
            assert_eq!(doc.heading_ids().next().unwrap().1, id);
            assert_eq!(doc.find_anchor(id), Some(0));
        }
    }

    #[test]
    fn decodes_percent_escapes() {
        assert_eq!(percent_decode("my%20notes.md"), "my notes.md");
        assert_eq!(percent_decode("caf%C3%A9"), "café");
        assert_eq!(percent_decode("100%"), "100%");
        assert_eq!(percent_decode("%zz%4"), "%zz%4");
        assert_eq!(percent_decode("%zz%41"), "%zzA");
        assert_eq!(percent_decode("%FF"), "%FF");
    }

    /// `find_anchor` agrees with `heading_ids` for every id, also when a
    /// heading's own slug looks numbered (`Intro 1`).
    #[test]
    fn find_anchor_matches_heading_ids() {
        let doc = parse(
            "# Intro\n\n## Intro 1\n\n## Intro\n\n### Intro\n\n# A-1\n\n# A\n\n# A\n\n# x-0\n\n# x\n\n# x\n",
        );
        let ids: Vec<(usize, String)> = doc.heading_ids().map(|(b, id)| (b.ix, id)).collect();
        for (ix, id) in &ids {
            let first = ids.iter().find(|(_, other)| other == id).unwrap().0;
            assert_eq!(doc.find_anchor(id), Some(first), "#{id} (block {ix})");
        }
        for missing in ["intro-3", "a-3", "x-01", "intro-", "nope"] {
            let want = ids.iter().find(|(_, id)| id == missing).map(|(ix, _)| *ix);
            assert_eq!(doc.find_anchor(missing), want, "#{missing}");
        }
    }

    #[test]
    fn finds_repeated_headings() {
        let doc = parse("# Intro\n\ntext\n\n## Intro\n\n## Other\n");
        assert_eq!(doc.find_anchor("intro"), Some(0));
        assert_eq!(doc.find_anchor("intro-1"), Some(2));
        assert_eq!(doc.find_anchor("Other"), Some(3));
        assert_eq!(doc.find_anchor("text"), None);
    }
}
