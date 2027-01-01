//! The values the folder's files give to a front matter key, to suggest them.
//! Only the front matter is read of each file, whatever its size.

use std::{
    collections::{BTreeSet, HashMap},
    fs::File,
    hash::Hash,
    io::{self, Read as _},
    path::{Path, PathBuf},
    sync::{Mutex, atomic::AtomicBool},
};

use crate::{Files, file, walk};

/// Read at once: nearly every front matter is shorter.
const CHUNK: u64 = 4 << 10;
/// A longer one is skipped: a `---` that nothing closes, most likely.
const MAX_FRONT: usize = 256 << 10;

/// The start of each Markdown file.
struct FrontMatters;

impl Files for FrontMatters {
    fn allows(&self, relative: &Path) -> bool {
        file::is_markdown(relative)
    }

    fn read(&self, path: &Path, buffer: &mut Vec<u8>) -> io::Result<bool> {
        read_front(path, buffer)
    }
}

/// What `values` finds in the front matters of the Markdown files under
/// `root`, each with the number of files that have it, most used first.
/// `values` gets a text that starts with a front matter, maybe with more
/// after it. `open`: texts to read instead of the files on disk. Blocks: call
/// it off the UI thread. Once `cancelled` is set, returns soon, with results
/// to throw away.
pub fn front_values<T: Ord + Hash + Send>(
    root: &Path,
    open: &HashMap<PathBuf, String>,
    cancelled: &AtomicBool,
    values: impl Fn(&str) -> Vec<T> + Sync,
) -> Vec<(T, usize)> {
    let counts: Mutex<HashMap<T, usize>> = Mutex::default();
    walk(root, &FrontMatters, open, cancelled, |_, _, content| {
        let Ok(text) = std::str::from_utf8(without_mark(content)) else {
            return true;
        };
        // Twice in a file counts once.
        let found: BTreeSet<T> = match text.starts_with("---") {
            true => values(text).into_iter().collect(),
            false => return true,
        };
        if !found.is_empty() {
            let mut counts = counts.lock().unwrap();
            for value in found {
                *counts.entry(value).or_default() += 1;
            }
        }
        true
    });
    let mut counts: Vec<_> = counts.into_inner().unwrap().into_iter().collect();
    counts.sort_unstable_by(|(a, n), (b, m)| m.cmp(n).then_with(|| a.cmp(b)));
    counts
}

fn without_mark(content: &[u8]) -> &[u8] {
    content.strip_prefix(b"\xef\xbb\xbf").unwrap_or(content)
}

/// Reads the YAML front matter of `path` into `buffer`, its closing line
/// included; false if it has none.
fn read_front(path: &Path, buffer: &mut Vec<u8>) -> io::Result<bool> {
    buffer.clear();
    let mut file = File::open(path)?;
    loop {
        let before = buffer.len();
        (&mut file).take(CHUNK).read_to_end(buffer)?;
        if !without_mark(buffer).starts_with(b"---") {
            return Ok(false);
        }
        let ended = buffer.len() == before;
        // From the last line of the part before: it may have been cut.
        let from = buffer[..before].iter().rposition(|&b| b == b'\n');
        if let Some(end) = closing(buffer, from.unwrap_or(0), ended) {
            buffer.truncate(end);
            return Ok(true);
        }
        if ended || buffer.len() > MAX_FRONT {
            return Ok(false);
        }
    }
}

/// Where the first line `---` or `...` after the break at `from` or later
/// ends. `ended`: nothing follows `text`, so its last line is whole.
fn closing(text: &[u8], from: usize, ended: bool) -> Option<usize> {
    for at in memchr::memchr_iter(b'\n', &text[from..]).map(|i| from + i + 1) {
        let rest = &text[at..];
        let end = match memchr::memchr(b'\n', rest) {
            Some(end) => end + 1,
            None if ended => rest.len(),
            None => return None,
        };
        if matches!(rest[..end].trim_ascii_end(), b"---" | b"...") {
            return Some(at + end);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::Folder;

    /// The words of the second line.
    fn words(text: &str) -> Vec<String> {
        assert!(text.len() < 20_000, "only the front matter");
        let line = text.lines().nth(1).unwrap();
        line.split(' ').map(str::to_string).collect()
    }

    fn found(folder: &Folder, open: &HashMap<PathBuf, String>) -> Vec<(String, usize)> {
        front_values(&folder.0, open, &AtomicBool::new(false), words)
    }

    fn counted(expected: &[(&str, usize)]) -> Vec<(String, usize)> {
        expected.iter().map(|(v, n)| (v.to_string(), *n)).collect()
    }

    #[test]
    fn counts_files() {
        let long = format!("---\nb\n---\n{}", "text\n".repeat(50_000));
        let folder = Folder::new(&[
            ("1.md", "---\nb a b\n---\n"),
            ("in/2.MD", "\u{feff}---\r\nb c\r\n---\r\ntext"),
            ("3.md", "---\nc\n..."),
            ("long.md", &long),
            ("not.txt", "---\nx\n---\n"),
            ("none.md", "x\n---\nx\n---\n"),
            ("unclosed.md", "---\nx\n"),
            (".gitignore", "hidden.md"),
            ("hidden.md", "---\nx\n---\n"),
        ]);
        let expected = counted(&[("b", 3), ("c", 2), ("a", 1)]);
        assert_eq!(found(&folder, &HashMap::new()), expected);
        let open = HashMap::from([(folder.0.join("1.md"), "---\nc\n---\n".to_string())]);
        assert_eq!(found(&folder, &open), counted(&[("c", 3), ("b", 2)]));
    }

    /// Its closing line anywhere, also across two reads.
    #[test]
    fn of_any_length() {
        for len in (CHUNK as usize - 12..CHUNK as usize + 4).chain([10_000]) {
            let text = format!("---\na\n{}\n---\nafter\n", "x".repeat(len));
            let folder = Folder::new(&[("a.md", &text)]);
            assert_eq!(
                found(&folder, &HashMap::new()),
                counted(&[("a", 1)]),
                "{len}"
            );
        }
    }
}
