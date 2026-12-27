//! Editing by what is drawn (Live mode), where markup is hidden: which
//! source bytes `Backspace` deletes, what `Enter` writes. Pure functions on
//! the parse and the text; the editor applies them.

use std::ops::Range;

use crate::{
    Parsed, Side, TextSource,
    model::{Block, BlockKind, Mark, MarkKind},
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

/// The `\n` that ends the line of byte `at`, or the end of the text.
pub(crate) fn line_end(source: &(impl TextSource + ?Sized), at: usize) -> usize {
    (at..source.len())
        .find(|&i| source.byte(i) == Some(b'\n'))
        .unwrap_or(source.len())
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
            match rest.find("]:") {
                Some(end) => end + 2,
                None => return found,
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
        let line = line.trim_start_matches([' ', '\t', '>']);
        let fence = ["```", "~~~"].iter().any(|f| line.starts_with(f))
            && line.bytes().all(|b| b == line.as_bytes()[0]);
        !fence || start <= block.range.start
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
            if end >= source.len() || end >= stop || self.is_open_code(ix, source) {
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

    /// The empty lines Live draws after block `below` (`None`: at the top,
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
                Some(end) if i == 1 && !before.drawn => cut(end..before.range.end),
                _ => cut(before.range.end..line.range.end),
            },
            // It keeps the texts apart: only the cursor goes up.
            None => {
                let end = text_end.or_else(|| {
                    let block = self.block(below?).filter(|b| b.takes_cursor())?;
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
                .marks_in(whole.end..whole.end + 1)
                .find(|u| u.kind == MarkKind::LinkUrl && u.range.start == whole.end);
            whole.end = url.map_or(whole.end, |u| u.range.end);
        }
        Some((whole, content))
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
            for m in self.marks_in(before.clone()) {
                let Some((whole, content)) = self.mark_text(&m, source) else {
                    continue;
                };
                if self.draws(whole.start) {
                    continue; // Shown: a text like another.
                }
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

    /// `range` without the markup of the texts it covers only a part of.
    fn without_half_marks(
        &self,
        range: Range<usize>,
        source: &(impl TextSource + ?Sized),
    ) -> Vec<Range<usize>> {
        let mut kept: Vec<Range<usize>> = Vec::new();
        for m in self.marks_in(range.clone()) {
            let Some((whole, content)) = self.mark_text(&m, source) else {
                continue;
            };
            if (range.start <= whole.start && whole.end <= range.end) || self.draws(whole.start) {
                continue;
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
                self.without_half_marks(self.with_emptied_marks(r, typed, source), source)
            })
        };
        if (a.block, a.cell) == (b.block, b.cell) {
            return part(self.drawn_range(a, b, source));
        }
        let prose = |ix| self.block(ix).is_some_and(|b| is_prose(b.block));
        if prose(a.block) && prose(b.block) {
            let start = self.source_of(a, Side::After);
            let end = self.source_of(b, Side::After);
            return part(start.zip(end).map(|(start, end)| start..end.max(start)));
        }
        let mut out: Vec<Range<usize>> = Vec::new();
        for ix in a.block..=b.block {
            let Some(block) = self.block(ix) else {
                break;
            };
            let cells: Vec<_> = block
                .texts()
                .enumerate()
                .map(|(cell, t)| (cell, selected_range(a, b, ix, cell, t.text.len()), t))
                .collect();
            let all = cells.iter().all(|(_, r, t)| r.len() == t.text.len());
            if a.block != b.block && (all || (a.block < ix && ix < b.block)) {
                out.push(block.range.clone());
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
        out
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
        if let Undrawn::Line { .. } = undrawn {
            let (start, line) = line_before(source, cursor)?;
            let end = line_end(source, cursor);
            let above = start.checked_sub(1).is_some_and(|end| {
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
        // As typed if already escaped.
        let mut out = String::with_capacity(text.len() + 1);
        let mut escaped = cursor > 0 && source.byte(cursor - 1) == Some(b'\\');
        for c in text.trim_end_matches(['\n', '\r']).chars() {
            match c {
                '|' if !escaped => out.push_str("\\|"),
                '\n' => out.push(' '),
                '\r' => {}
                c => out.push(c),
            }
            escaped = c == '\\' && !escaped;
        }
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
                self.drawn_range(from, to, source)
                    .map(|r| self.with_emptied_marks(r, false, source))
            }
            Some(to) if forward => self.join_range(pos, to, source),
            to => self.unmark_range(to, pos, cursor, source),
        };
        match range.filter(|r| !r.is_empty()) {
            Some(range) => DrawnEdit::Replace(range, String::new()),
            None => DrawnEdit::Nothing,
        }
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
                .then(|| DrawnEdit::Replace(end..first.range.end, String::new()));
        }
        let (start, line) = line_before(source, cursor)?;
        if !markers(&line)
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
            end = self.source_of(to, Side::After)?;
        }
        Some(start..end.max(start))
    }

    /// `Backspace` at the start of a text: its last marker (`# `, `- `), or
    /// else what is between it and the text before.
    fn unmark_range(
        &self,
        before: Option<TextPos>,
        pos: TextPos,
        cursor: usize,
        source: &(impl TextSource + ?Sized),
    ) -> Option<Range<usize>> {
        if pos.cell > 0 || !is_prose(self.block(pos.block)?.block) {
            return None;
        }
        let (start, line) = line_before(source, cursor)?;
        if let Some(last) = markers(&line).last() {
            return Some(start + last.start..start + last.end);
        }
        self.join_range(before?, pos, source)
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
        let start = self.written_end(from.block, source)?;
        let (line_start, line) = line_before(source, self.source_of(to, Side::After)?)?;
        let indent = line.len() - line.trim_start().len();
        let mut end = line_start + markers(&line).last().map_or(indent, |m| m.end);
        if let BlockKind::Heading(_) = self.block(to.block)?.kind {
            // Its `# ` if that is drawn.
            while matches!(source.byte(end), Some(b'#' | b' ')) {
                end += 1;
            }
        }
        // Nothing else in between: link definitions, comments.
        let between = source.slice(start..line_start.max(start));
        let empty = between.chars().all(|c| c.is_whitespace() || c == '>');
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
            _ if !is_prose(block.block) => return DrawnEdit::AsSource,
            _ => {}
        }
        // What the lines of this text start with: quote markers, and spaces
        // in place of a list item's marker.
        let mut prefix = String::new();
        let mut at = 0;
        for m in markers(&line) {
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
        let end = line_end(source, cursor);
        let len = block.inlines.text.len();
        if pos.offset == len && end < source.len() && is_empty_line(source, cursor..end) {
            // At the end, a blank line below: it is the one between.
            let next = end + 1..line_end(source, end + 1);
            let same = quoted(&source.slice(next.clone())) == quoted(&prefix);
            if same && is_empty_line(source, next.clone()) {
                return DrawnEdit::Replace(cursor..next.end, text);
            }
        }
        let in_marker = matches!(block.kind, BlockKind::Heading(_))
            && markers(&line)
                .last()
                .is_some_and(|m| m.end == line.len() && line[m.clone()].starts_with('#'));
        if (pos.offset == 0 || in_marker) && len > 0 {
            // At the start: one more line above, its marker stays with it.
            let heading = markers(&line)
                .pop()
                .filter(|m| line[m.clone()].starts_with('#'));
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
        if here.is_none() && line_blank && rest_blank {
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
        // Not into code, over a definition, nor out of a cell.
        assert_eq!(back("```\nx\n```\n\n|b\n"), "Nothing");
        assert_eq!(back("a\n\n[r]: u\n\n|b\n"), "Nothing");
        assert_eq!(back("```\n|x\n```\n"), "Nothing");
        assert_eq!(back("|a\n"), "Nothing");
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
        assert_eq!(rows("a\n\n\n[r]: u\n\n\nb\n", Some(0)), [2, 5]);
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
