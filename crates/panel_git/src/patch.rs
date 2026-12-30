//! A file's changes, line by line, from what `git diff` prints.

use std::fmt::Write as _;
use std::path::Path;

use gpui_kit::component::diff::{DiffFile, DiffLinePosition, DiffSide};

use shared::FileKind;

use crate::git::Kind;

/// More are not shown.
const MAX_LINES: usize = 50_000;
/// Nor the rest of a longer line (a file made by a program).
const MAX_CHARS: usize = 5_000;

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
    pub end: LineEnd,
}

/// How a line ends: a change can be of nothing else.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineEnd {
    Lf,
    Crlf,
    /// The last one of a file.
    None,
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
        for (ix, line) in text.split_terminator('\n').enumerate() {
            patch.push(Tag::Added, None, Some(ix + 1), line);
        }
        if !text.ends_with('\n') {
            patch.without_line_break();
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
        let mut patches = Vec::new();
        let mut patch = Self::default();
        let mut header = None;
        // The next line's numbers, and how many lines the hunk still has.
        let (mut old, mut new) = (0, 0);
        let (mut old_left, mut new_left) = (0, 0);
        let mut binary = false;
        for line in output.split_terminator('\n') {
            // "No newline at end of file"
            if line.starts_with("\\ ") {
                patch.without_line_break();
                continue;
            }
            if old_left == 0 && new_left == 0 {
                if line.starts_with("diff --git ") {
                    let last = header.replace(line);
                    if !same_file(last, line) {
                        if last.is_some() {
                            let patch = std::mem::take(&mut patch);
                            patches.push(patch.end(binary));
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
            let tag = match line.as_bytes().first() {
                Some(b'+') => Tag::Added,
                Some(b'-') => Tag::Removed,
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
            patches.push(patch.end(binary));
        }
        patches
    }

    fn end(self, binary: bool) -> Self {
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

    /// The line of the new text to go to for one of either, from 1: for a
    /// line removed, the next one.
    pub fn line_to_open(&self, line: &DiffLinePosition) -> Option<usize> {
        if line.side() == DiffSide::Modified {
            return Some(line.line());
        }
        let mut lines = self.lines.iter();
        let clicked = lines.find(|l| l.old == Some(line.line()))?;
        let next = clicked.new.or_else(|| lines.find_map(|l| l.new));
        // Removed at the end: the last one.
        next.or_else(|| self.lines.iter().rev().find_map(|l| l.new))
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
        let (text, end) = match text.strip_suffix('\r') {
            Some(text) => (text, LineEnd::Crlf),
            None => (text, LineEnd::Lf),
        };
        let mut shown = text.to_string();
        if let Some((end, _)) = shown.char_indices().nth(MAX_CHARS) {
            shown.truncate(end);
            shown.push('…');
        }
        self.lines.push(Line {
            tag,
            old,
            new,
            text: shown,
            end,
        });
    }

    /// The last line read has none.
    fn without_line_break(&mut self) {
        // It may be one of those not kept.
        if self.lines.len() < MAX_LINES
            && let Some(line) = self.lines.last_mut()
        {
            line.end = LineEnd::None;
        }
    }

    /// `kind`, unless the lines tell otherwise: the file may have changed
    /// since (a new one committed, a deleted one back).
    pub fn kind(&self, kind: Kind) -> Kind {
        let other_side = match kind {
            Kind::New | Kind::Added => self.lines.iter().any(|line| line.old.is_some()),
            Kind::Deleted => self.lines.iter().any(|line| line.new.is_some()),
            Kind::Modified | Kind::Renamed | Kind::Conflict => false,
        };
        if other_side { Kind::Modified } else { kind }
    }

    /// For the kit's view: a patch written again, clean. What git prints can
    /// have names that are no text, or notes, which the kit refuses.
    pub fn files(&self, kind: Kind, path: &str, old: Option<&str>) -> Vec<DiffFile> {
        let (before, after) = (quoted("a/", old.unwrap_or(path)), quoted("b/", path));
        let mut header = format!("diff --git {before} {after}\n");
        let (mut from, mut to) = (&*before, &*after);
        match self.kind(kind) {
            Kind::New | Kind::Added => {
                header += "new file mode 100644\n";
                from = "/dev/null";
            }
            Kind::Deleted => {
                header += "deleted file mode 100644\n";
                to = "/dev/null";
            }
            Kind::Renamed => {
                let (old, new) = (quoted("", old.unwrap_or(path)), quoted("", path));
                _ = write!(header, "rename from {old}\nrename to {new}\n");
            }
            Kind::Modified | Kind::Conflict => {}
        }
        let mut text = header.clone();
        if !self.lines.is_empty() {
            _ = write!(text, "--- {from}\n+++ {to}\n");
        }
        for lines in self.lines.split(|line| line.tag == Tag::Gap) {
            let first = |number: fn(&Line) -> Option<usize>| {
                let count = lines.iter().filter_map(number).count();
                (lines.iter().find_map(number), count)
            };
            let ((old, removed), (new, added)) = (first(|l| l.old), first(|l| l.new));
            if lines.is_empty() {
                continue;
            }
            // Without lines on a side, git names the one before.
            let start = |first: Option<usize>, other: Option<usize>| match first {
                Some(first) => first,
                None => other.map_or(0, |other| other.saturating_sub(1)),
            };
            let (old, new) = (start(old, new), start(new, old));
            _ = writeln!(text, "@@ -{old},{removed} +{new},{added} @@");
            for line in lines {
                let end = match line.end {
                    LineEnd::Lf => "\n",
                    LineEnd::Crlf => "\r\n",
                    LineEnd::None => "\n\\ No newline at end of file\n",
                };
                _ = write!(text, "{}{}{end}", sign(line.tag), line.text);
            }
        }
        let files = DiffFile::parse(&text).unwrap_or_else(|_| {
            // Never seen: at least its name.
            DiffFile::parse(&header).unwrap_or_default()
        });
        // The kit knows `.md` only.
        match FileKind::from_path(Path::new(path)) {
            FileKind::Markdown => {
                let files = files.into_iter();
                files.map(|file| file.with_language("markdown")).collect()
            }
            _ => files,
        }
    }
}

pub(crate) fn sign(tag: Tag) -> &'static str {
    match tag {
        Tag::Added => "+",
        Tag::Removed => "-",
        Tag::Same | Tag::Gap => " ",
    }
}

/// A name as git quotes them.
fn quoted(side: &str, name: &str) -> String {
    let mut out = format!("\"{side}");
    for c in name.chars() {
        match c {
            '"' | '\\' => out.extend(['\\', c]),
            c if c.is_ascii_control() => _ = write!(out, "\\{:03o}", c as u32),
            c => out.push(c),
        }
    }
    out.push('"');
    out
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
    use super::{Kind, LineEnd, Patch, Tag};

    #[test]
    fn numbers() {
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
    }

    #[test]
    fn nothing_to_show() {
        assert_eq!(Patch::parse("").note, Some("No changed lines"));
        let binary = "diff --git a/a b/a\nBinary files a/a and b/a differ\n";
        assert_eq!(Patch::parse(binary).note, Some("Not a text file"));
        assert_eq!(Patch::new_file("a\nb\n").added, 2);
    }

    /// The kit reads what is written for it, whatever the name and the lines.
    #[test]
    fn for_the_kit() {
        let patch = Patch::parse(
            "diff --git a/x b/x\n--- a/x\n+++ b/x\n@@ -1,2 +1 @@\n one\n-two\n\
             @@ -9,0 +9,2 @@\n+a\n+\n@@ -20,2 +21,0 @@\n-\tb\n-c\n",
        );
        for (kind, path, old) in [
            (Kind::Modified, "a \"b\"\\\n\u{fffd}é.md", None),
            (Kind::Conflict, "a", None),
            (Kind::Renamed, "new name", Some("old name")),
        ] {
            let files = patch.files(kind, path, old);
            assert_eq!(files.len(), 1, "{path}");
            assert_eq!(files[0].path(), path);
            assert_eq!(files[0].original_path().unwrap(), old.unwrap_or(path));
            assert_eq!((files[0].additions(), files[0].deletions()), (2, 3));
        }
        // A file that became a link: removed, then added.
        let both = "diff --git a/x b/x\n--- a/x\n+++ /dev/null\n@@ -1 +0,0 @@\n-x\n\
                    diff --git a/x b/x\n--- /dev/null\n+++ b/x\n@@ -0,0 +1 @@\n+y\n";
        let files = Patch::parse(both).files(Kind::Modified, "x", None);
        assert_eq!(files.len(), 1);
        assert_eq!((files[0].additions(), files[0].deletions()), (1, 1));
        let new = Patch::new_file("a\n\nb").files(Kind::New, "x", None);
        assert_eq!((new.len(), new[0].additions()), (1, 3));
        let none = Patch::note("Not a text file").files(Kind::Deleted, "x", None);
        assert_eq!((none.len(), none[0].additions()), (1, 0));
    }

    /// Its diff stays open while it is committed, then changed.
    #[test]
    fn a_file_of_another_kind_since() {
        let git = "diff --git a/x b/x\n--- a/x\n+++ b/x\n@@ -1 +1 @@\n-a\n+b\n";
        for kind in [Kind::New, Kind::Added, Kind::Deleted] {
            let files = Patch::parse(git).files(kind, "x", None);
            assert_eq!((files[0].additions(), files[0].deletions()), (1, 1));
        }
    }

    /// Only the line endings changed: the kit says so, if it has them.
    #[test]
    fn line_endings() {
        let git = "diff --git a/x b/x\n--- a/x\n+++ b/x\n@@ -1,2 +1,2 @@\n-a\r\n-b\n\\ No newline at end of file\n+a\n+b\n";
        let patch = Patch::parse(git);
        let ends: Vec<_> = patch.lines.iter().map(|l| (&*l.text, l.end)).collect();
        let (lf, crlf, none) = (LineEnd::Lf, LineEnd::Crlf, LineEnd::None);
        assert_eq!(ends, [("a", crlf), ("b", none), ("a", lf), ("b", lf)]);
        let files = patch.files(Kind::Modified, "x", None);
        assert_eq!((files[0].additions(), files[0].deletions()), (2, 2));
        assert_eq!(Patch::new_file("a\r\nb").lines[1].end, none);
        let new = Patch::new_file("a\r\nb").files(Kind::New, "x", None);
        assert_eq!(new[0].additions(), 2);
    }

    #[test]
    fn markdown_by_another_name() {
        let language = |path| Patch::new_file("a").files(Kind::New, path, None)[0].language();
        assert_eq!(language("a.markdown"), language("a.mkd"));
        assert_eq!(language("a.mdown"), "markdown");
        assert_ne!(language("a.txt"), "markdown");
    }

    #[test]
    fn a_line_to_open() {
        use gpui_kit::component::diff::{DiffLinePosition, DiffSide};
        let patch = Patch::parse(
            "diff --git a/x b/x\n--- a/x\n+++ b/x\n@@ -4,5 +5,3 @@\n a\n-b\n+B\n c\n-d\n-e\n",
        );
        let open = |side, line| patch.line_to_open(&DiffLinePosition::new("x", side, line));
        let old = (4..=9).map(|line| open(DiffSide::Original, line));
        let expected = [Some(5), Some(6), Some(7), Some(7), Some(7), None];
        assert_eq!(old.collect::<Vec<_>>(), expected);
        assert_eq!(open(DiffSide::Modified, 6), Some(6));
    }

    #[test]
    fn a_long_line_is_cut() {
        let patch = Patch::new_file(&"é".repeat(6_000));
        assert_eq!(patch.lines[0].text.chars().count(), 5_001);
    }
}
