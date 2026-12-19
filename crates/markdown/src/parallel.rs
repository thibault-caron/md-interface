//! Parsing a big text on all cores. The text is cut into chunks at lines
//! where a new top-level block starts whatever comes before
//! ([`cut_after`]), the chunks are parsed in parallel and their items
//! joined: positions are relative to each item, so nothing is shifted. The
//! result is the same as a parse on one core (the tests compare them):
//!
//! - a cut inside an unclosed code fence or HTML block (a block of the
//!   chunk before runs to its end) is dropped: both chunks are parsed again
//!   as one;
//! - link definitions apply to the whole text: a chunk that used a label
//!   defined in another chunk is parsed again knowing it. A label defined
//!   in two chunks gives up (the first one wins, which a chunk can't know).

use std::{collections::HashMap, ops::Range};

use rayon::prelude::*;

use crate::blocks::Item;
use crate::parse::{Window, parse_window};

/// Smallest chunk: below it, splitting costs more than it saves.
const MIN_CHUNK: usize = 256 * 1024;

/// The items of `text` parsed on all cores, or `None` to parse it on one
/// (small text, one core, or a label defined twice).
pub(crate) fn items(text: &str) -> Option<Vec<Item>> {
    let size = (text.len() / rayon::current_num_threads()).max(MIN_CHUNK);
    if text.len() < 2 * size {
        return None;
    }
    items_in_chunks(text, size)
}

struct Chunk {
    range: Range<usize>,
    /// `None` until parsed.
    window: Option<Window>,
}

impl Chunk {
    fn window(&self) -> &Window {
        self.window.as_ref().expect("parsed")
    }
}

fn items_in_chunks(text: &str, size: usize) -> Option<Vec<Item>> {
    // No cut inside the front matter: it can hold blank lines.
    let front = crate::front_matter::end(text).unwrap_or(0);
    let mut cuts = vec![0];
    while let Some(cut) = cut_after(text, (cuts[cuts.len() - 1] + size).max(front)) {
        cuts.push(cut);
    }
    cuts.push(text.len());
    let mut chunks: Vec<Chunk> = cuts
        .windows(2)
        .map(|w| Chunk {
            range: w[0]..w[1],
            window: None,
        })
        .collect();

    // Parse; join the chunks across wrong cuts; repeat until none is left.
    let no_labels = HashMap::new();
    loop {
        chunks
            .par_iter_mut()
            .filter(|c| c.window.is_none())
            .for_each(|c| {
                c.window = Some(parse_window(
                    &text[c.range.clone()],
                    &no_labels,
                    c.range.start == 0,
                ))
            });
        let mut joined: Vec<Chunk> = Vec::with_capacity(chunks.len());
        for c in chunks {
            match joined.last_mut() {
                Some(prev) if prev.window.as_ref().is_some_and(runs_to_end) => {
                    prev.range.end = c.range.end;
                    prev.window = None;
                }
                _ => joined.push(c),
            }
        }
        chunks = joined;
        if chunks.iter().all(|c| c.window.is_some()) {
            break;
        }
    }

    // Link definitions: the first url of each label, all chunks together.
    let mut defined: HashMap<&str, (usize, &str)> = HashMap::new();
    for (k, c) in chunks.iter().enumerate() {
        for d in &c.window().defs {
            match defined.get(d.label.as_str()) {
                Some(&(other, _)) if other != k => return None,
                Some(_) => {}
                None => {
                    defined.insert(&d.label, (k, &d.url));
                }
            }
        }
    }
    let labels: HashMap<String, String> = defined
        .into_iter()
        .map(|(label, (_, url))| (label.to_string(), url.to_string()))
        .collect();
    if !labels.is_empty() {
        chunks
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

    let parts: Vec<Vec<Item>> = chunks
        .into_par_iter()
        .map(|c| c.window.expect("parsed").into_items())
        .collect();
    let mut items: Vec<Item> = Vec::with_capacity(parts.iter().map(Vec::len).sum());
    for part in parts {
        let mut part = part.into_iter();
        // A chunk's item 0 (text before its first block) follows the last
        // block of the chunk before; empty after a cut.
        let head = part.next().expect("item 0");
        match items.last_mut() {
            None => items.push(head),
            Some(last) if head.len > 0 => last.append(head),
            Some(_) => {}
        }
        items.extend(part);
    }
    Some(items)
}

/// A block runs to the chunk's end: something (a code fence, an HTML
/// block) was still open there, so the cut after it is wrong.
fn runs_to_end(w: &Window) -> bool {
    w.blocks.iter().any(|b| b.range.end >= w.len)
}

/// The first line start after `from` where a top-level block starts,
/// whatever comes before: right after a blank line, with a letter or `#`.
/// Not a list marker, `>`, fence, indent, `|` or `<`, which could continue
/// or close something above. Only an open code fence or HTML block can
/// still run over it ([`runs_to_end`] catches that).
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

    /// Every kind of block, with blank lines and letter lines inside code
    /// fences and HTML blocks (wrong cuts), and `[ref]` used before and
    /// after its definition.
    const BODY: &str = "# Title\n\nSome *em* and [ref] and [link](u) and [nodef].\nnext line\n\n- a\n- b\n\n  more b\n  - nested\n\nafter list\n\n1. one\n2. two\n\nthree\n\n> quote\n> more\n\nq\n\n```rust\nfn x() {}\n\nlet y;\n\n# not a heading\n```\n\n    indented\n\npara\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\n<div>\nhtml\n</div>\n\n<!--\n\nhidden\n\n-->\n\n<pre>\n\nraw\n\n</pre>\n\n---\n\nSetext\n===\n\n1. ---\n\nlast *one* [ref]\n\n";

    fn text() -> String {
        // Front matter with a blank line and a column-0 line in it, where
        // a chunk must not be cut.
        let front = "---\ntitle: A\n\ntags: [b]\n---\n";
        format!("{front}{}[ref]: https://x\n\n{}", BODY.repeat(2), BODY)
    }

    fn on_one_core(text: &str) -> Vec<Item> {
        parse_window(text, &HashMap::new(), true).into_items()
    }

    #[test]
    fn any_chunk_size_gives_the_same_items() {
        let text = text();
        let want = on_one_core(&text);
        let mut cut = 0;
        for size in 1..text.len() {
            if let Some(items) = items_in_chunks(&text, size) {
                cut += 1;
                assert_eq!(items, want, "chunk size {size}");
            }
        }
        assert!(cut > text.len() / 2, "gave up {} times", text.len() - cut);
    }

    #[test]
    fn label_defined_in_two_chunks_gives_up() {
        let text = "[a]: x\n\npara [a]\n\nb\n\n[a]: y\n\nc [a]\n";
        assert!(items_in_chunks(text, 1).is_none());
    }

    #[test]
    fn big_text_uses_all_cores_and_matches() {
        let text = BODY.repeat(2 * MIN_CHUNK / BODY.len() + 1);
        let items = items(&text);
        if rayon::current_num_threads() > 1 {
            assert_eq!(items.expect("parsed in chunks"), on_one_core(&text));
        }
    }
}
