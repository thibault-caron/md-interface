//! Replacing what a search found: first [`find`], to show every change,
//! then [`replace`] on each file's content, if it is still the same.

use std::{
    collections::HashMap,
    hash::{DefaultHasher, Hasher as _},
    ops::Range,
    path::{Path, PathBuf},
    sync::{Mutex, atomic::AtomicBool},
};

use crate::{LineMatch, Query, file, walk};

/// More matches than this are not listed, so not replaced either.
pub const MAX_MATCHES: usize = 10_000;

const BOM: &[u8] = b"\xef\xbb\xbf";

/// Every match of a [`Query::exact`] in a folder.
#[derive(Debug, Default)]
pub struct Matches {
    /// By path.
    pub files: Vec<FileMatches>,
    /// More than [`MAX_MATCHES`]: `files` is empty.
    pub too_many: bool,
}

#[derive(Debug)]
pub struct FileMatches {
    pub path: PathBuf,
    /// All of them, in order, never empty: one match each.
    pub matches: Vec<Match>,
    /// The [`fingerprint`] of the text searched.
    pub fingerprint: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Match {
    /// In bytes from the start of the text, a byte order mark not counted.
    pub range: Range<usize>,
    pub line: LineMatch,
}

/// Finds every match under `root`, as [`crate::search`] does. Nothing
/// unless the query [is a single word or phrase](Query::is_single).
pub fn find(
    root: &Path,
    query: &Query,
    open: &HashMap<PathBuf, String>,
    cancelled: &AtomicBool,
) -> Matches {
    if !query.is_single() {
        return Matches::default();
    }
    // What was found, how many, and whether that is too many.
    let found = Mutex::new((Vec::new(), 0, false));
    walk(root, query, open, cancelled, |path, _, content| {
        let Some(file) = file::every_match(path, content, query, MAX_MATCHES + 1) else {
            return true;
        };
        let mut found = found.lock().unwrap();
        let (files, count, too_many) = &mut *found;
        *count += file.matches.len();
        *too_many |= *count > MAX_MATCHES;
        match *too_many {
            true => files.clear(),
            false => files.push(file),
        }
        !*too_many
    });
    let (mut files, _, too_many) = found.into_inner().unwrap();
    files.sort_unstable_by(|a, b| a.path.cmp(&b.path));
    Matches { files, too_many }
}

/// Tells whether a text is still the one searched. A byte order mark does
/// not count.
pub fn fingerprint(content: &[u8]) -> u64 {
    let mut hasher = DefaultHasher::new();
    hasher.write(content.strip_prefix(BOM).unwrap_or(content));
    hasher.finish()
}

/// `content` with each of `ranges` (in order, from [`Match::range`])
/// replaced by `with`; every other byte stays. `None` if it is not the text
/// searched any more.
pub fn replace(
    content: &[u8],
    searched: u64,
    ranges: &[Range<usize>],
    with: &str,
) -> Option<Vec<u8>> {
    if fingerprint(content) != searched {
        return None;
    }
    let text = content.strip_prefix(BOM).unwrap_or(content);
    let mut out = Vec::with_capacity(content.len() + ranges.len() * with.len());
    out.extend_from_slice(&content[..content.len() - text.len()]);
    let mut done = 0;
    for range in ranges {
        out.extend_from_slice(&text[done..range.start]);
        out.extend_from_slice(with.as_bytes());
        done = range.end;
    }
    out.extend_from_slice(&text[done..]);
    Some(out)
}
