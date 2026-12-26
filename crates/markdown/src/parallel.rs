//! Parsing a big text on all cores. The text is cut into parts at lines
//! where a new top-level block starts whatever comes before
//! ([`cut_after`]), the parts are parsed in parallel and their chunks
//! joined: positions are relative to each chunk, so nothing is shifted. The
//! result is the same as a parse on one core (the tests compare them):
//!
//! - a cut inside an unclosed code fence or HTML block (a block of the
//!   part before runs to its end) is dropped: both parts are parsed again
//!   as one;
//! - link definitions apply to the whole text: a chunk that used a label
//!   defined in another chunk is parsed again knowing it. A label defined
//!   in two parts gives up (the first one wins, which a part can't know).

use std::{collections::HashMap, ops::Range};

use rayon::prelude::*;

use crate::blocks::Chunk;
use crate::parse::{Dest, Labels, Window, parse_window};

/// Smallest chunk: below it, splitting costs more than it saves.
const MIN_CHUNK: usize = 256 * 1024;

/// The chunks of `text` parsed on all cores, or `None` to parse it on one
/// (small text, one core, or a label defined twice).
pub(crate) fn chunks(text: &str) -> Option<Vec<Chunk>> {
    let size = (text.len() / rayon::current_num_threads()).max(MIN_CHUNK);
    if text.len() < 2 * size {
        return None;
    }
    chunks_in_parts(text, size)
}

struct Part {
    range: Range<usize>,
    /// `None` until parsed.
    window: Option<Window>,
}

impl Part {
    fn window(&self) -> &Window {
        self.window.as_ref().expect("parsed")
    }
}

fn chunks_in_parts(text: &str, size: usize) -> Option<Vec<Chunk>> {
    // No cut inside the front matter: it can hold blank lines.
    let front = crate::front_matter::end(text).unwrap_or(0);
    let mut cuts = vec![0];
    while let Some(cut) = cut_after(text, (cuts[cuts.len() - 1] + size).max(front)) {
        cuts.push(cut);
    }
    cuts.push(text.len());
    let mut parts: Vec<Part> = cuts
        .windows(2)
        .map(|w| Part {
            range: w[0]..w[1],
            window: None,
        })
        .collect();

    // Parse; join the parts across wrong cuts; repeat until none is left.
    let no_labels = Labels::new();
    loop {
        parts
            .par_iter_mut()
            .filter(|c| c.window.is_none())
            .for_each(|c| {
                c.window = Some(parse_window(
                    &text[c.range.clone()],
                    &no_labels,
                    c.range.start == 0,
                ))
            });
        let mut joined: Vec<Part> = Vec::with_capacity(parts.len());
        for c in parts {
            match joined.last_mut() {
                Some(prev) if prev.window.as_ref().is_some_and(|w| w.open_at_end()) => {
                    prev.range.end = c.range.end;
                    prev.window = None;
                }
                _ => joined.push(c),
            }
        }
        parts = joined;
        if parts.iter().all(|c| c.window.is_some()) {
            break;
        }
    }
    if parts.iter().any(|c| c.window().footnote_unsure) {
        return None;
    }

    // Link definitions: the first one of each label, all parts together.
    let mut defined: HashMap<&str, (usize, &Dest)> = HashMap::new();
    for (k, c) in parts.iter().enumerate() {
        for d in &c.window().defs {
            match defined.get(d.label.as_str()) {
                Some(&(other, _)) if other != k => return None,
                Some(_) => {}
                None => {
                    defined.insert(&d.label, (k, &d.dest));
                }
            }
        }
    }
    let labels: Labels = defined
        .into_iter()
        .map(|(label, (_, dest))| (label.to_string(), dest.clone()))
        .collect();
    if !labels.is_empty() {
        parts
            .par_iter_mut()
            .filter(|c| c.window().asked.iter().any(|l| labels.contains_key(l)))
            .for_each(|c| {
                c.window = Some(parse_window(
                    &text[c.range.clone()],
                    &labels,
                    c.range.start == 0,
                ))
            });
    }

    // A part's first chunk may start with text: it follows the last block
    // of the part before, which is how parts are read anyway.
    let per_part: Vec<Vec<Chunk>> = parts
        .into_par_iter()
        .map(|c| c.window.expect("parsed").flat.into_chunks())
        .collect();
    Some(per_part.into_iter().flatten().collect())
}

/// The first line start after `from` where a top-level block starts,
/// whatever comes before: right after a blank line, with a letter or `#`.
/// Not a list marker, `>`, fence, indent, `|` or `<`, which could continue
/// or close something above. Only an open code fence or HTML block can
/// still run over it (`Flat::open_at_end` catches that).
fn cut_after(text: &str, from: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut start = from + bytes.get(from..)?.iter().position(|&b| b == b'\n')? + 1;
    let mut after_blank = false;
    while start < bytes.len() {
        let end = bytes[start..]
            .iter()
            .position(|&b| b == b'\n')
            .map_or(bytes.len(), |n| start + n);
        let line = &bytes[start..end];
        if after_blank
            && line
                .first()
                .is_some_and(|&b| b.is_ascii_alphabetic() || b == b'#')
        {
            return Some(start);
        }
        after_blank = line.iter().all(|b| matches!(b, b' ' | b'\t' | b'\r'));
        start = end + 1;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Parsed, blocks::tree};

    /// Every kind of block, with blank lines and letter lines inside code
    /// fences and HTML blocks (wrong cuts), and `[ref]` used before and
    /// after its definition.
    const BODY: &str = "# Title\n\nSome *em* and [ref] and [link](u) and [nodef].\nnext line\n\n- a\n- b\n\n  more b\n  - nested\n\nafter list\n\n1. one\n2. two\n\nthree\n\n> quote\n> more\n\nq\n\n```rust\nfn x() {}\n\nlet y;\n\n# not a heading\n```\n\n    indented\n\npara\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\n<div>\nhtml\n</div>\n\n<!--\n\nhidden\n\n-->\n\n<pre>\n\nraw\n\n</pre>\n\n---\n\nSetext\n===\n\n1. ---\n\nnote[^1] and[^w] so![^1]\n\n![alt][ref]\n\n[^1]: one\n\n    more\n\n[^w]: w\n\nlast *one* [ref]\n\n";

    fn text() -> String {
        // Front matter with a blank line and a column-0 line in it, where
        // a chunk must not be cut.
        let front = "---\ntitle: A\n\ntags: [b]\n---\n";
        format!(
            "{front}{}[ref]: https://x \"T\"\n\n{}",
            BODY.repeat(2),
            BODY
        )
    }

    fn on_one_core(text: &str) -> Parsed {
        Parsed {
            tree: tree(parse_window(text, &HashMap::new(), true).flat.into_chunks()),
        }
    }

    fn joined(chunks: Vec<Chunk>) -> Parsed {
        Parsed { tree: tree(chunks) }
    }

    #[test]
    fn any_part_size_gives_the_same_document() {
        let text = text();
        let want = on_one_core(&text);
        let mut cut = 0;
        for size in 1..text.len() {
            if let Some(chunks) = chunks_in_parts(&text, size) {
                cut += 1;
                assert_eq!(joined(chunks), want, "part size {size}");
            }
        }
        assert!(cut > text.len() / 2, "gave up {} times", text.len() - cut);
    }

    #[test]
    fn label_defined_in_two_parts_gives_up() {
        let text = "[a]: x\n\npara [a]\n\nb\n\n[a]: y\n\nc [a]\n";
        assert!(chunks_in_parts(text, 1).is_none());
    }

    /// A footnote reference in a link's text pairs the brackets one way
    /// with its definition, another without: parts without it give up.
    #[test]
    fn footnotes_in_other_parts_match_one_parse() {
        let text = "a [[^1] x](u) b\n\nc [^1](v) d\n\ne[^1]\n\n[^1]: note\n";
        assert!(chunks_in_parts(text, 1).is_none());
        let text = "a [^1] b\n\nc[^2]\n\n[^1]: one\n\n[^2]: two\n";
        let chunks = chunks_in_parts(text, 1).expect("plain references are safe");
        assert_eq!(joined(chunks), on_one_core(text));
    }

    #[test]
    fn big_text_uses_all_cores_and_matches() {
        let text = BODY.repeat(2 * MIN_CHUNK / BODY.len() + 1);
        let got = chunks(&text);
        if rayon::current_num_threads() > 1 {
            assert_eq!(joined(got.expect("parsed in parts")), on_one_core(&text));
        }
    }
}
