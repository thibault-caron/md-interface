//! Editing by what is drawn (Visual mode), where markup is hidden: which
//! source bytes `Backspace` deletes, what `Enter` writes. Pure functions on
//! the parse and the text; the editor applies them.

use std::ops::Range;

use crate::{
    Parsed, Side, TextSource,
    lines::{line_end, line_start},
    model::{Block, BlockKind, Mark, MarkKind},
    reveal::tag_name,
    selection::{TextPos, selected_range},
};

/// Longest start of a line looked at for markers (`> `, `- `).
const MAX_PREFIX: usize = 400;

/// What a key does in the drawn text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DrawnEdit {
    /// What it does in the source.
    AsSource,
    Nothing,
    /// Puts the text in place of these bytes, the cursor after it.
    Replace(Range<usize>, String),
    /// The same, and deletes these bytes further on: what closes a heading.
    ReplaceAndCut(Range<usize>, String, Range<usize>),
    /// `Enter` in a table: the cursor goes a row down.
    RowDown,
}

/// What the cursor is at when no text is drawn there.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Undrawn {
    /// The cursor is in or next to a text.
    #[default]
    None,
    /// After the text of a block: this many empty lines further (in code),
    /// then after this many spaces.
    Spaces {
        block: usize,
        lines: usize,
        count: usize,
    },
    /// On an empty line below this block (`None`: above the first one).
    Line { below: Option<usize> },
}

/// A blank line between two blocks.
struct GapLine {
    range: Range<usize>,
    /// Has a row of its own. Not the first one after a text: it is what
    /// keeps the texts apart.
    drawn: bool,
}

/// Lines looked at between two blocks.
const MAX_GAP: usize = 1000;

/// Only spaces, line breaks and quote markers.
fn is_blank(text: &str) -> bool {
    text.chars().all(|c| c.is_whitespace() || c == '>')
}

/// `heading` is written with a line under it, not with `#`s.
fn is_underlined(heading: &str) -> bool {
    heading.contains('\n') && !heading.trim_start().starts_with('#')
}

/// `ranges` in order, those that overlap as one.
fn merged(mut ranges: Vec<Range<usize>>) -> Vec<Range<usize>> {
    ranges.sort_by_key(|r| (r.start, r.end));
    ranges.dedup_by(|next, last| {
        let overlap = next.start < last.end;
        if overlap {
            last.end = last.end.max(next.end);
        }
        overlap
    });
    ranges
}

/// `text` as written in a table's cell; `escaped`: after a backslash.
fn cell_text(text: &str, mut escaped: bool) -> String {
    let mut out = String::with_capacity(text.len() + 1);
    for c in text.trim_end_matches(['\n', '\r']).chars() {
        match c {
            // As typed if already escaped.
            '|' if !escaped => out.push_str("\\|"),
            '\n' => out.push(' '),
            '\r' => {}
            c => out.push(c),
        }
        escaped = c == '\\' && !escaped;
    }
    out
}

/// Empty, or only quote markers.
fn is_empty_line(source: &(impl TextSource + ?Sized), line: Range<usize>) -> bool {
    line.clone()
        .map_while(|i| source.byte(i))
        .all(|b| b.is_ascii_whitespace() || b == b'>')
}

/// The start of the line byte `at` is in, and its text up to `at`.
fn line_before(source: &(impl TextSource + ?Sized), at: usize) -> Option<(usize, String)> {
    let from = at.saturating_sub(MAX_PREFIX);
    let start = (from..at)
        .rev()
        .find(|&i| source.byte(i) == Some(b'\n'))
        .map_or(0, |i| i + 1);
    // A longer line: no such start found.
    if start == 0 && from > 0 {
        return None;
    }
    Some((start, source.slice(start..at).into_owned()))
}

/// The markers a line starts with (`>`, `-`, `1.`, `#`, `[ ]`, `[^1]:`),
/// each with the spaces after it.
pub(crate) fn markers(line: &str) -> Vec<Range<usize>> {
    let mut found: Vec<Range<usize>> = Vec::new();
    let mut at = line.len() - line.trim_start().len();
    loop {
        let rest = &line[at..];
        let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
        let hashes = rest.bytes().take_while(|&b| b == b'#').count();
        let len = if rest.starts_with('>') {
            1
        } else if digits > 0 && rest[digits..].starts_with(['.', ')']) {
            digits + 1
        } else if (1..=6).contains(&hashes) {
            hashes
        } else if rest.starts_with(['-', '*', '+']) {
            1
        } else if ["[ ]", "[x]", "[X]"].iter().any(|t| rest.starts_with(t)) {
            3
        } else if rest.starts_with("[^") {
            // The first `]`: not one further in the line.
            match rest.find(']') {
                Some(end) if rest[end..].starts_with("]:") => end + 2,
                _ => return found,
            }
        } else {
            return found;
        };
        let after = &rest[len..];
        let spaces = after.len() - after.trim_start().len();
        // All but `>` need a space (or end the line).
        if spaces == 0 && !after.is_empty() && !rest.starts_with('>') {
            return found;
        }
        found.push(at..at + len + spaces);
        at += len + spaces;
    }
}

/// Text that can be joined with the paragraph next to it.
pub(crate) fn is_prose(block: &Block) -> bool {
    use BlockKind::*;
    matches!(
        block.kind,
        Paragraph | ListItem(_) | Heading(_) | Footnote(_)
    ) && block.takes_cursor()
}

/// Only a marker: `- `, `# `.
fn is_empty_text(block: &Block) -> bool {
    block.text(0).is_some_and(|t| t.text.is_empty())
}

/// What ends the HTML block that starts as `text` does, if a blank line does
/// not (the first five kinds of the CommonMark spec).
fn html_ends(text: &str) -> Option<&'static [&'static str]> {
    let raw = |name: &&str| {
        let tag = text.get(1..1 + name.len());
        let rest = text.get(1 + name.len()..).unwrap_or("");
        tag.is_some_and(|tag| tag.eq_ignore_ascii_case(name))
            && (rest.is_empty() || rest.starts_with(|c: char| c == '>' || c.is_whitespace()))
    };
    if !text.starts_with('<') {
        None
    } else if text.starts_with("<!--") {
        Some(&["-->"])
    } else if text.starts_with("<?") {
        Some(&["?>"])
    } else if text.starts_with("<![CDATA[") {
        Some(&["]]>"])
    } else if text.starts_with("<!") {
        Some(&[">"])
    } else if ["pre", "script", "style", "textarea"].iter().any(raw) {
        Some(&["</pre>", "</script>", "</style>", "</textarea>"])
    } else {
        None
    }
}

impl Parsed {
    /// Where the source of block `ix` ends, without line breaks and spaces.
    pub(crate) fn written_end(
        &self,
        ix: usize,
        source: &(impl TextSource + ?Sized),
    ) -> Option<usize> {
        let range = self.block(ix)?.range;
        let mut end = range.end.min(source.len());
        while end > range.start
            && source
                .byte(end - 1)
                .is_some_and(|b| b.is_ascii_whitespace())
        {
            end -= 1;
        }
        Some(end)
    }

    /// Where the source of block `ix` ends, without what closes a heading
    /// (`===`, a last `##`).
    fn content_end(&self, ix: usize, source: &(impl TextSource + ?Sized)) -> Option<usize> {
        let end = self.written_end(ix, source)?;
        let block = self.block(ix)?;
        if !matches!(block.kind, BlockKind::Heading(_)) {
            return Some(end);
        }
        let start = block.range.start;
        let text = source.slice(start..end);
        let content = if is_underlined(&text) {
            text.rfind('\n').map_or(&*text, |nl| &text[..nl])
        } else {
            let open = text.trim_end_matches('#');
            match open.ends_with([' ', '\t']) {
                true => open,
                false => &*text,
            }
        };
        Some(start + content.trim_end().len())
    }

    /// The heading `ix` if it is underlined (`===`): its source.
    fn underlined(&self, ix: usize, source: &(impl TextSource + ?Sized)) -> Option<Range<usize>> {
        let block = self.block(ix)?;
        if !matches!(block.kind, BlockKind::Heading(_)) {
            return None;
        }
        let range = block.range.start..self.written_end(ix, source)?;
        is_underlined(&source.slice(range.clone())).then_some(range)
    }

    /// The cursor to the end of the text of block `ix`, and `cut`, after it,
    /// goes.
    fn cut_after(
        &self,
        ix: usize,
        cut: Range<usize>,
        source: &(impl TextSource + ?Sized),
    ) -> DrawnEdit {
        match self.content_end(ix, source) {
            Some(end) if end < cut.start => DrawnEdit::ReplaceAndCut(end..end, String::new(), cut),
            _ => DrawnEdit::Replace(cut, String::new()),
        }
    }

    /// The markers `line` starts with, which is the source from `start` to a
    /// place in block `ix`: not what its text starts with (`*a*`, `-a`).
    fn block_markers(
        &self,
        ix: usize,
        start: usize,
        line: &str,
        source: &(impl TextSource + ?Sized),
    ) -> Vec<Range<usize>> {
        let mut found = markers(line);
        let Some(block) = self.block(ix) else {
            return found;
        };
        // (A footnote's label is drawn, a heading's `# ` may be.)
        if !matches!(block.kind, BlockKind::Heading(_) | BlockKind::Footnote(_))
            && let Some(text) = self.source_of(TextPos::new(ix, 0, 0), Side::After)
            && text >= start
        {
            found.retain(|m| start + m.end <= text);
        }
        if found.iter().any(|m| !line[m.clone()].starts_with('>')) {
            for (whole, _) in self.hidden_marks(&(start..start + line.len()), source) {
                // (A footnote's label is a link too.)
                found.retain(|m| {
                    !whole.contains(&(start + m.start)) || line[m.start..].starts_with("[^")
                });
            }
        }
        found
    }

    /// Block `ix` is fenced code whose closing fence is not written (yet): it
    /// goes on to the end.
    pub(crate) fn is_open_code(&self, ix: usize, source: &(impl TextSource + ?Sized)) -> bool {
        let Some(block) = self.block(ix) else {
            return false;
        };
        if !matches!(block.kind, BlockKind::CodeBlock { fenced: true, .. }) {
            return false;
        }
        let last = self.written_end(ix, source);
        let Some((start, line)) = last.and_then(|end| line_before(source, end)) else {
            return true;
        };
        let own = |line: &str| line.trim_start_matches([' ', '\t', '>']).to_string();
        let opening = own(&source.slice(block.range.start..line_end(source, block.range.start)));
        let Some(mark) = opening.chars().next() else {
            return true;
        };
        // As long as the opening one, at least.
        let long = opening.chars().take_while(|c| *c == mark).count();
        let line = own(&line);
        let fence = line.len() >= long && line.chars().all(|c| c == mark);
        !fence || start <= block.range.start
    }

    /// The same, for HTML that goes on to its end mark, past blank lines: a
    /// comment with no `-->` (yet), a `<pre>`...
    pub(crate) fn is_open_html(&self, ix: usize, source: &(impl TextSource + ?Sized)) -> bool {
        let Some(block) = self.block(ix).filter(|b| b.kind == BlockKind::Html) else {
            return false;
        };
        let Some(ends) = html_ends(block.inlines.text.trim_start()) else {
            return false;
        };
        // It ends with the line that closes it.
        let end = self.written_end(ix, source).unwrap_or(block.range.end);
        let start = line_start(source, end).max(block.range.start);
        let line = source.slice(start..end).to_ascii_lowercase();
        !ends.iter().any(|end| line.contains(end))
    }

    /// The blank lines after block `below` (`None`: at the top), up to the
    /// next one; also those around a link definition there.
    fn gap(&self, below: Option<usize>, source: &(impl TextSource + ?Sized)) -> Vec<GapLine> {
        let mut out = Vec::new();
        let next = self.block(below.map_or(0, |ix| ix + 1));
        let stop = next.map_or(usize::MAX, |b| b.range.start);
        let (mut start, mut after_text, mut prose) = (0, false, true);
        if let Some(ix) = below {
            let Some(end) = self.written_end(ix, source) else {
                return out;
            };
            let end = line_end(source, end);
            let open = self.is_open_code(ix, source) || self.is_open_html(ix, source);
            if end >= source.len() || end >= stop || open {
                return out;
            }
            prose = self.block(ix).is_some_and(|b| is_prose(b.block));
            (start, after_text) = (end + 1, true);
        }
        for _ in 0..MAX_GAP {
            let end = line_end(source, start);
            if stop <= end {
                break;
            }
            let last = end == source.len();
            let blank = is_empty_line(source, start..end);
            if blank {
                out.push(GapLine {
                    range: start..end,
                    // After a last table or code block, where else to go on?
                    drawn: !after_text || (last && !prose),
                });
            }
            after_text = !blank;
            if last {
                break;
            }
            start = end + 1;
        }
        out
    }

    /// The empty lines Visual draws after block `below` (`None`: at the top,
    /// above the first one): all but the first, which is only the space
    /// between two blocks, unless `cursor` is there.
    pub fn empty_lines(
        &self,
        below: Option<usize>,
        cursor: Option<usize>,
        source: &(impl TextSource + ?Sized),
    ) -> Vec<Range<usize>> {
        let here = |r: &Range<usize>| cursor.is_some_and(|c| (r.start..=r.end).contains(&c));
        let lines = self.gap(below, source).into_iter();
        lines
            .filter(|l| l.drawn || here(&l.range))
            .map(|l| l.range)
            .collect()
    }

    /// `Backspace` or `Delete` on an empty line: it goes, and only it.
    fn delete_line(
        &self,
        below: Option<usize>,
        cursor: usize,
        forward: bool,
        source: &(impl TextSource + ?Sized),
    ) -> DrawnEdit {
        let cut = |range| DrawnEdit::Replace(range, String::new());
        let gap = self.gap(below, source);
        let here = |l: &GapLine| (l.range.start..=l.range.end).contains(&cursor);
        let Some(i) = gap.iter().position(here) else {
            return DrawnEdit::Nothing;
        };
        let line = &gap[i];
        let follows = |a: &GapLine, b: &GapLine| a.range.end + 1 == b.range.start;
        if forward {
            let next = line.range.end + 1;
            let alone = !gap.get(i + 1).is_some_and(|l| follows(line, l));
            if next > source.len() || (alone && !line.drawn) {
                return DrawnEdit::Nothing;
            }
            // The next line's `> ` too: this one has it.
            let marker = (next..next + line.range.len())
                .take_while(|&i| matches!(source.byte(i), Some(b' ' | b'\t' | b'>')))
                .count();
            return cut(cursor..next + marker);
        }
        let prose = below.filter(|&ix| self.block(ix).is_some_and(|b| is_prose(b.block)));
        let text_end = prose.and_then(|ix| self.written_end(ix, source));
        match i.checked_sub(1).map(|i| &gap[i]) {
            Some(before) if follows(before, line) => match text_end {
                // To the end of the text.
                Some(end) if i == 1 && !before.drawn => {
                    self.cut_after(below.unwrap_or(0), end..before.range.end, source)
                }
                _ => cut(before.range.end..line.range.end),
            },
            // It keeps the texts apart: only the cursor goes up.
            None => {
                let text_end = prose.and_then(|ix| self.content_end(ix, source));
                let end = text_end.or_else(|| {
                    let block = self.block(below?).filter(|b| b.takes_cursor())?;
                    if self.is_apart(block.ix) {
                        return self.written_end(block.ix, source);
                    }
                    let cell = block.texts().count().checked_sub(1)?;
                    let end = self.text_around(TextPos::new(block.ix, cell, 0)).1;
                    self.source_of(end, Side::Before)
                });
                end.map_or(DrawnEdit::Nothing, |end| cut(end..end))
            }
            _ => DrawnEdit::Nothing,
        }
    }

    /// The source of mark `m`, its url included, and of the text in it;
    /// `None` if it is not markup around a text.
    pub(crate) fn mark_text(
        &self,
        m: &Mark,
        source: &(impl TextSource + ?Sized),
    ) -> Option<(Range<usize>, Range<usize>)> {
        let kinds = [
            MarkKind::Strong,
            MarkKind::Emphasis,
            MarkKind::Strike,
            MarkKind::Code,
            MarkKind::Link,
        ];
        if !kinds.contains(&m.kind) {
            return None;
        }
        let text = source.slice(m.range.clone());
        let first = text.bytes().next()?;
        let run = text.bytes().take_while(|&b| b == first).count();
        let (open, close) = match m.kind {
            MarkKind::Strong => (2, 2),
            MarkKind::Emphasis => (1, 1),
            MarkKind::Link => (
                if first == b'!' { 2 } else { 1 },
                text.rfind("][").map_or(1, |i| text.len() - i),
            ),
            _ => (run, run),
        };
        let content = m.range.start + open..m.range.end.checked_sub(close)?;
        if content.start > content.end {
            return None;
        }
        let mut whole = m.range.clone();
        if m.kind == MarkKind::Link {
            let url = self
                .marks_from(m.range.start, whole.end..whole.end + 1)
                .find(|u| u.kind == MarkKind::LinkUrl && u.range.start == whole.end);
            whole.end = url.map_or(whole.end, |u| u.range.end);
        }
        Some((whole, content))
    }

    /// The line of byte `at`, if block `ix` is a table with it: a row, which
    /// markup does not go out of.
    pub(crate) fn row_at(
        &self,
        ix: usize,
        at: usize,
        source: &(impl TextSource + ?Sized),
    ) -> Option<Range<usize>> {
        let block = self.block(ix)?;
        let inside = (block.range.start..=block.range.end).contains(&at);
        if !inside || !matches!(block.kind, BlockKind::Table(_)) {
            return None;
        }
        Some(line_start(source, at)..line_end(source, at))
    }

    /// The hidden markup that overlaps `range`, HTML tags too: its source,
    /// and that of the text in it.
    pub(crate) fn hidden_marks(
        &self,
        range: &Range<usize>,
        source: &(impl TextSource + ?Sized),
    ) -> Vec<(Range<usize>, Range<usize>)> {
        let mut out = Vec::new();
        let mut html = false;
        // In a table, those of the rows there.
        let first = self.block_ix_at(range.start);
        let row = self.row_at(first, range.start, source).map(|r| r.start);
        let begin = row.unwrap_or_else(|| self.marks_begin(range.start));
        for m in self.marks_from(begin, range.clone()) {
            html |= m.kind == MarkKind::Html;
            out.extend(self.mark_text(&m, source));
        }
        if html {
            // The other tag may be out of `range`.
            let (start, end) = match row {
                Some(row) => (row, line_end(source, range.end)),
                None => {
                    let start = self.block(first).map_or(range.start, |b| b.range.start);
                    let last = self.block(self.block_ix_at(range.end));
                    (
                        start,
                        last.map_or(range.end, |b| b.range.end).max(range.end),
                    )
                }
            };
            let mut open: Vec<(String, Range<usize>)> = Vec::new();
            for m in self.marks_from(start, start.min(range.start)..end) {
                if m.kind != MarkKind::Html {
                    continue;
                }
                match tag_name(&source.slice(m.range.clone())) {
                    Some((false, name)) => open.push((name, m.range)),
                    Some((true, name)) => {
                        if let Some(i) = open.iter().rposition(|(n, _)| *n == name) {
                            let (_, tag) = open.swap_remove(i);
                            open.truncate(i);
                            if tag.start < range.end && range.start < m.range.end {
                                out.push((tag.start..m.range.end, tag.end..m.range.start));
                            }
                        }
                    }
                    None => {}
                }
            }
        }
        // Those shown are a text like another.
        out.retain(|(whole, _)| !self.draws(whole.start));
        out.sort_by_key(|(whole, _)| (whole.start, std::cmp::Reverse(whole.end)));
        out
    }

    /// `range` with the markup whose whole text it covers (`**`, a link's
    /// url): deleting it leaves no `****`. `typed`: a text comes in its
    /// place, which stays in the markup the range is inside of.
    pub(crate) fn with_emptied_marks(
        &self,
        mut range: Range<usize>,
        typed: bool,
        source: &(impl TextSource + ?Sized),
    ) -> Range<usize> {
        // Each round takes in the marks around: few, nested.
        for _ in 0..8 {
            let before = range.clone();
            if range.is_empty() {
                break;
            }
            for (whole, content) in self.hidden_marks(&before, source) {
                let text = source.slice(content.clone());
                let from = content.end - text.trim_start().len();
                let to = (content.start + text.trim_end().len()).max(from);
                let covers = range.start <= from && range.end >= to;
                let inside = range.start >= content.start && range.end <= content.end;
                if covers && !(typed && inside) {
                    range = range.start.min(whole.start)..range.end.max(whole.end);
                }
            }
            if range == before {
                break;
            }
        }
        range
    }

    /// `range` without the markup of the texts it covers only a part of; with
    /// the spaces next to it, as `** b**` is not bold. `typed`: see
    /// [`Self::with_emptied_marks`].
    fn without_half_marks(
        &self,
        mut range: Range<usize>,
        typed: bool,
        source: &(impl TextSource + ?Sized),
    ) -> Vec<Range<usize>> {
        let mut kept: Vec<Range<usize>> = Vec::new();
        // Where the text left starts and ends in `**` and the like.
        let (mut from, mut to) = (range.start, range.end);
        let space = |at: usize| matches!(source.byte(at), Some(b' ' | b'\t'));
        for (whole, content) in self.hidden_marks(&range, source) {
            if range.start <= whole.start && whole.end <= range.end {
                continue;
            }
            if matches!(source.byte(whole.start), Some(b'*' | b'_' | b'~')) {
                let starts = range.start >= content.start;
                if starts && range.end >= content.end && !typed {
                    while from > content.start && space(from - 1) {
                        from -= 1;
                    }
                }
                if range.start <= content.start && range.end <= content.end && !(typed && starts) {
                    while to < content.end && space(to) {
                        to += 1;
                    }
                }
            }
            for part in [whole.start..content.start, content.end..whole.end] {
                let part = part.start.max(range.start)..part.end.min(range.end);
                if part.start < part.end {
                    kept.push(part);
                }
            }
        }
        kept.sort_by_key(|k| k.start);
        // One closes and the other opens the same: `**a` and `b**` become one.
        if let [a, b] = &kept[..]
            && source.slice(a.clone()) == source.slice(b.clone())
            && !source.slice(a.clone()).starts_with(['[', ']', '!'])
        {
            kept.clear();
        } else {
            range = from..to;
        }
        let mut out = Vec::new();
        let mut at = range.start;
        for k in kept {
            if at < k.start {
                out.push(at..k.start);
            }
            at = at.max(k.end);
        }
        if at < range.end {
            out.push(at..range.end);
        }
        out
    }

    /// The source to delete, in order, for the text drawn from `a` to `b`
    /// (`a` before `b`); hidden markup stays around what is left. `typed`: a
    /// text comes in place of the first one.
    pub fn delete_between(
        &self,
        a: TextPos,
        b: TextPos,
        typed: bool,
        source: &(impl TextSource + ?Sized),
    ) -> Vec<Range<usize>> {
        if a == TextPos::default() && b == self.end_pos() && a.block != b.block {
            // Everything: the markers too.
            return std::iter::once(0..source.len()).collect();
        }
        let part = |range: Option<Range<usize>>| {
            let range = range.filter(|r| !r.is_empty());
            range.map_or(Vec::new(), |r| {
                let range = self.with_emptied_marks(r, typed, source);
                self.without_half_marks(range, typed, source)
            })
        };
        if (a.block, a.cell) == (b.block, b.cell) {
            return part(self.drawn_range(a, b, source));
        }
        let prose = |ix| self.block(ix).is_some_and(|b| is_prose(b.block));
        // The closing `##` of the last heading goes, or it would be text; an
        // underline too, unless the first one needs it.
        let closing = self.closing(b.block, source).filter(|_| {
            self.underlined(b.block, source).is_none() || self.underlined(a.block, source).is_none()
        });
        if prose(a.block) && prose(b.block) && !self.holds_unseen(a.block..b.block, source) {
            // From start to start: whole blocks, the last one stays as it is
            // (a heading its `##`).
            let start_of = |pos: TextPos| {
                let block = self.block(pos.block)?;
                let top = (block.depth, block.quote) == (0, 0);
                (top && (pos.cell, pos.offset) == (0, 0)).then_some(block.range.start)
            };
            if !typed && let Some(start) = start_of(a) {
                // To the end of the text: whole blocks too.
                let last = || self.written_end(b.block, source);
                let end = match start_of(b) {
                    Some(end) => Some(self.kept_apart(start, end, source)),
                    None if b == self.end_pos() => last(),
                    None => None,
                };
                if let Some(end) = end.filter(|&end| end >= start) {
                    return std::iter::once(start..end).collect();
                }
            }
            let start = self.source_of(a, Side::After);
            let end = self.source_of(b, Side::After);
            let mut out = part(start.zip(end).map(|(start, end)| start..end.max(start)));
            out.extend(closing);
            return merged(out);
        }
        let mut out: Vec<Range<usize>> = Vec::new();
        for ix in a.block..=b.block {
            let Some(block) = self.block(ix) else {
                break;
            };
            if block.is_unseen() {
                continue;
            }
            let cells: Vec<_> = block
                .texts()
                .enumerate()
                .map(|(cell, t)| (cell, selected_range(a, b, ix, cell, t.text.len()), t))
                .collect();
            let all = cells.iter().all(|(_, r, t)| r.len() == t.text.len());
            if a.block != b.block && (all || (a.block < ix && ix < b.block)) {
                // Its line break stays for what is typed there.
                let end = match typed && ix == a.block {
                    true => self.written_end(ix, source),
                    false if matches!(block.kind, BlockKind::Alert { .. }) => {
                        self.after_quote_marks(&block, source)
                    }
                    false => None,
                };
                out.push(block.range.start..end.unwrap_or(block.range.end));
                continue;
            }
            for (cell, r, _) in cells.into_iter().filter(|(_, r, _)| !r.is_empty()) {
                let (from, to) = (
                    TextPos::new(ix, cell, r.start),
                    TextPos::new(ix, cell, r.end),
                );
                out.extend(part(self.drawn_range(from, to, source)));
            }
        }
        merged(out)
    }

    /// Where to stop deleting the blocks from `start` to the start of
    /// another one, `end`: before the last line break if that one would go
    /// on with the text above `start`.
    fn kept_apart(&self, start: usize, end: usize, source: &(impl TextSource + ?Sized)) -> usize {
        let above = start.checked_sub(1);
        let above = above.map(|at| line_start(source, at)..at);
        let joins = above.is_some_and(|line| !is_empty_line(source, line));
        if !joins || source.byte(end) == Some(b'#') {
            return end;
        }
        let text = source.slice(start..end);
        let line_break = match text.ends_with("\r\n") {
            true => 2,
            false => usize::from(text.ends_with('\n')),
        };
        end - line_break
    }

    /// The end of the `>` of the line below an alert's title: those of the
    /// title stay, in their place. `None` if it has fewer.
    fn after_quote_marks(
        &self,
        title: &crate::blocks::BlockRef,
        source: &(impl TextSource + ?Sized),
    ) -> Option<usize> {
        let mut at = title.range.end;
        let skip_spaces = |at: &mut usize| {
            while matches!(source.byte(*at), Some(b' ' | b'\t')) {
                *at += 1;
            }
        };
        let (_, before) = line_before(source, title.range.start)?;
        for _ in before.matches('>') {
            skip_spaces(&mut at);
            if source.byte(at) != Some(b'>') {
                return None;
            }
            at += 1;
        }
        Some(at + usize::from(source.byte(at) == Some(b' ')))
    }

    /// What closes heading `ix`, with the space before.
    fn closing(&self, ix: usize, source: &(impl TextSource + ?Sized)) -> Option<Range<usize>> {
        let range = self.content_end(ix, source)?..self.written_end(ix, source)?;
        (!range.is_empty()).then_some(range)
    }

    /// Something that is not drawn is in these blocks or after one: a link
    /// definition, a comment.
    fn holds_unseen(&self, blocks: Range<usize>, source: &(impl TextSource + ?Sized)) -> bool {
        blocks.into_iter().any(|ix| {
            if self.block(ix).is_some_and(|b| b.is_unseen()) {
                return true;
            }
            let (Some(end), Some(next)) = (self.written_end(ix, source), self.block(ix + 1)) else {
                return false;
            };
            let text = self.source_of(TextPos::new(ix + 1, 0, 0), Side::After);
            let line = text.and_then(|at| line_before(source, at));
            let start = line.map_or(next.range.start, |(start, _)| start.min(next.range.start));
            !is_blank(&source.slice(end..start.max(end)))
        })
    }

    /// What to write for `text` typed at `pos`, a cell that its row does not
    /// have: where, with the pipes missing, and where the cursor goes in it.
    /// `None`: the row has it.
    pub fn write_missing_cell(
        &self,
        pos: TextPos,
        text: &str,
        source: &(impl TextSource + ?Sized),
    ) -> Option<(usize, String, usize)> {
        let block = self.block(pos.block)?;
        let BlockKind::Table(table) = &block.kind else {
            return None;
        };
        let columns = table.rows.first()?.len().max(1);
        let first = pos.cell - pos.cell % columns;
        let place = |cell| self.source_of(TextPos::new(pos.block, cell, 0), Side::After);
        let start = place(first)?;
        let end = line_end(source, start);
        // The parser puts it after the row.
        let missing = |cell: usize| {
            cell > first
                && block.text(cell).is_some_and(|t| t.text.is_empty())
                && place(cell).is_some_and(|at| at >= end)
        };
        if !missing(pos.cell) {
            return None;
        }
        let from = (first..pos.cell).find(|&cell| missing(cell));
        let from = from.unwrap_or(pos.cell);
        let row = source.slice(line_start(source, start)..end);
        let written = row.trim_end();
        let closed = written.ends_with('|') && !written.ends_with("\\|");
        let mut out = String::from(if closed { "" } else { " |" });
        out.push_str(&"  |".repeat(pos.cell - from));
        out.push(' ');
        out.push_str(&cell_text(text, false));
        let cursor = out.len();
        let opened = written
            .trim_start_matches([' ', '\t', '>'])
            .starts_with('|');
        if closed || opened {
            out.push_str(" |");
        }
        Some((end - (row.len() - written.len()), out, cursor))
    }

    /// What to write for `text` typed or pasted at byte `cursor`, and where
    /// the cursor goes in it; `None`: just `text`. On an empty line it must
    /// not join the lines around, in a table's cell not end it.
    pub fn write_drawn(
        &self,
        (pos, cursor): (TextPos, usize),
        undrawn: Undrawn,
        text: &str,
        source: &(impl TextSource + ?Sized),
    ) -> Option<(String, usize)> {
        if let Undrawn::Line { below: block } = undrawn {
            let (start, line) = line_before(source, cursor)?;
            let end = line_end(source, cursor);
            // An alert's text goes right under its title.
            let title = block
                .and_then(|ix| self.block(ix))
                .is_some_and(|b| matches!(b.kind, BlockKind::Alert(_)));
            let above = !title
                && start.checked_sub(1).is_some_and(|end| {
                    let from = line_before(source, end).map_or(end, |(from, _)| from);
                    from == end && end > 0 && source.byte(end - 1) != Some(b'\n')
                        || !is_empty_line(source, from..end)
                });
            let below =
                end < source.len() && !is_empty_line(source, end + 1..line_end(source, end + 1));
            // The last line of a file ends too.
            let last = end == source.len()
                && self.block_count() > 0
                && !text.is_empty()
                && !text.ends_with('\n');
            let before = if above {
                format!("\n{line}")
            } else {
                String::new()
            };
            let after = match (below, last) {
                (true, _) => format!("\n{}", line.trim_end()),
                (_, true) => "\n".to_string(),
                _ => String::new(),
            };
            if before.is_empty() && after.is_empty() {
                return None;
            }
            let at = before.len() + text.len();
            return Some((format!("{before}{text}{after}"), at));
        }
        let block = self.block(pos.block)?;
        if !matches!(block.kind, BlockKind::Table(_)) || !text.contains(['|', '\n', '\r']) {
            return None;
        }
        let escaped = cursor > 0 && source.byte(cursor - 1) == Some(b'\\');
        let out = cell_text(text, escaped);
        let at = out.len();
        Some((out, at))
    }

    /// What `Backspace` does (`Delete` if `forward`) with the cursor at
    /// `pos`, which is byte `cursor` of the source, or at `undrawn`; a
    /// `word`, or the character drawn there.
    pub fn delete_drawn(
        &self,
        (pos, cursor): (TextPos, usize),
        undrawn: Undrawn,
        forward: bool,
        word: bool,
        source: &(impl TextSource + ?Sized),
        shown: impl Fn(usize) -> bool,
    ) -> DrawnEdit {
        match undrawn {
            Undrawn::Line { below } => return self.delete_line(below, cursor, forward, source),
            Undrawn::Spaces { lines: 1.., .. } if !forward => {
                // A line of quoted code: with its `> `.
                return match line_before(source, cursor) {
                    Some((start, line)) if line.trim_end().ends_with('>') => {
                        DrawnEdit::Replace(start - 1..cursor, String::new())
                    }
                    _ => DrawnEdit::AsSource,
                };
            }
            Undrawn::None => {}
            _ => return DrawnEdit::AsSource,
        }
        let to = self.step(pos, forward, word, &shown);
        if to.is_none_or(|to| to.block != pos.block)
            && let Some(edit) = self.delete_line_beside(pos, cursor, forward, source)
        {
            return edit;
        }
        let range = match to {
            None if forward => None,
            Some(to) if (to.block, to.cell) == (pos.block, pos.cell) => {
                let (from, to) = if forward { (pos, to) } else { (to, pos) };
                if let Some(edit) = self.join_code_line(from, to, source) {
                    return edit;
                }
                let range = self
                    .drawn_range(from, to, source)
                    .map(|r| self.with_emptied_marks(r, false, source));
                // The underline of nothing would be a text.
                if let Some(range) = &range
                    && let Some(heading) = self.underlined(pos.block, source)
                    && let Some(end) = self.content_end(pos.block, source)
                    && range.start <= heading.start
                    && range.end >= end
                    && let Some(BlockKind::Heading(level)) =
                        self.block(pos.block).map(|b| b.kind.clone())
                {
                    return DrawnEdit::Replace(heading, "#".repeat(level.into()) + " ");
                }
                range
            }
            Some(to) if forward => return self.join(pos, to, source),
            to => match self.unmark_range(pos, cursor, source) {
                Some(range) => Some(range),
                None if pos.cell > 0 => None,
                None => match to {
                    // Nothing to join with a rule, an image, a comment: into it.
                    Some(to) if self.is_apart(to.block) => {
                        let end = self.written_end(to.block, source);
                        return end.map_or(DrawnEdit::Nothing, |end| {
                            DrawnEdit::Replace(end..end, String::new())
                        });
                    }
                    Some(to) => return self.join(to, pos, source),
                    None => None,
                },
            },
        };
        match range.filter(|r| !r.is_empty()) {
            Some(range) => DrawnEdit::Replace(range, String::new()),
            None => DrawnEdit::Nothing,
        }
    }

    /// Block `ix` has a source to go into, not a text to join: a rule,
    /// images, what is not drawn.
    fn is_apart(&self, ix: usize) -> bool {
        self.block(ix).is_some_and(|b| {
            matches!(
                b.kind,
                BlockKind::Rule | BlockKind::Alert(_) | BlockKind::Image(_)
            ) || b.is_unseen()
        })
    }

    /// At the end of a block that has empty lines below, or the start of one
    /// that has some above: the closest goes.
    fn delete_line_beside(
        &self,
        pos: TextPos,
        cursor: usize,
        forward: bool,
        source: &(impl TextSource + ?Sized),
    ) -> Option<DrawnEdit> {
        if !is_prose(self.block(pos.block)?.block) {
            return None;
        }
        if forward {
            let gap = self.gap(Some(pos.block), source);
            let first = gap.first().filter(|l| !l.drawn)?;
            let second = gap.get(1)?;
            let end = self.written_end(pos.block, source)?;
            return (first.range.end + 1 == second.range.start)
                .then(|| self.cut_after(pos.block, end..first.range.end, source));
        }
        let (start, line) = line_before(source, cursor)?;
        if !self
            .block_markers(pos.block, start, &line, source)
            .iter()
            .all(|m| line[m.clone()].starts_with('>'))
        {
            return None; // Its own marker first.
        }
        let gap = self.gap(pos.block.checked_sub(1), source);
        let last = gap.last().filter(|l| l.drawn && l.range.end + 1 == start)?;
        Some(DrawnEdit::Replace(last.range.start..cursor, line))
    }

    /// The source of the text between two places of one text.
    pub(crate) fn drawn_range(
        &self,
        from: TextPos,
        to: TextPos,
        source: &(impl TextSource + ?Sized),
    ) -> Option<Range<usize>> {
        let start = self.source_of(from, Side::After)?;
        let mut end = self.source_of(to, Side::Before)?;
        // With a line break, what starts the next line (`> `).
        if end > 0 && source.byte(end - 1) == Some(b'\n') {
            let text = self.source_of(to, Side::After)?;
            while end < text && matches!(source.byte(end), Some(b' ' | b'\t' | b'>')) {
                end += 1;
            }
        }
        Some(start..end.max(start))
    }

    /// Joins two lines of code, the first one empty: that one goes, as the
    /// indent of the other keeps it in the code.
    fn join_code_line(
        &self,
        from: TextPos,
        to: TextPos,
        source: &(impl TextSource + ?Sized),
    ) -> Option<DrawnEdit> {
        if !matches!(self.block(from.block)?.kind, BlockKind::CodeBlock { .. }) {
            return None;
        }
        let end = self.source_of(to, Side::Before)?;
        if end == 0 || source.byte(end - 1) != Some(b'\n') {
            return None;
        }
        let (start, line) = line_before(source, self.source_of(from, Side::After)?)?;
        let text = self.source_of(to, Side::After)?;
        is_blank(&line).then(|| {
            let indent = source.slice(end..text.max(end)).into_owned();
            DrawnEdit::Replace(start..text.max(end), indent)
        })
    }

    /// `Backspace` at the start of a text: its last marker (`# `, `- `).
    fn unmark_range(
        &self,
        pos: TextPos,
        cursor: usize,
        source: &(impl TextSource + ?Sized),
    ) -> Option<Range<usize>> {
        if pos.cell > 0 || !is_prose(self.block(pos.block)?.block) {
            return None;
        }
        let (start, line) = line_before(source, cursor)?;
        let markers = self.block_markers(pos.block, start, &line, source);
        let last = markers.last()?;
        Some(start + last.start..start + last.end)
    }

    /// Joins the texts of two blocks. The first one's kind stays, so what
    /// closes a heading goes.
    fn join(&self, from: TextPos, to: TextPos, source: &(impl TextSource + ?Sized)) -> DrawnEdit {
        let Some(range) = self.join_range(from, to, source) else {
            return DrawnEdit::Nothing;
        };
        let cut = self.closing(to.block, source);
        let (range, text) = match self.underlined(from.block, source) {
            // The same underline, if both have one.
            Some(_) if self.underlined(to.block, source).is_some() => {
                return DrawnEdit::Replace(range, String::new());
            }
            // With `# `, which needs nothing after the text.
            Some(heading) => {
                let level = match self.block(from.block).map(|b| b.kind.clone()) {
                    Some(BlockKind::Heading(level)) => level.into(),
                    _ => 1,
                };
                let text = source.slice(heading.start..range.start);
                let lines: Vec<&str> = text
                    .split('\n')
                    .map(|l| l.trim_matches([' ', '\t', '\r', '>']))
                    .collect();
                let text = format!("{} {}", "#".repeat(level), lines.join(" "));
                (heading.start..range.end, text)
            }
            // An empty item or heading: its marker needs a space after it.
            None => {
                let empty = self
                    .block(from.block)
                    .is_some_and(|b| is_empty_text(b.block));
                let before = range.start.checked_sub(1).and_then(|i| source.byte(i));
                let bare = empty && before.is_some_and(|b| !b.is_ascii_whitespace());
                (range, String::from(if bare { " " } else { "" }))
            }
        };
        match cut {
            Some(cut) => DrawnEdit::ReplaceAndCut(range, text, cut),
            None => DrawnEdit::Replace(range, text),
        }
    }

    /// What is between the texts of two blocks, `from` and `to`, if they can
    /// be joined.
    fn join_range(
        &self,
        from: TextPos,
        to: TextPos,
        source: &(impl TextSource + ?Sized),
    ) -> Option<Range<usize>> {
        let joined = to.block == from.block + 1
            && is_prose(self.block(from.block)?.block)
            && is_prose(self.block(to.block)?.block);
        if !joined {
            return None;
        }
        let mut start = self.content_end(from.block, source)?;
        // The end of an empty item or heading is before the space of its
        // marker, which stays.
        if is_empty_text(self.block(from.block)?.block) {
            start = start.max(self.source_of(TextPos::new(from.block, 0, 0), Side::After)?);
        }
        let written = self.written_end(from.block, source)?;
        let (line_start, line) = line_before(source, self.source_of(to, Side::After)?)?;
        let indent = line.len() - line.trim_start().len();
        let mut end = line_start
            + self
                .block_markers(to.block, line_start, &line, source)
                .last()
                .map_or(indent, |m| m.end);
        if let BlockKind::Heading(_) = self.block(to.block)?.kind {
            // Its `# ` if that is drawn.
            while matches!(source.byte(end), Some(b'#' | b' ')) {
                end += 1;
            }
        }
        // Nothing else in between: link definitions, comments.
        let empty = is_blank(&source.slice(written..line_start.max(written)));
        (empty && start < end).then_some(start..end)
    }

    /// What `Enter` writes at the cursor (`shift`: `Shift+Enter`, a line
    /// break): a new paragraph, in the same quote or list item.
    pub fn enter_drawn(
        &self,
        (pos, cursor): (TextPos, usize),
        undrawn: Undrawn,
        shift: bool,
        source: &(impl TextSource + ?Sized),
    ) -> DrawnEdit {
        let Some((line_start, line)) = line_before(source, cursor) else {
            return DrawnEdit::AsSource;
        };
        let quoted = |line: &str| line.trim_start().starts_with('>');
        if let Undrawn::Line { below } = undrawn {
            // On an empty line of a quote: out of it.
            if quoted(&line) {
                return DrawnEdit::Replace(line_start..cursor, "\n".into());
            }
            let gap = self.gap(below, source);
            let here = gap.iter().find(|l| l.range.end >= cursor);
            return match here {
                // Right under the text: this line will not be drawn.
                Some(l) if !l.drawn => DrawnEdit::Replace(cursor..cursor, "\n\n".into()),
                _ => DrawnEdit::AsSource,
            };
        }
        let Some(block) = self.block(pos.block) else {
            return DrawnEdit::AsSource;
        };
        match block.kind {
            BlockKind::Table(_) => return DrawnEdit::RowDown,
            BlockKind::ListItem(_) if !shift => return DrawnEdit::AsSource,
            BlockKind::Heading(_) if shift => return DrawnEdit::Nothing,
            BlockKind::Alert(_) => {
                // Its text starts right below; above, it would be no alert.
                let end = self.written_end(pos.block, source).unwrap_or(cursor);
                let prefix = self.prefix_of(block.range.start, source);
                return DrawnEdit::Replace(end..end, format!("\n{prefix}"));
            }
            BlockKind::Rule | BlockKind::Image(_) | BlockKind::Definition => {
                return self.enter_beside(pos.block, cursor, source);
            }
            _ if !is_prose(block.block) => return DrawnEdit::AsSource,
            _ => {}
        }
        // What the lines of this text start with: quote markers, and spaces
        // in place of a list item's marker.
        let mut prefix = String::new();
        let mut at = 0;
        let markers = self.block_markers(pos.block, line_start, &line, source);
        for m in markers.iter().cloned() {
            let marker = &line[m.clone()];
            prefix.push_str(&line[at..m.start]);
            match marker.as_bytes()[0] {
                b'>' => prefix.push_str(marker),
                b'#' => {}
                b'[' if marker.starts_with("[^") => prefix.push_str("    "),
                // The box is text of the item, for the lines after.
                b'[' => {}
                _ => prefix.extend(std::iter::repeat_n(' ', marker.len())),
            }
            at = m.end;
        }
        if at == 0 {
            prefix = line[..line.len() - line.trim_start().len()].to_string();
        }
        if shift {
            return DrawnEdit::Replace(cursor..cursor, format!("\\\n{prefix}"));
        }
        let text = format!("\n{}\n{prefix}", prefix.trim_end());
        let len = block.inlines.text.len();
        let in_marker = matches!(block.kind, BlockKind::Heading(_))
            && markers
                .last()
                .is_some_and(|m| m.end == line.len() && line[m.clone()].starts_with('#'));
        let at_start = (pos.offset == 0 || in_marker) && len > 0;
        if !at_start && let Some(closing) = self.closing(pos.block, source) {
            // What closes the heading stays with the text before the cursor.
            let text = format!("{}{text}", source.slice(closing.clone()));
            if cursor < closing.start {
                return DrawnEdit::ReplaceAndCut(cursor..cursor, text, closing);
            }
            let end = self.blank_below(closing.end, &prefix, source);
            return DrawnEdit::Replace(closing.start..end.unwrap_or(closing.end), text);
        }
        if pos.offset == len
            && let Some(end) = self.blank_below(cursor, &prefix, source)
        {
            return DrawnEdit::Replace(cursor..end, text);
        }
        if at_start {
            // At the start: one more line above, its marker stays with it.
            let heading = markers
                .last()
                .filter(|m| line[(*m).clone()].starts_with('#'));
            let from = heading.map_or(line.len(), |m| m.start);
            let above = line_start.checked_sub(1).map(|end| {
                let from = line_before(source, end).map_or(end, |(from, _)| from);
                from < end && !is_empty_line(source, from..end)
            });
            let text = match above {
                Some(true) => text,
                _ => format!("\n{prefix}"),
            };
            let text = text + &line[from..];
            return DrawnEdit::Replace(line_start + from..cursor, text);
        }
        DrawnEdit::Replace(cursor..cursor, text)
    }

    /// What starts a line in the same quote or list item as the block that
    /// starts at `start`.
    fn prefix_of(&self, start: usize, source: &(impl TextSource + ?Sized)) -> String {
        match line_before(source, start) {
            Some((_, line)) => line
                .chars()
                .map(|c| if c == '>' { '>' } else { ' ' })
                .collect(),
            None => String::new(),
        }
    }

    /// `Enter` in block `ix`, a rule, images or a link definition: a line above or below, which
    /// stays apart from it. In its markup: the closest side.
    fn enter_beside(
        &self,
        ix: usize,
        cursor: usize,
        source: &(impl TextSource + ?Sized),
    ) -> DrawnEdit {
        let (Some(block), Some(end)) = (self.block(ix), self.written_end(ix, source)) else {
            return DrawnEdit::Nothing;
        };
        let start = block.range.start;
        let prefix = self.prefix_of(start, source);
        if cursor <= start {
            return DrawnEdit::Replace(start..start, format!("\n{prefix}"));
        }
        let text = format!("\n{}\n{prefix}", prefix.trim_end());
        let end = self
            .blank_below(end, &prefix, source)
            .map_or(end..end, |to| end..to);
        DrawnEdit::Replace(end, text)
    }

    /// With `Enter` at `at`, the end of a text: the end of the blank line
    /// below if there is one, which is then the one between.
    fn blank_below(
        &self,
        at: usize,
        prefix: &str,
        source: &(impl TextSource + ?Sized),
    ) -> Option<usize> {
        let end = line_end(source, at);
        if end >= source.len() || !is_empty_line(source, at..end) {
            return None;
        }
        let next = end + 1..line_end(source, end + 1);
        let quoted = |line: &str| line.trim_start().starts_with('>');
        let same = quoted(&source.slice(next.clone())) == quoted(prefix);
        (same && is_empty_line(source, next.clone())).then_some(next.end)
    }

    /// What the cursor is at, if no text is drawn there.
    pub fn undrawn_at(&self, cursor: usize, source: &(impl TextSource + ?Sized)) -> Undrawn {
        let Some((_, line)) = line_before(source, cursor) else {
            return Undrawn::None;
        };
        let ix = self.block_ix_at(cursor);
        let here = self.block(ix).filter(|b| b.range.start <= cursor);
        let rest_blank = (cursor..)
            .map_while(|i| source.byte(i))
            .take_while(|&b| b != b'\n')
            .all(|b| b.is_ascii_whitespace());
        let line_blank = line.chars().all(|c| c.is_whitespace() || c == '>');
        // Code still open goes on to the end of the text.
        let open = ix.checked_sub(1).filter(|&ix| {
            here.is_none() && self.is_open_code(ix, source) && {
                let end = self.block(ix).map_or(0, |b| b.range.end);
                cursor <= end
            }
        });
        let code = match open {
            Some(ix) => self.block(ix),
            None => self.block(ix).filter(|b| b.range.start <= cursor),
        };
        if let Some(code) = code.filter(|b| matches!(b.kind, BlockKind::CodeBlock { .. })) {
            let text = &code.block.inlines;
            let from = match text.text.is_empty() {
                true => line_end(source, code.range.start) + 1,
                false => code.range.start + text.source_at(text.text.len(), Side::Before),
            };
            if from >= cursor || !line_blank || !is_empty_line(source, from..cursor) {
                return Undrawn::None;
            }
            let lines = source.slice(from..cursor).matches('\n').count();
            let count = match line.rfind('>') {
                Some(marker) => (line.len() - marker).saturating_sub(2),
                None => line.len(),
            };
            return match lines {
                0 => Undrawn::None,
                _ => Undrawn::Spaces {
                    block: code.ix,
                    lines,
                    count,
                },
            };
        }
        let in_comment = || {
            let above = ix.checked_sub(1).and_then(|ix| self.block(ix));
            above.is_some_and(|b| cursor <= b.range.end && self.is_open_html(b.ix, source))
        };
        if here.is_none() && line_blank && rest_blank && !in_comment() {
            return Undrawn::Line {
                below: ix.checked_sub(1),
            };
        }
        let count = line.len() - line.trim_end_matches(' ').len();
        let block = match here {
            Some(b) => Some(b),
            None => ix.checked_sub(1).and_then(|ix| self.block(ix)),
        };
        let Some(block) = block.filter(|b| is_prose(b.block)) else {
            return Undrawn::None;
        };
        let text = &block.block.inlines;
        let end = block.range.start + text.source_at(text.text.len(), Side::Before);
        // At its end, after spaces that are not drawn.
        let after = cursor.saturating_sub(count) >= end && !text.text.is_empty();
        let same_line = cursor - end.min(cursor) <= line.len();
        match count > 0 && after && same_line && rest_blank {
            true => Undrawn::Spaces {
                block: block.ix,
                lines: 0,
                count,
            },
            false => Undrawn::None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse;

    /// `|` is the cursor; the text after the key, the cursor in it.
    fn key(
        text: &str,
        act: impl Fn(&Parsed, TextPos, usize, Undrawn, &str) -> DrawnEdit,
    ) -> String {
        // `^` where there are tables.
        let mark = if text.contains('^') { '^' } else { '|' };
        let cursor = text.find(mark).unwrap();
        let source = text.replacen(mark, "", 1);
        let parsed = parse(&source);
        let pos = parsed
            .text_pos_at(cursor)
            .unwrap_or_else(|| parsed.end_pos());
        let undrawn = parsed.undrawn_at(cursor, source.as_str());
        match act(&parsed, pos, cursor, undrawn, &source) {
            DrawnEdit::Replace(r, new) => {
                format!("{}{new}|{}", &source[..r.start], &source[r.end..])
            }
            DrawnEdit::ReplaceAndCut(r, new, cut) => format!(
                "{}{new}|{}{}",
                &source[..r.start],
                &source[r.end..cut.start],
                &source[cut.end..]
            ),
            other => format!("{other:?}"),
        }
    }

    fn delete(text: &str, forward: bool, word: bool) -> String {
        key(text, |p, pos, cursor, undrawn, source| {
            p.delete_drawn((pos, cursor), undrawn, forward, word, source, |_| true)
        })
    }

    fn back(text: &str) -> String {
        delete(text, false, false)
    }

    fn del(text: &str) -> String {
        delete(text, true, false)
    }

    #[test]
    fn backspace_deletes_what_is_drawn() {
        assert_eq!(back("ab|c\n"), "a|c\n");
        assert_eq!(back("a &amp;| b\n"), "a | b\n");
        assert_eq!(back("a **bc|** d\n"), "a **b|** d\n");
        assert_eq!(back("a **b|** d\n"), "a | d\n");
        assert_eq!(back("a ***b|*** d\n"), "a | d\n");
        assert_eq!(back("a `b|` d\n"), "a | d\n");
        assert_eq!(back("a [b|](u) d\n"), "a | d\n");
        assert_eq!(back("a |**b**\n"), "a|**b**\n");
        // The line break, drawn as a space, with the next line's `> `.
        assert_eq!(back("> a\n> |b\n"), "> a|b\n");
        assert_eq!(delete("one two|\n", false, true), "one |\n");
    }

    #[test]
    fn backspace_at_the_start_of_a_text() {
        assert_eq!(back("## |T\n"), "|T\n");
        assert_eq!(back("- |a\n"), "|a\n");
        assert_eq!(back("> - |a\n"), "> |a\n");
        assert_eq!(back("a\n\n|b\n"), "a|b\n");
        assert_eq!(back("**a**\n\n|**b**\n"), "**a**|**b**\n");
        assert_eq!(back("# a\n\n|b\n"), "# a|b\n");
        // Into an empty item or heading: the space of its marker stays.
        assert_eq!(back("- a\n- \n\n|z\n"), "- a\n- |z\n");
        assert_eq!(back("- a\n-\n\n|z\n"), "- a\n- |z\n");
        assert_eq!(back("# \n\n|z\n"), "# |z\n");
        assert_eq!(back("##\n\n|z\n"), "## |z\n");
        assert_eq!(back("1. \n\n|z\n"), "1. |z\n");
        assert_eq!(back("- [ ] \n\n|z\n"), "- [ ] |z\n");
        assert_eq!(del("- |\n\nz\n"), "- |z\n");
        // Not into code, over a definition, nor out of a cell.
        assert_eq!(back("```\nx\n```\n\n|b\n"), "Nothing");
        // Into what is not drawn, which shows then.
        assert_eq!(back("a\n\n[r]: u\n\n|b\n"), "a\n\n[r]: u|\n\nb\n");
        assert_eq!(back("a\n\n<!-- c -->\n|b\n"), "a\n\n<!-- c -->|\nb\n");
        assert_eq!(del("a|\n\n[r]: u\n\nb\n"), "Nothing");
        assert_eq!(back("```\n|x\n```\n"), "Nothing");
        assert_eq!(back("|a\n"), "Nothing");
    }

    #[cfg(feature = "gfm")]
    #[test]
    fn alert_titles() {
        // Out of the quote first, as from another.
        assert_eq!(back("> [!NOTE]\n> |a\n"), "> [!NOTE]\n|a\n");
        assert_eq!(back("> [!NOTE]\n|a\n"), "> [!NOTE]|\na\n");
        let enter = |text: &str| {
            key(text, |p, pos, cursor, undrawn, source| {
                p.enter_drawn((pos, cursor), undrawn, false, source)
            })
        };
        assert_eq!(enter("> [!NOTE]|"), "> [!NOTE]\n> |");
        assert_eq!(enter("> |[!NOTE]\n> a\n"), "> [!NOTE]\n> |\n> a\n");
        assert_eq!(enter("- > [!TIP]|\n"), "- > [!TIP]\n  > |\n");
    }

    #[test]
    fn rules_and_images() {
        // Into them, then their markup is text.
        assert_eq!(back("a\n\n---\n\n|b\n"), "a\n\n---|\n\nb\n");
        assert_eq!(back("![](a)\n\n|b\n"), "![](a)|\n\nb\n");
        assert_eq!(back("![c](a)\n\n|b\n"), "![c](a)|\n\nb\n");
        assert_eq!(back("a\n\n---\n\n\n|\n"), "a\n\n---\n\n|\n");
        assert_eq!(back("a\n\n---\n|\n"), "a\n\n---|\n\n");
        assert_eq!(del("a|\n\n---\n"), "Nothing");
        // Nothing typed next to them joins them.
        assert_eq!(enter("a\n\n---|\n\nb\n", false), "a\n\n---\n\n|\nb\n");
        assert_eq!(enter("a\n\n|---\n", false), "a\n\n\n|---\n");
        assert_eq!(enter("> - - -|\n> b\n", false), "> - - -\n>\n> |\n> b\n");
        assert_eq!(enter("![](a)|\n", false), "![](a)\n\n|");
        assert_eq!(enter("![c](a)|\n", true), "![c](a)\n\n|");
        assert_eq!(cut("a|\n\n---|\n\nb\n", ""), "a\n\n\nb\n");
    }

    #[test]
    fn delete_forward() {
        assert_eq!(del("a|bc\n"), "a|c\n");
        assert_eq!(del("a |**b** c\n"), "a | c\n");
        assert_eq!(del("> a|\n> b\n"), "> a|b\n");
        assert_eq!(del("a|\n\nb\n"), "a|b\n");
        assert_eq!(del("- a|\n- b\n"), "- a|b\n");
        assert_eq!(del("a|\n\n---\n"), "Nothing");
        assert_eq!(del("a|\n"), "Nothing");
    }

    #[test]
    #[cfg(feature = "gfm")]
    fn backspace_takes_the_box_of_a_task() {
        assert_eq!(back("- [ ] |a\n"), "- |a\n");
    }

    #[test]
    #[cfg(feature = "gfm")]
    fn cells_are_not_joined() {
        assert_eq!(back("| a | b |\n|---|---|\n| c | ^d |\n"), "Nothing");
        assert_eq!(del("| a^ | b |\n|---|---|\n"), "Nothing");
        assert_eq!(enter("| a^ | b |\n|---|---|\n", false), "RowDown");
    }

    fn enter(text: &str, shift: bool) -> String {
        key(text, |p, pos, cursor, undrawn, source| {
            p.enter_drawn((pos, cursor), undrawn, shift, source)
        })
    }

    #[test]
    fn enter_starts_a_paragraph() {
        assert_eq!(enter("a|b\n", false), "a\n\n|b\n");
        assert_eq!(enter("## a|\n", false), "## a\n\n|");
        assert_eq!(enter("## a|", false), "## a\n\n|");
        assert_eq!(enter("> a|\n", false), "> a\n>\n> |\n");
        assert_eq!(enter("- a\n\n  b|\n", false), "- a\n\n  b\n\n  |");
        assert_eq!(enter("a|b\n", true), "a\\\n|b\n");
        assert_eq!(enter("> - a|b\n", true), "> - a\\\n>   |b\n");
        assert_eq!(enter("- a|\n", false), "AsSource");
        assert_eq!(enter("```\nx|\n```\n", false), "AsSource");
        // Out of a quote.
        assert_eq!(enter("> a\n>\n> |\n", false), "> a\n>\n\n|\n");
    }

    /// Deletes the text drawn from the first `|` to the second.
    #[test]
    fn whole_blocks_cut() {
        // What follows does not join what is above.
        assert_eq!(cut("intro\n|# H\n|body\n", ""), "intro\n\nbody\n");
        assert_eq!(cut("intro\n|# H\n\n|body\n", ""), "intro\n\nbody\n");
        assert_eq!(cut("a\r\n|# H\r\n|b\r\n", ""), "a\r\n\r\nb\r\n");
        assert_eq!(cut("- item\n|# H\n|body\n", ""), "- item\n\nbody\n");
        assert_eq!(cut("# A\n|## B\n|## C\n", ""), "# A\n## C\n");
        assert_eq!(cut("a\n\n|# H\n\n|body\n", ""), "a\n\nbody\n");
        // To the end.
        assert_eq!(cut("a\n\n|## H\n\nb\n\nc|\n", ""), "a\n\n\n");
        assert_eq!(cut("a\n\n|## H\n\n- b\n- c|\n", ""), "a\n\n\n");
        assert_eq!(cut("a\n\n|## H\n\nb|\n", "x"), "a\n\n## x\n");
    }

    #[test]
    fn an_alert_title_cut() {
        assert_eq!(cut("> |[!NOTE]\n> |a\n", ""), "> a\n");
        assert_eq!(cut("- > |[!NOTE]\n  > |a\n", ""), "- > a\n");
        assert_eq!(cut("> > |[!NOTE]\n> > |a\n", ""), "> > a\n");
        assert_eq!(cut("> |[!NOTE]\n> |- a\n", ""), "> - a\n");
    }

    fn cut(text: &str, typed: &str) -> String {
        let mark = if text.contains('^') { '^' } else { '|' };
        let a = text.find(mark).unwrap();
        let b = text.rfind(mark).unwrap() - 1;
        let mut source = text.replace(mark, "");
        let parsed = parse(&source);
        let pos = |at| parsed.text_pos_at(at).unwrap_or_else(|| parsed.end_pos());
        let ranges = parsed.delete_between(pos(a), pos(b), !typed.is_empty(), source.as_str());
        assert!(ranges.is_sorted_by(|a, b| a.end <= b.start), "{ranges:?}");
        for (i, r) in ranges.into_iter().enumerate().rev() {
            source.replace_range(r, if i == 0 { typed } else { "" });
        }
        source
    }

    #[test]
    fn a_selection_leaves_the_markup_around() {
        assert_eq!(cut("a |b| c\n", ""), "a  c\n");
        assert_eq!(cut("**|b|**\n", "x"), "**x**\n");
        assert_eq!(cut("a **|b|** c\n", ""), "a  c\n");
        assert_eq!(cut("|a **b|** c\n", "x"), "x c\n");
        assert_eq!(cut("|a **b|c** d\n", ""), "**c** d\n");
        assert_eq!(cut("a **b|c** d|e\n", ""), "a **b**e\n");
        assert_eq!(cut("**a|b** c **d|e**\n", ""), "**ae**\n");
        assert_eq!(cut("a|b [c|d](u)\n", ""), "a[d](u)\n");
        assert_eq!(cut("|a [cd](u)| b\n", ""), " b\n");
        assert_eq!(cut("a |&amp; b|c\n", ""), "a c\n");
    }

    #[test]
    fn a_selection_over_blocks() {
        assert_eq!(cut("# a|b\n\nc|d\n\ne\n", ""), "# ad\n\ne\n");
        assert_eq!(cut("- a|b\n- c\n- d|e\n- f\n", "x"), "- axe\n- f\n");
        assert_eq!(cut("# |a\n\nb|\n", "x"), "x");
        // Not into a code block; one that is all selected goes.
        assert_eq!(cut("a|b\n\n```\nc|d\n```\n", ""), "a\n\n```\nd\n```\n");
        assert_eq!(cut("a|b\n\n```\ncd\n```\n\ne|f\n", ""), "af\n");
    }

    #[test]
    #[cfg(feature = "gfm")]
    fn a_selection_over_cells() {
        let table = "| a^b | cd |\n|---|---|\n| e^f | g |\n";
        assert_eq!(cut(table, "x"), "| ax |  |\n|---|---|\n| f | g |\n");
    }

    /// Markup that starts the next line or block is not a marker.
    #[test]
    fn joining_lines_that_start_with_markup() {
        for text in ["**b** c", "*b* c", "`b` c", "[b](u) c", "~~b~~ c", "\\*b c"] {
            for (before, after) in [("a|\n", "a|"), ("> a|\n> ", "> a|"), ("a|\n\n", "a|")] {
                let (text, joined) = (format!("{before}{text}\n"), format!("{after}{text}\n"));
                assert_eq!(del(&text), joined);
            }
        }
        assert_eq!(del("- x|\n- *it* w\n"), "- x|*it* w\n");
        assert_eq!(del("x|\n\n# *it* w\n"), "x|*it* w\n");
        assert_eq!(back("x\n\n*|it* w\n"), "x|*it* w\n");
        assert_eq!(enter("x-|a\n", false), "x-\n\n|a\n");
        assert_eq!(enter("-|a\n", false), "-\n\n|a\n");
    }

    /// (`^` would be the cursor in `key`.)
    #[test]
    #[cfg(feature = "gfm")]
    fn joining_a_footnote() {
        let source = "x[^1]\n\n[^1]: b\n";
        let parsed = parse(source);
        let end = parsed.text_between(TextPos::default(), TextPos::new(1, 0, 0));
        let place = (TextPos::new(0, 0, end.trim_end().len()), 5);
        let edit = parsed.delete_drawn(place, Undrawn::None, true, false, source, |_| true);
        assert_eq!(edit, DrawnEdit::Replace(5..13, String::new()));
    }

    #[test]
    fn joining_lines_of_code() {
        let list = back("- ```\n  a\n\n  |b\n  ```\n");
        assert_eq!(list, "- ```\n  a\n  |b\n  ```\n");
        assert_eq!(back("    a\n\n    |b\n"), "    a\n    |b\n");
        assert_eq!(del("    a\n|\n    b\n"), "    a\n    |b\n");
        assert_eq!(
            back("> ```\n> a\n>\n> |b\n> ```\n"),
            "> ```\n> a\n> |b\n> ```\n"
        );
        assert_eq!(back("```\na\n|b\n```\n"), "```\na|b\n```\n");
    }

    #[test]
    fn headings_that_are_closed() {
        assert_eq!(back("T\n===\n\n|next\n"), "# T|next\n");
        assert_eq!(del("> **T**\n> u|\n> ---\n>\n> n\n"), "> ## **T** u|n\n");
        assert_eq!(back("## T ##\n\n|next\n"), "## T|next\n");
        assert_eq!(back("## C\\# #\n\n|n\n"), "## C\\#|n\n");
        assert_eq!(del("a|\n\n## T ##\n"), "a|T\n");
        assert_eq!(del("a|\n\nT\n===\n"), "a|T\n");
        assert_eq!(del("a|\n===\n\nT\n===\n"), "a|T\n===\n");
        assert_eq!(del("a|\n===\n\n\nb\n"), "a|\n===\n\nb\n");
        assert_eq!(back("a\n===\n\n|"), "a|\n===\n");
        assert_eq!(back("a\n===\n|\nb\n"), "a|\n===\n\nb\n");
        assert_eq!(back("T|\n===\n"), "# |\n");
        assert_eq!(enter("T|\n===\n", false), "T\n===\n\n|");
        assert_eq!(enter("T|\n===\n\nb\n", false), "T\n===\n\n|\nb\n");
        assert_eq!(enter("Ti|t\n===\n", false), "Ti\n===\n\n|t\n");
        assert_eq!(enter("## Ti|t ##\n", false), "## Ti ##\n\n|t\n");
        assert_eq!(enter("|T\n===\n", false), "\n|T\n===\n");
        assert_eq!(cut("a|a\n\n## T|x ##\n", ""), "ax\n");
        assert_eq!(cut("a|a\n===\n\nT|x\n---\n", ""), "ax\n---\n");
    }

    #[test]
    fn an_escaped_character_goes_with_its_backslash() {
        assert_eq!(back("a\\*|b\n"), "a|b\n");
        assert_eq!(del("a|\\*b\n"), "a|b\n");
        assert_eq!(back("a\\\\|*b*\n"), "a|*b*\n");
        assert_eq!(cut("a |\\*b\\*| c\n", ""), "a  c\n");
    }

    #[test]
    #[cfg(feature = "html")]
    fn a_selection_over_tags() {
        assert_eq!(cut("x| <kbd>Ctrl</kbd>| z\n", ""), "x z\n");
        assert_eq!(cut("x |<kbd>K</kbd> y| z\n", ""), "x  z\n");
        assert_eq!(cut("|x <kbd>bo|ld</kbd> z\n", ""), "<kbd>ld</kbd> z\n");
    }

    #[test]
    fn what_is_left_of_bold_stays_bold() {
        assert_eq!(cut("x **|foo| bar** y\n", ""), "x **bar** y\n");
        assert_eq!(cut("**foo |bar|**\n", ""), "**foo**\n");
        assert_eq!(cut("**foo |bar|**\n", "x"), "**foo x**\n");
        assert_eq!(cut("a |b **c| d** e\n", "x"), "a x**d** e\n");
        assert_eq!(cut("**a *b |c|***\n", ""), "**a *b***\n");
    }

    #[test]
    fn a_selection_keeps_what_is_not_drawn() {
        let kept = cut("a|a\n\n[r]: http://x\n\nb|b\n", "");
        assert_eq!(kept, "a\n\n[r]: http://x\n\nb\n");
        let kept = cut("|a\n\n[r]: http://x\n\nb|b\n\nc\n", "x");
        assert_eq!(kept, "x\n\n[r]: http://x\n\nb\n\nc\n");
        let kept = cut("a|a\n\n<!-- c -->\n\nmid\n\nb|b\n", "x");
        assert!(kept.starts_with("ax\n\n<!-- c -->\n"), "{kept:?}");
        assert!(!kept.contains("mid") && kept.ends_with("\nb\n"), "{kept:?}");
    }

    /// Every selection, with the markup at every cursor shown: what is
    /// deleted is in order, apart, and between characters.
    #[test]
    fn every_selection_can_be_deleted() {
        for source in [
            "a|b\n-|-\nx **y**",
            "a|b\n-|-\n[l](u)",
            "a\n\n---\n\n> ![](a)\n> ![](b)\n\n![c](d)\n\n- - -\n",
            "- [ ] </details>\n",
            "T *i*\n===\n\n- a **b c** \\*\n\n[r]: u\n\n> é <kbd>k</kbd>\n> `r`\n\n## x ##\n",
            "a\n\n| a | `b` |\n|---|---|\n| **c** |\n\n```\nx\n\n y\n```\n\nend [l](u)",
        ] {
            let parsed = parse(source);
            let at = |i: &usize| source.is_char_boundary(*i);
            let mut views = vec![parsed.clone()];
            for cursor in (0..=source.len()).filter(at) {
                let shown = parsed.reveal_at(cursor, source);
                views.extend(shown.map(|r| parsed.revealed(&r, source)));
            }
            for view in views {
                let places: Vec<_> = (0..=source.len())
                    .filter(at)
                    .filter_map(|i| view.text_pos_at(i))
                    .collect();
                for (&a, &b) in places
                    .iter()
                    .flat_map(|a| places.iter().map(move |b| (a, b)))
                {
                    if a >= b {
                        continue;
                    }
                    for typed in [false, true] {
                        let ranges = view.delete_between(a, b, typed, source);
                        assert!(
                            ranges.is_sorted_by(|a, b| a.end <= b.start),
                            "{source:?} {a:?} {b:?} {ranges:?}"
                        );
                        assert!(ranges.iter().all(|r| source.get(r.clone()).is_some()));
                    }
                }
            }
        }
    }

    fn write(text: &str, typed: &str) -> String {
        // Two marks: where the text goes, then the cursor in it.
        let done = key(text, |p, pos, cursor, undrawn, source| {
            let (mut new, at) = p
                .write_drawn((pos, cursor), undrawn, typed, source)
                .unwrap_or((typed.to_string(), typed.len()));
            new.insert(at, '@');
            DrawnEdit::Replace(cursor..cursor, new)
        });
        let end = done.find('@').unwrap();
        let (new, rest) = done.split_at(end);
        let (after, rest) = rest[1..].split_once('|').unwrap();
        format!("{new}|{after}{rest}")
    }

    #[test]
    fn typing_on_an_empty_line() {
        assert_eq!(write("- a\n|", "x"), "- a\n\nx|\n");
        assert_eq!(write("a\n\n|\nb\n", "x"), "a\n\nx|\n\nb\n");
        assert_eq!(write("a\n\n|\n\nb\n", "x"), "a\n\nx|\n\nb\n");
        assert_eq!(write("> a\n>\n> |\n", "x"), "> a\n>\n> x|\n");
        assert_eq!(write("> a\n>\n> |\n> b\n", "x"), "> a\n>\n> x|\n>\n> b\n");
        assert_eq!(write("# a\n\n|", "x"), "# a\n\nx|\n");
        assert_eq!(write("|", "x"), "x|");
    }

    #[test]
    #[cfg(feature = "gfm")]
    fn typing_in_a_cell() {
        let cell = |typed| write("| a^ | b |\n|---|---|\n", typed);
        assert_eq!(cell("x"), "| ax| | b |\n|---|---|\n");
        assert_eq!(cell("x|y\nz\n"), "| ax\\|y z| | b |\n|---|---|\n");
        assert_eq!(cell("\\|"), "| a\\|| | b |\n|---|---|\n");
    }

    #[test]
    #[cfg(feature = "gfm")]
    fn typing_in_a_cell_the_row_does_not_have() {
        let typed = |row: &str, cell: usize, text: &str| {
            let head = "| a | b | c |\n|---|---|---|\n";
            let mut source = format!("{head}{row}");
            let parsed = parse(&source);
            let pos = TextPos::new(0, 3 + cell, 0);
            let written = parsed.write_missing_cell(pos, text, source.as_str());
            written.map(|(at, new, cursor)| {
                source.insert_str(at, &new);
                source.insert(at + cursor, '^');
                source[head.len()..].to_string()
            })
        };
        let typed = |row, cell, text| typed(row, cell, text).unwrap_or("there".into());
        assert_eq!(typed("| x |\n| y |\n", 1, "z"), "| x | z^ |\n| y |\n");
        assert_eq!(typed("| x |\n| y |\n", 2, "z"), "| x |  | z^ |\n| y |\n");
        assert_eq!(typed("| x |  \n", 1, "p|q"), "| x | p\\|q^ |  \n");
        assert_eq!(typed("x", 1, "z"), "x | z^");
        assert_eq!(typed("| **x**", 1, "z"), "| **x** | z^ |");
        assert_eq!(typed("| x | |\n", 1, "z"), "there");
        assert_eq!(typed("| x | |\n", 2, "z"), "| x | | z^ |\n");
        assert_eq!(typed("| x |\n", 0, "z"), "there");
    }

    /// The rows drawn after a block, by the lines they are in the source.
    fn rows(text: &str, below: Option<usize>) -> Vec<usize> {
        let lines = parse(text).empty_lines(below, None, text);
        let line = |r: Range<usize>| text[..r.start].matches('\n').count();
        lines.into_iter().map(line).collect()
    }

    #[test]
    fn empty_lines_but_the_first_are_drawn() {
        let none: [usize; 0] = [];
        assert_eq!(rows("a\n\nb\n", Some(0)), none);
        assert_eq!(rows("a\n\n\n \nb\n", Some(0)), [2, 3]);
        assert_eq!(rows("a\n", Some(0)), none);
        assert_eq!(rows("a\n\n\n", Some(0)), [2, 3]);
        assert_eq!(rows("\n\na\n", None), [0, 1]);
        assert_eq!(rows("", None), [0]);
        assert_eq!(rows("> a\n>\n>\n> b\n", Some(0)), [2]);
        assert_eq!(rows("- a\n\n\n- b\n", Some(0)), [2]);
        assert_eq!(rows("```\nx\n```\n\n\nb\n", Some(0)), [4]);
        assert_eq!(rows("    x\n\n\nb\n", Some(0)), [2]);
        // Code not closed takes them.
        assert_eq!(rows("```\nx\n\n\n", Some(0)), none);
        // After a last block of code, a place to go on.
        assert_eq!(rows("```\nx\n```\n", Some(0)), [3]);
        // Around a definition, each run of lines by itself.
        assert_eq!(rows("a\n\n\n[r]: u\n\n\nb\n", Some(0)), [2]);
        assert_eq!(rows("a\n\n\n[r]: u\n\n\nb\n", Some(1)), [5]);
        let text = format!("a{}b", "\n".repeat(5000));
        assert_eq!(rows(&text, Some(0)).len(), MAX_GAP - 1);
    }

    /// Each `Enter` adds one row, each `Backspace` takes one.
    #[test]
    fn enter_and_backspace_by_rows() {
        for text in [
            "a|",
            "a|\n",
            "a|\n\nb\n",
            "a|\n\n\n\nb\n",
            "> a|\n>\n> b\n",
            "# a|\nb\n",
        ] {
            let count = |text: &str| rows(&text.replacen('|', "", 1), Some(0)).len();
            let first = count(text);
            let mut now = text.to_string();
            now = enter(&now, false);
            assert_eq!(count(&now), first + 1, "{now:?}");
            if !text.starts_with('>') {
                for n in 2..4 {
                    now = match enter(&now, false).as_str() {
                        "AsSource" => now.replacen('|', "\n|", 1),
                        new => new.to_string(),
                    };
                    assert_eq!(count(&now), first + n, "{now:?}");
                }
            }
            for n in (first..count(&now)).rev() {
                now = back(&now);
                assert_eq!(count(&now), n, "{now:?}");
            }
            assert_eq!(now.find('|'), text.find('|'), "{now:?}");
        }
    }

    #[test]
    fn deleting_empty_lines() {
        assert_eq!(back("a\n\n\n\n|b\n"), "a\n\n\n|b\n");
        assert_eq!(back("a\n\n\n|b\n"), "a\n\n|b\n");
        assert_eq!(back("> a\n>\n>\n> |b\n"), "> a\n>\n> |b\n");
        assert_eq!(back("\n|a\n"), "|a\n");
        assert_eq!(del("a|\n\n\nb\n"), "a|\n\nb\n");
        assert_eq!(del("a\n\n|\n\nb\n"), "a\n\n|\nb\n");
        assert_eq!(del("a\n\n|\nb\n"), "a\n\n|b\n");
        assert_eq!(del("> a\n>\n> |\n> b\n"), "> a\n>\n> |b\n");
        // The line that keeps them apart stays: only the cursor moves.
        assert_eq!(back("a\n|\nb\n"), "a|\n\nb\n");
        assert_eq!(del("a\n|\nb\n"), "Nothing");
        assert_eq!(back("```\nx\n```\n|"), "```\nx|\n```\n");
        assert_eq!(back("|\na\n"), "Nothing");
    }

    #[test]
    fn enter_at_the_start_of_a_text() {
        assert_eq!(enter("a\n\n|b\n", false), "a\n\n\n|b\n");
        assert_eq!(enter("|b\n", false), "\n|b\n");
        assert_eq!(enter("a\n\n# |b\n", false), "a\n\n\n# |b\n");
        assert_eq!(enter("# a\n|b\n", false), "# a\n\n\n|b\n");
        assert_eq!(enter("> a\n>\n> |b\n", false), "> a\n>\n> \n> |b\n");
    }

    #[test]
    fn empty_lines_of_code() {
        let at = |text: &str| {
            let cursor = text.find('|').unwrap();
            let source = text.replacen('|', "", 1);
            parse(&source).undrawn_at(cursor, source.as_str())
        };
        let tail = |lines, count| Undrawn::Spaces {
            block: 0,
            lines,
            count,
        };
        assert_eq!(at("```\nx\n|"), tail(1, 0));
        assert_eq!(at("```\nx\n|\n```\n"), tail(1, 0));
        assert_eq!(at("```\nx\n\n|\n```\n"), tail(2, 0));
        // These spaces are drawn.
        assert_eq!(at("```\nx\n\n  |\n```\n"), Undrawn::None);
        assert_eq!(at("> ```\n> x\n> |\n> ```\n"), tail(1, 0));
        assert_eq!(at("```\n|"), Undrawn::None);
        assert_eq!(at("```\n\n|"), tail(1, 0));
        assert_eq!(at("```\nx|\n```\n"), Undrawn::None);
        assert_eq!(write("```\nx\n|", "y"), "```\nx\ny|");
        assert_eq!(back("```\nx\n|\n```\n"), "AsSource");
        assert_eq!(back("> ```\n> x\n> |\n> ```\n"), "> ```\n> x|\n> ```\n");
    }

    /// Shown markup is deleted like another text.
    #[test]
    fn editing_shown_markup() {
        let act = |text: &str, forward| {
            let cursor = text.find('|').unwrap();
            let source = text.replacen('|', "", 1);
            let source = source.as_str();
            let parsed = parse(source);
            let reveal = parsed.reveal_at(cursor, source).expect("markup there");
            let parsed = parsed.revealed(&reveal, source);
            let pos = parsed.text_pos_at(cursor).unwrap();
            let undrawn = parsed.undrawn_at(cursor, source);
            let place = (pos, cursor);
            match parsed.delete_drawn(place, undrawn, forward, false, source, |_| true) {
                DrawnEdit::Replace(r, new) => {
                    format!("{}{new}|{}", &source[..r.start], &source[r.end..])
                }
                other => format!("{other:?}"),
            }
        };
        assert_eq!(act("a **b|** c\n", false), "a **|** c\n");
        assert_eq!(act("a **b**| c\n", false), "a **b*| c\n");
        assert_eq!(act("a |**b** c\n", true), "a |*b** c\n");
        assert_eq!(act("a [b](u|) c\n", false), "a [b](|) c\n");
        assert_eq!(act("## |T\n", false), "##|T\n");
        assert_eq!(act("a\n\n|## T\n", false), "a|T\n");
        assert_eq!(act("```r|\nx\n```\n", false), "```|\nx\n```\n");
        assert_eq!(
            act("> ```\n> x\n> |\n> ```\n", false),
            "> ```\n> x|\n> ```\n"
        );
        assert_eq!(act("```\nx\n|\n```\n", false), "```\nx|\n```\n");
    }

    #[test]
    fn undrawn_places() {
        let at = |text: &str| {
            let cursor = text.find('|').unwrap();
            let source = text.replacen('|', "", 1);
            parse(&source).undrawn_at(cursor, source.as_str())
        };
        let line = |below| Undrawn::Line { below };
        let spaces = |block, count| Undrawn::Spaces {
            block,
            lines: 0,
            count,
        };
        assert_eq!(at("a |"), spaces(0, 1));
        assert_eq!(at("- a  |\n- b\n"), spaces(0, 2));
        assert_eq!(at("- a|\n- b\n"), Undrawn::None);
        assert_eq!(at("**a** |\n\nb\n"), spaces(0, 1));
        assert_eq!(at("## a |\n"), spaces(0, 1));
        assert_eq!(at("a\n\n|"), line(Some(0)));
        assert_eq!(at("a\n\n|\n\nb\n"), line(Some(0)));
        assert_eq!(at("> a\n>\n> |\n"), line(Some(0)));
        assert_eq!(at("|"), line(None));
        assert_eq!(at("|\n\na\n"), line(None));
        for text in [
            "a| b",
            "a |b",
            "|a",
            "- |",
            "# |\n",
            "```\n|\n```\n",
            "a **|b**",
        ] {
            assert_eq!(at(text), Undrawn::None, "{text:?}");
        }
        // After `Enter` and its undo, the cursor is back at the text.
        assert_eq!(back("a\n\n|"), "a|\n");
        assert_eq!(back("a\n\n|\nb\n"), "a|\n\nb\n");
    }
}
