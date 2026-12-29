//! A file's changes, line by line, from what `git diff` prints.

use std::{
    ops::Range,
    time::{Duration, Instant},
};

use similar::{ChangeTag, TextDiff};

/// More are not shown.
const MAX_LINES: usize = 50_000;
/// Nor the rest of a longer line (a file made by a program).
const MAX_CHARS: usize = 5_000;
/// Longer lines, in bytes, are not compared word by word.
const MAX_COMPARED: usize = 4_000;
/// Nor any line after this time, for all the files of a commit: long lines
/// can take a minute.
const COMPARING: Duration = Duration::from_millis(500);
/// Lines with less in common than this are just another text.
const ALIKE: f32 = 0.4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tag {
    Same,
    Added,
    Removed,
    /// Between two places of the file.
    Gap,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    pub tag: Tag,
    /// Its number before and after, from 1.
    pub old: Option<usize>,
    pub new: Option<usize>,
    pub text: String,
    /// The words that changed in it.
    pub words: Vec<Range<usize>>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Patch {
    pub lines: Vec<Line>,
    pub added: usize,
    pub removed: usize,
    /// Why there is no line, or not all of them.
    pub note: Option<&'static str>,
}

impl Patch {
    pub fn note(note: &'static str) -> Self {
        Self {
            note: Some(note),
            ..Self::default()
        }
    }

    /// A new file: every line is added.
    pub fn new_file(text: &str) -> Self {
        let mut patch = Self::default();
        for (ix, line) in text.lines().enumerate() {
            patch.push(Tag::Added, None, Some(ix + 1), line);
        }
        patch.finish("An empty file")
    }

    /// Reads the output of `git diff` for one file.
    pub fn parse(output: &str) -> Self {
        // The same header twice: a file that became a link, or the other way.
        let last = Self::split(output, |last, header| last == Some(header)).pop();
        last.unwrap_or_else(|| Self::note("No changed lines"))
    }

    /// Reads the patches of several files. `parts`: how many each file has,
    /// in order. `None` if they are not as many: better none than those of
    /// another file.
    pub fn parse_files(output: &str, parts: &[usize]) -> Option<Vec<Self>> {
        let mut expected = parts.iter();
        let (mut left, mut extra) = (0, false);
        let patches = Self::split(output, |_, _| {
            let same_file = left > 0;
            if !same_file {
                left = *expected.next().unwrap_or(&0);
                extra |= left == 0;
            }
            left = left.saturating_sub(1);
            same_file
        });
        (!extra && left == 0 && patches.len() == parts.len()).then_some(patches)
    }

    /// `same_file`: whether a header, after the last one, is of the same file.
    fn split<'a>(
        output: &'a str,
        mut same_file: impl FnMut(Option<&'a str>, &'a str) -> bool,
    ) -> Vec<Self> {
        let mut to_compare = COMPARING;
        let mut patches = Vec::new();
        let mut patch = Self::default();
        let mut header = None;
        // The next line's numbers, and how many lines the hunk still has.
        let (mut old, mut new) = (0, 0);
        let (mut old_left, mut new_left) = (0, 0);
        let mut binary = false;
        for line in output.split_terminator('\n') {
            if old_left == 0 && new_left == 0 {
                if line.starts_with("diff --git ") {
                    let last = header.replace(line);
                    if !same_file(last, line) {
                        if last.is_some() {
                            let patch = std::mem::take(&mut patch);
                            patches.push(patch.end(binary, &mut to_compare));
                        }
                        binary = false;
                    }
                    continue;
                }
                if let Some(hunk) = hunk(line) {
                    ((old, old_left), (new, new_left)) = hunk;
                    if !patch.lines.is_empty() || new > 1 {
                        patch.push(Tag::Gap, None, None, "");
                    }
                }
                binary |= line.starts_with("Binary files ");
                continue;
            }
            let text = line.get(1..).unwrap_or_default();
            let text = text.strip_suffix('\r').unwrap_or(text);
            let tag = match line.as_bytes().first() {
                Some(b'+') => Tag::Added,
                Some(b'-') => Tag::Removed,
                Some(b'\\') => continue, // "No newline at end of file"
                _ => Tag::Same,
            };
            let (in_old, in_new) = (tag != Tag::Added, tag != Tag::Removed);
            patch.push(tag, in_old.then_some(old), in_new.then_some(new), text);
            if in_old {
                (old, old_left) = (old + 1, old_left.saturating_sub(1));
            }
            if in_new {
                (new, new_left) = (new + 1, new_left.saturating_sub(1));
            }
        }
        if header.is_some() || !patch.lines.is_empty() || binary {
            patches.push(patch.end(binary, &mut to_compare));
        }
        patches
    }

    fn end(mut self, binary: bool, to_compare: &mut Duration) -> Self {
        self.compare_words(to_compare);
        self.finish(match binary {
            true => "Not a text file",
            false => "No changed lines",
        })
    }

    /// The line of the new text to go to, from 1.
    pub fn first_change(&self) -> usize {
        let mut lines = self.lines.iter();
        // Where lines are only removed: the next one.
        let changed = lines.position(|l| matches!(l.tag, Tag::Added | Tag::Removed));
        let after = &self.lines[changed.unwrap_or(0)..];
        after.iter().find_map(|line| line.new).unwrap_or(1)
    }

    fn finish(mut self, empty: &'static str) -> Self {
        if self.lines.is_empty() {
            self.note = Some(empty);
        }
        self
    }

    fn push(&mut self, tag: Tag, old: Option<usize>, new: Option<usize>, text: &str) {
        self.added += usize::from(tag == Tag::Added);
        self.removed += usize::from(tag == Tag::Removed);
        if self.lines.len() >= MAX_LINES {
            self.note = Some("Only the first 50,000 lines are shown");
            return;
        }
        let mut shown = text.replace('\t', "    ");
        if let Some((end, _)) = shown.char_indices().nth(MAX_CHARS) {
            shown.truncate(end);
            shown.push('…');
        }
        self.lines.push(Line {
            tag,
            old,
            new,
            text: shown,
            words: Vec::new(),
        });
    }

    /// Lines removed, then as many added: each is the new text of the other.
    fn compare_words(&mut self, left: &mut Duration) {
        let mut ix = 0;
        while ix < self.lines.len() {
            let run = |from: usize, tag| {
                let lines = self.lines[from..].iter();
                lines.take_while(|line| line.tag == tag).count()
            };
            let removed = run(ix, Tag::Removed);
            let added = run(ix + removed, Tag::Added);
            if removed == added {
                for old in ix..ix + removed {
                    if left.is_zero() {
                        return;
                    }
                    let start = Instant::now();
                    let new = old + removed;
                    let (a, b) = words(&self.lines[old].text, &self.lines[new].text, *left);
                    *left = left.saturating_sub(start.elapsed());
                    self.lines[old].words = a;
                    self.lines[new].words = b;
                }
            }
            ix += (removed + added).max(1);
        }
    }
}

/// The parts of each line that are not in the other; none if they have
/// little in common, or if it takes longer than `most`.
fn words(old: &str, new: &str, most: Duration) -> (Vec<Range<usize>>, Vec<Range<usize>>) {
    let mut found = (Vec::new(), Vec::new());
    if old.len().max(new.len()) > MAX_COMPARED {
        return found;
    }
    let diff = TextDiff::configure().timeout(most).diff_words(old, new);
    if diff.ratio() < ALIKE {
        return found;
    }
    let (mut a, mut b) = (0, 0);
    for change in diff.iter_all_changes() {
        let len = change.value().len();
        match change.tag() {
            ChangeTag::Equal => (a, b) = (a + len, b + len),
            ChangeTag::Delete => add(&mut found.0, &mut a, len),
            ChangeTag::Insert => add(&mut found.1, &mut b, len),
        }
    }
    found
}

fn add(ranges: &mut Vec<Range<usize>>, at: &mut usize, len: usize) {
    let range = *at..*at + len;
    *at = range.end;
    match ranges.last_mut() {
        Some(last) if last.end == range.start => last.end = range.end,
        _ => ranges.push(range),
    }
}

/// The first line and the count of lines, before and after, of
/// `@@ -1,3 +1,4 @@`.
fn hunk(line: &str) -> Option<((usize, usize), (usize, usize))> {
    let (old, rest) = line.strip_prefix("@@ -")?.split_once(" +")?;
    let (new, _) = rest.split_once(" @@")?;
    let numbers = |part: &str| {
        let (start, count) = part.split_once(',').unwrap_or((part, "1"));
        Some((start.parse().ok()?, count.parse().ok()?))
    };
    Some((numbers(old)?, numbers(new)?))
}

#[cfg(test)]
mod tests {
    use super::{Patch, Tag};

    #[test]
    fn numbers_and_words() {
        let patch = Patch::parse(
            "diff --git a/a.md b/a.md\n--- a/a.md\n+++ b/a.md\n\
             @@ -1,3 +1,3 @@\n one\n-the old text\r\n+the new text\r\n three\n\
             @@ -10 +10,2 @@ title\n--- gone\n+++ here\n+more\n\\ No newline at end of file\n",
        );
        let lines = patch.lines.iter();
        let lines: Vec<_> = lines.map(|l| (l.tag, l.old, l.new, &*l.text)).collect();
        assert_eq!(
            lines,
            [
                (Tag::Same, Some(1), Some(1), "one"),
                (Tag::Removed, Some(2), None, "the old text"),
                (Tag::Added, None, Some(2), "the new text"),
                (Tag::Same, Some(3), Some(3), "three"),
                (Tag::Gap, None, None, ""),
                (Tag::Removed, Some(10), None, "-- gone"),
                (Tag::Added, None, Some(10), "++ here"),
                (Tag::Added, None, Some(11), "more"),
            ]
        );
        assert_eq!((patch.added, patch.removed), (3, 2));
        for line in &patch.lines[1..3] {
            assert_eq!(line.words.first(), Some(&(4..7)));
            assert_eq!(line.words.len(), 1);
        }
        assert!(patch.lines[5].words.is_empty(), "not as many added");
    }

    #[test]
    fn nothing_to_show() {
        assert_eq!(Patch::parse("").note, Some("No changed lines"));
        let binary = "diff --git a/a b/a\nBinary files a/a and b/a differ\n";
        assert_eq!(Patch::parse(binary).note, Some("Not a text file"));
        assert_eq!(Patch::new_file("a\nb\n").added, 2);
    }

    #[test]
    fn a_long_line_is_cut() {
        let patch = Patch::new_file(&"é".repeat(6_000));
        assert_eq!(patch.lines[0].text.chars().count(), 5_001);
    }
}
