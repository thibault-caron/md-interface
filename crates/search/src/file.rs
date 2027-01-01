//! One file: does it match, which lines to show, how good a match it is.

use std::{ops::Range, path::Path};

use regex::bytes::Regex;

use crate::{FileMatch, FileMatches, LineMatch, MAX_LINES, Match, Query, fingerprint};

/// Matches read per word and file: beyond, the word is everywhere.
const MAX_HITS: usize = 10_000;
/// Longest excerpt, in bytes.
const EXCERPT: usize = 240;
/// A line is cut before its first match when that ends further than the
/// first number, keeping the second: in bytes.
const LEAD: (usize, usize) = (EXCERPT / 2, 30);
/// To replace, the match itself must show, even in a narrow panel.
const SHORT_LEAD: (usize, usize) = (24, 12);
/// The extensions of markdown files, as `shared::FileKind`.
const MARKDOWN: &[&str] = &["md", "markdown", "mdown", "mkd"];

pub(crate) fn is_markdown(path: &Path) -> bool {
    let extension = path.extension().and_then(|e| e.to_str());
    extension.is_some_and(|e| MARKDOWN.iter().any(|m| e.eq_ignore_ascii_case(m)))
}

pub(crate) fn path_allowed(relative: &Path, query: &Query) -> bool {
    if query.path.is_empty() && query.path_excluded.is_empty() {
        return true;
    }
    let path = relative.to_string_lossy();
    let has = |regex: &Regex| regex.is_match(path.as_bytes());
    query.path.iter().all(has) && !query.path_excluded.iter().any(has)
}

/// `None` unless each word is in the text or in the path.
pub(crate) fn search(
    path: &Path,
    relative: &Path,
    content: &[u8],
    query: &Query,
) -> Option<FileMatch> {
    // As the editor: a byte order mark is not part of the text.
    let content = content.strip_prefix(b"\xef\xbb\xbf").unwrap_or(content);
    let in_path = relative.to_string_lossy();
    let missing = |term: &Regex| !term.is_match(content) && !term.is_match(in_path.as_bytes());
    if query.terms.iter().any(missing) || query.excluded.iter().any(|r| r.is_match(content)) {
        return None;
    }
    // The editor opens only UTF-8.
    let text = std::str::from_utf8(content).ok()?;

    let lines = matching_lines(text, &query.terms);
    // Only the lines with the most of the words: with `the budget`, not
    // every line that has `the`.
    let best = lines.iter().map(Line::word_count).max().unwrap_or(0);
    let lines: Vec<Line> = lines
        .into_iter()
        .filter(|l| l.word_count() == best)
        .collect();

    let heading = is_markdown(path) && lines.iter().any(|l| is_heading(&text[l.range.clone()]));
    Some(FileMatch {
        path: path.to_path_buf(),
        score: score(relative, query, best, heading, lines.len()),
        line_count: lines.len(),
        lines: lines
            .iter()
            .take(MAX_LINES)
            .map(|line| line.to_match(text, LEAD))
            .collect(),
    })
}

/// Every match of the query's only word, at most `max`. `None` without any.
pub(crate) fn every_match(
    path: &Path,
    content: &[u8],
    query: &Query,
    max: usize,
) -> Option<FileMatches> {
    let content = content.strip_prefix(b"\xef\xbb\xbf").unwrap_or(content);
    let [term] = query.terms.as_slice() else {
        return None;
    };
    if !term.is_match(content) || query.excluded.iter().any(|r| r.is_match(content)) {
        return None;
    }
    let text = std::str::from_utf8(content).ok()?;
    let mut matches: Vec<Match> = Vec::new();
    let (mut number, mut counted, mut line) = (0, 0, 0..0);
    for hit in term.find_iter(content).take(max).map(|m| m.range()) {
        if matches.is_empty() || hit.start >= line.end {
            number += memchr::memchr_iter(b'\n', &content[counted..hit.start]).count();
            counted = hit.start;
            line = line_around(content, hit.start);
        }
        let found = Line {
            number,
            range: line.clone(),
            hits: vec![hit.clone()],
            words: 1,
        };
        matches.push(Match {
            range: hit,
            line: found.to_match(text, SHORT_LEAD),
        });
    }
    Some(FileMatches {
        path: path.to_path_buf(),
        matches,
        fingerprint: fingerprint(content),
    })
}

/// The line that `at` is in, without its line break.
fn line_around(text: &[u8], at: usize) -> Range<usize> {
    let start = memchr::memrchr(b'\n', &text[..at]).map_or(0, |i| i + 1);
    let end = memchr::memchr(b'\n', &text[at..]).map_or(text.len(), |i| at + i);
    start..end
}

/// File name first, then headings, then lines with all the words, then the
/// number of lines.
fn score(relative: &Path, query: &Query, best: u32, heading: bool, lines: usize) -> f32 {
    let total = query.terms.len() as f32;
    let stem = relative.file_stem().unwrap_or_default().to_string_lossy();
    let share = |text: &str| {
        let found = |t: &&Regex| t.is_match(text.as_bytes());
        query.terms.iter().filter(found).count() as f32 / total
    };
    let folder = relative
        .parent()
        .map_or(0., |p| share(&p.to_string_lossy()));
    let whole_name = query.terms.iter().any(|t| {
        t.find(stem.as_bytes())
            .is_some_and(|m| m.len() == stem.len())
    });
    let line_share = best as f32 / total;
    100. * share(&stem)
        + if whole_name { 50. } else { 0. }
        + if heading { 40. * line_share } else { 0. }
        + 20. * line_share
        + 5. * folder
        + (1. + lines as f32).ln()
}

fn is_heading(line: &str) -> bool {
    let rest = line.trim_start_matches('#');
    (1..=6).contains(&(line.len() - rest.len())) && rest.starts_with([' ', '\t'])
}

/// A line with matches, in byte offsets of the text.
struct Line {
    number: usize,
    /// Without its line break.
    range: Range<usize>,
    /// In order; may overlap.
    hits: Vec<Range<usize>>,
    /// One bit per word found (words past the 64th share the last).
    words: u64,
}

fn matching_lines(text: &str, terms: &[Regex]) -> Vec<Line> {
    let bytes = text.as_bytes();
    let mut hits: Vec<(Range<usize>, usize)> = Vec::new();
    // The words with more matches than read, and where the last one is.
    let mut cut: Vec<(usize, usize)> = Vec::new();
    for (ix, term) in terms.iter().enumerate() {
        let before = hits.len();
        let found = term.find_iter(bytes).take(MAX_HITS);
        hits.extend(found.map(|m| (m.range(), ix.min(63))));
        if hits.len() - before == MAX_HITS {
            cut.push((ix, hits[hits.len() - 1].0.end));
        }
    }
    hits.sort_unstable_by_key(|(range, _)| (range.start, range.end));

    let mut lines: Vec<Line> = Vec::new();
    // Line breaks are counted from one match to the next.
    let (mut number, mut counted) = (0, 0);
    for (hit, word) in hits {
        if lines.last().is_none_or(|line| hit.start >= line.range.end) {
            number += memchr::memchr_iter(b'\n', &bytes[counted..hit.start]).count();
            counted = hit.start;
            lines.push(Line {
                number,
                range: line_around(bytes, hit.start),
                hits: Vec::new(),
                words: 0,
            });
        }
        let line = lines.last_mut().unwrap();
        line.hits.push(hit);
        line.words |= 1 << word;
    }
    // Further on, those words are looked for only next to the others.
    for (ix, end) in cut {
        let from = lines.partition_point(|line| line.range.end <= end);
        for line in &mut lines[from..] {
            let start = line.range.start.max(end);
            let found = terms[ix].find_iter(&bytes[start..line.range.end]);
            let before = line.hits.len();
            line.hits
                .extend(found.map(|m| start + m.start()..start + m.end()));
            if line.hits.len() > before {
                line.words |= 1 << ix.min(63);
                line.hits.sort_unstable_by_key(|hit| (hit.start, hit.end));
            }
        }
    }
    lines
}

impl Line {
    fn word_count(&self) -> u32 {
        self.words.count_ones()
    }

    fn to_match(&self, text: &str, (far, before): (usize, usize)) -> LineMatch {
        let first = self.hits[0].clone();
        let line = &text[self.range.clone()];
        let indent = line.len() - line.trim_start().len();
        // The match may be in the indent itself, e.g. a no-break space.
        let mut start = (self.range.start + indent).min(first.start);
        let mut end = self.range.start + line.trim_end().len().max(first.end - self.range.start);
        if first.end > start + far {
            start = text.ceil_char_boundary(start.max(first.start.saturating_sub(before)));
        }
        if end > start + EXCERPT {
            end = text.floor_char_boundary(start + EXCERPT);
        }
        let cut = start > self.range.start + indent;
        let mut excerpt = String::with_capacity(end - start + 3);
        if cut {
            excerpt.push('…');
        }
        let shift = excerpt.len();
        excerpt.push_str(&text[start..end]);

        let mut highlights: Vec<Range<usize>> = Vec::new();
        for hit in self.hits.iter().filter(|h| h.start < end) {
            let range = hit.start - start + shift..hit.end.min(end) - start + shift;
            match highlights.last_mut() {
                Some(last) if range.start <= last.end => last.end = last.end.max(range.end),
                _ => highlights.push(range),
            }
        }
        LineMatch {
            line: self.number,
            range: first.start - self.range.start..first.end - self.range.start,
            excerpt,
            highlights,
        }
    }
}
