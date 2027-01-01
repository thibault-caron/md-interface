//! Text search in a folder. No index: each search reads the files, on a few
//! threads, so nothing is kept in memory or updated between searches.
//! Skips what `.gitignore` lists, hidden files and binary files.

mod file;
mod front;
mod query;
mod replace;

use std::{
    cmp::Ordering::Equal,
    collections::HashMap,
    fs::File,
    io::{self, Read as _},
    ops::Range,
    path::{Path, PathBuf},
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

use ignore::{WalkBuilder, WalkState};

pub use front::front_values;
pub use query::Query;
pub use replace::{FileMatches, MAX_MATCHES, Match, Matches, find, fingerprint, replace};

/// Files kept, the best ones.
pub const MAX_FILES: usize = 200;
/// Lines kept per file, the first ones.
pub const MAX_LINES: usize = 20;
/// More threads than this gain little: reading files is the limit.
const MAX_THREADS: usize = 6;
/// Larger files are skipped (logs, data dumps).
const MAX_FILE_SIZE: u64 = 64 << 20;
/// Bytes looked at to tell a binary file, before reading the rest.
const SNIFF: u64 = 8 << 10;
/// Skipped even without a `.gitignore`, as in the file tree.
const IGNORED: &[&str] = &["target", "node_modules"];

#[derive(Debug, Default)]
pub struct Results {
    /// Best first, at most [`MAX_FILES`].
    pub files: Vec<FileMatch>,
    /// Every file that matches, also those not kept.
    pub file_count: usize,
}

#[derive(Debug)]
pub struct FileMatch {
    pub path: PathBuf,
    /// At most [`MAX_LINES`]; empty when only the file's name matches.
    pub lines: Vec<LineMatch>,
    /// Every line with the most of the words, also those not kept (up to
    /// 10,000 matches of a word).
    pub line_count: usize,
    pub(crate) score: f32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineMatch {
    /// From 0.
    pub line: usize,
    /// The first match, in bytes from the start of the line.
    pub range: Range<usize>,
    /// The line, cut around the first match when long.
    pub excerpt: String,
    /// The matches in `excerpt`, in bytes: in order, not overlapping.
    pub highlights: Vec<Range<usize>>,
}

/// `root` or a folder above holds a git repository.
fn in_repository(root: &Path) -> bool {
    let root = std::path::absolute(root).unwrap_or(root.to_path_buf());
    root.ancestors().any(|dir| dir.join(".git").exists())
}

/// Searches the files under `root`. `open`: texts to search instead of
/// the files on disk. Blocks: call it off the UI thread. Once `cancelled`
/// is set, returns soon, with results to throw away.
pub fn search(
    root: &Path,
    query: &Query,
    open: &HashMap<PathBuf, String>,
    cancelled: &AtomicBool,
) -> Results {
    if query.is_empty() {
        return Results::default();
    }
    let results = Mutex::new(Results::default());
    walk(root, query, open, cancelled, |path, relative, content| {
        if let Some(found) = file::search(path, relative, content, query) {
            let mut results = results.lock().unwrap();
            results.file_count += 1;
            results.files.push(found);
            // Bounds the memory when nearly every file matches.
            if results.files.len() >= 4 * MAX_FILES {
                keep_best(&mut results.files);
            }
        }
        true
    });
    let mut results = results.into_inner().unwrap();
    keep_best(&mut results.files);
    results
}

/// Which files [`walk`] visits, and how it reads them.
trait Files: Sync {
    /// `relative`: the path in the folder.
    fn allows(&self, relative: &Path) -> bool;
    /// Reads `path` into `buffer`; false for one to skip.
    fn read(&self, path: &Path, buffer: &mut Vec<u8>) -> io::Result<bool>;
}

/// Every text file the path filters allow.
impl Files for Query {
    fn allows(&self, relative: &Path) -> bool {
        file::path_allowed(relative, self)
    }

    fn read(&self, path: &Path, buffer: &mut Vec<u8>) -> io::Result<bool> {
        read_text(path, buffer)
    }
}

/// Calls `visit` with the path, the path in `root` and the content of each
/// of `files`, on several threads, until it returns false.
fn walk(
    root: &Path,
    files: &impl Files,
    open: &HashMap<PathBuf, String>,
    cancelled: &AtomicBool,
    visit: impl Fn(&Path, &Path, &[u8]) -> bool + Sync,
) {
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get().min(MAX_THREADS));
    WalkBuilder::new(root)
        // Also in a folder that is not a git repository.
        .require_git(false)
        // Above it, only those of its repository: `*` in the home folder's
        // must not hide everything.
        .parents(in_repository(root))
        .threads(threads)
        .filter_entry(|e| {
            let dir = e.file_type().is_some_and(|t| t.is_dir());
            !(dir && e.depth() > 0 && IGNORED.iter().any(|name| e.file_name() == *name))
        })
        .build_parallel()
        .run(|| {
            // One buffer per thread, reused for each file.
            let mut buffer = Vec::new();
            let visit = &visit;
            Box::new(move |entry| {
                if cancelled.load(Ordering::Relaxed) {
                    return WalkState::Quit;
                }
                let Ok(entry) = entry else {
                    return WalkState::Continue;
                };
                if !entry.file_type().is_some_and(|t| t.is_file()) {
                    return WalkState::Continue;
                }
                let path = entry.path();
                let relative = path.strip_prefix(root).unwrap_or(path);
                if !files.allows(relative) {
                    return WalkState::Continue;
                }
                let content = match open.get(path) {
                    Some(text) => text.as_bytes(),
                    None => match files.read(path, &mut buffer) {
                        Ok(true) => &buffer,
                        _ => return WalkState::Continue,
                    },
                };
                match visit(path, relative, content) {
                    true => WalkState::Continue,
                    false => WalkState::Quit,
                }
            })
        });
}

fn keep_best(files: &mut Vec<FileMatch>) {
    files.sort_unstable_by(|a, b| {
        let by_score = b.score.partial_cmp(&a.score).unwrap_or(Equal);
        by_score.then_with(|| a.path.cmp(&b.path))
    });
    files.truncate(MAX_FILES);
}

/// Reads `path` into `buffer`; false for a binary or very large file.
fn read_text(path: &Path, buffer: &mut Vec<u8>) -> io::Result<bool> {
    buffer.clear();
    let mut file = File::open(path)?;
    (&mut file).take(SNIFF).read_to_end(buffer)?;
    if memchr::memchr(0, buffer).is_some() {
        return Ok(false);
    }
    if buffer.len() as u64 == SNIFF {
        let len = file.metadata()?.len();
        if len > MAX_FILE_SIZE {
            return Ok(false);
        }
        file.read_to_end(buffer)?;
    }
    Ok(true)
}

#[cfg(test)]
mod tests;
