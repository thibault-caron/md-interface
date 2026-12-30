//! Which blocks the view shows: all but those of closed sections
//! (`<details>`, headings). The list has one row per shown block, so a long closed section
//! costs nothing; this maps rows to blocks and back.

use std::ops::Range;

use mdi_markdown::{Section, Splice};

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Folds {
    sections: Vec<Fold>,
    /// The blocks hidden: sorted, apart from each other.
    hidden: Vec<Hidden>,
    blocks: usize,
}

#[derive(Clone, Debug, PartialEq)]
struct Fold {
    section: Section,
    /// The user's choice, over the text's `open`.
    choice: Option<bool>,
}

#[derive(Clone, Debug, PartialEq)]
struct Hidden {
    blocks: Range<usize>,
    /// How many blocks are hidden before these.
    before: usize,
}

/// Where a block is after some splices.
#[derive(Clone)]
enum Place {
    Kept(usize),
    /// Replaced by these blocks.
    Replaced(Range<usize>),
}

impl Place {
    fn after(self, s: &Splice) -> Self {
        let new = s.old.start..s.old.start + s.new_count;
        let moved = |ix: usize| ix - s.old.len() + s.new_count;
        match self {
            Self::Kept(ix) if ix < s.old.start => Self::Kept(ix),
            Self::Kept(ix) if ix >= s.old.end => Self::Kept(moved(ix)),
            Self::Kept(_) => Self::Replaced(new),
            Self::Replaced(r) => {
                let start = match r.start {
                    ix if ix <= s.old.start => ix,
                    ix if ix >= s.old.end => moved(ix),
                    _ => new.start,
                };
                let end = match r.end {
                    ix if ix <= s.old.start => ix,
                    ix if ix >= s.old.end => moved(ix),
                    _ => new.end,
                };
                Self::Replaced(start..end)
            }
        }
    }
}

impl Fold {
    fn is_open(&self) -> bool {
        self.choice.unwrap_or(self.section.open)
    }
}

impl Folds {
    /// The folds of a new parse of `blocks` blocks. The user's choices
    /// follow their sections through `splices`. Those in a replaced part
    /// (all, without splices) go by title from its start and its end, and
    /// between by order, if there are as many as before.
    pub(crate) fn updated(
        &self,
        sections: Vec<Section>,
        blocks: usize,
        splices: Option<&[Splice]>,
    ) -> Self {
        let mut new = Self {
            sections: sections
                .into_iter()
                .map(|section| Fold {
                    section,
                    choice: None,
                })
                .collect(),
            hidden: Vec::new(),
            blocks,
        };
        if self.sections.iter().any(|f| f.choice.is_some()) {
            let all = Place::Replaced(0..blocks);
            let place = |ix: usize| match splices {
                Some(splices) => splices.iter().fold(Place::Kept(ix), Place::after),
                None => all.clone(),
            };
            // Of the replaced ones since the last one kept: the first in
            // `self`, and where they were.
            let (mut old_from, mut part) = (0, 0..0);
            let mut new_from = 0;
            for (o, f) in self.sections.iter().enumerate() {
                match place(f.section.start) {
                    Place::Kept(start) => {
                        new.keep_by_order(new_from, &part, start, &self.sections[old_from..o]);
                        new_from = new.sections.partition_point(|f| f.section.start < start);
                        if new
                            .sections
                            .get(new_from)
                            .is_some_and(|f| f.section.start == start)
                        {
                            new.sections[new_from].choice = f.choice;
                            new_from += 1;
                        }
                        (old_from, part) = (o + 1, 0..0);
                    }
                    Place::Replaced(range) if part.is_empty() => part = range,
                    Place::Replaced(range) => {
                        part = part.start.min(range.start)..part.end.max(range.end);
                    }
                }
            }
            new.keep_by_order(new_from, &part, blocks, &self.sections[old_from..]);
        }
        new.hide();
        new
    }

    /// Gives the choices of `old` to the sections in the blocks `part`
    /// (from the section `from` on, before block `end`): see
    /// [`Self::updated`].
    fn keep_by_order(&mut self, from: usize, part: &Range<usize>, end: usize, old: &[Fold]) {
        let count = |to: usize| self.sections.partition_point(|f| f.section.start < to);
        let start = count(part.start).max(from);
        let range = start..count(part.end.min(end)).max(start);
        let new = &mut self.sections[range];
        let same = |(new, old): &(&mut Fold, &Fold)| {
            new.section.name != 0
                && (new.section.name, new.section.heading)
                    == (old.section.name, old.section.heading)
        };
        let keep = |(new, old): (&mut Fold, &Fold)| new.choice = old.choice;
        let first = new.iter_mut().zip(old).take_while(same).map(keep).count();
        let (new, old) = (&mut new[first..], &old[first..]);
        let ends = new.iter_mut().rev().zip(old.iter().rev());
        let last = ends.take_while(same).map(keep).count();
        let (new_end, old_end) = (new.len() - last, old.len() - last);
        let (new, old) = (&mut new[..new_end], &old[..old_end]);
        if new.len() == old.len() {
            for (new, old) in new.iter_mut().zip(old) {
                if new.section.heading == old.section.heading {
                    new.choice = old.choice;
                }
            }
        }
    }

    /// Fills `hidden` from the closed sections.
    fn hide(&mut self) {
        self.hidden.clear();
        let mut before = 0;
        let mut shown_from = 0;
        for f in &self.sections {
            // One in a closed section is hidden already.
            if f.section.start < shown_from {
                continue;
            }
            let body = f.section.ix + 1..f.section.end.max(f.section.ix + 1);
            let closed = if f.is_open() {
                body.end..body.end
            } else {
                body
            };
            // `<details>` whose title is a block further down.
            for blocks in [f.section.start..f.section.ix, closed] {
                if blocks.is_empty() {
                    continue;
                }
                shown_from = blocks.end;
                let len = blocks.len();
                self.hidden.push(Hidden { blocks, before });
                before += len;
            }
        }
    }

    /// How many rows there are.
    pub(crate) fn rows(&self) -> usize {
        self.row_of(self.blocks)
    }

    /// The row of block `ix`: how many blocks are shown before it.
    pub(crate) fn row_of(&self, ix: usize) -> usize {
        let k = self.hidden.partition_point(|h| h.blocks.start < ix);
        match k.checked_sub(1).map(|k| &self.hidden[k]) {
            Some(h) => ix - h.before - (ix.min(h.blocks.end) - h.blocks.start),
            None => ix,
        }
    }

    /// The block shown in row `row`.
    pub(crate) fn block_of(&self, row: usize) -> usize {
        // The rows before a hidden part: its start less those hidden before.
        let k = self
            .hidden
            .partition_point(|h| h.blocks.start - h.before <= row);
        match k.checked_sub(1).map(|k| &self.hidden[k]) {
            Some(h) => row + h.before + h.blocks.len(),
            None => row,
        }
    }

    pub(crate) fn is_shown(&self, ix: usize) -> bool {
        let k = self.hidden.partition_point(|h| h.blocks.end <= ix);
        self.hidden.get(k).is_none_or(|h| ix < h.blocks.start)
    }

    /// If block `ix` is the title of a section: whether that is open.
    pub(crate) fn is_open(&self, ix: usize) -> Option<bool> {
        self.find(ix).map(|i| self.sections[i].is_open())
    }

    /// Whether block `ix` is a heading that folds what is below.
    pub(crate) fn is_heading(&self, ix: usize) -> bool {
        self.find(ix)
            .is_some_and(|i| self.sections[i].section.heading)
    }

    /// Whether block `ix` is a folded heading. The empty lines below are not
    /// drawn either.
    pub(crate) fn is_folded_heading(&self, ix: usize) -> bool {
        self.is_heading(ix) && self.is_open(ix) == Some(false)
    }

    /// The title of the innermost section block `ix` is in (or is that of).
    pub(crate) fn around(&self, ix: usize) -> Option<usize> {
        let around = |f: &&Fold| (f.section.start..f.section.end).contains(&ix);
        Some(self.sections.iter().rev().find(around)?.section.ix)
    }

    /// Opens all, or closes all but a heading that holds all the others, the
    /// document's title.
    pub(crate) fn set_all(&mut self, open: bool) {
        for f in &mut self.sections {
            f.choice = Some(open);
        }
        if !open {
            let mut outer: Option<(usize, usize)> = None;
            let mut titles = Vec::new();
            for (i, f) in self.sections.iter().enumerate() {
                if !f.section.heading {
                    continue;
                }
                match outer {
                    Some((title, end)) if f.section.start < end => {
                        if titles.last() != Some(&title) {
                            titles.push(title);
                        }
                    }
                    _ => outer = Some((i, f.section.end)),
                }
            }
            if let [title] = titles[..] {
                self.sections[title].choice = Some(true);
            }
        }
        self.hide();
    }

    fn find(&self, ix: usize) -> Option<usize> {
        self.sections
            .binary_search_by_key(&ix, |f| f.section.ix)
            .ok()
    }

    /// Opens or closes the section whose title is block `ix`. Returns its
    /// blocks (the title left out).
    pub(crate) fn toggle(&mut self, ix: usize) -> Option<Range<usize>> {
        let i = self.find(ix)?;
        let f = &mut self.sections[i];
        f.choice = Some(!f.is_open());
        let blocks = ix + 1..f.section.end.max(ix + 1);
        self.hide();
        Some(blocks)
    }

    /// The outermost closed section that hides block `ix`.
    pub(crate) fn hiding(&self, ix: usize) -> Option<usize> {
        let k = self.hidden.partition_point(|h| h.blocks.end <= ix);
        let h = self.hidden.get(k)?;
        // Else it is hidden for good (nothing to show).
        let title = h.blocks.start.checked_sub(1)?;
        (h.blocks.start <= ix && self.is_open(title) == Some(false)).then_some(title)
    }
}

#[cfg(test)]
mod tests {
    use mdi_markdown::{Change, Parsed, parse};

    use super::*;

    fn folds(parsed: &Parsed) -> Folds {
        Folds::default().updated(parsed.sections(), parsed.block_count(), None)
    }

    /// Blocks: 0 a, 1 [2 b, 3 [4 c, 5 end], 6 end], 7 d, 8 (open) [9 e, 10 end].
    const DOC: &str = "a\n\n<details>\n\nb\n\n<details>\n\nc\n\n</details>\n\n</details>\n\nd\n\n<details open>\n\ne\n\n</details>\n";

    fn shown(f: &Folds) -> Vec<usize> {
        let blocks: Vec<_> = (0..f.rows()).map(|r| f.block_of(r)).collect();
        for (row, &ix) in blocks.iter().enumerate() {
            assert_eq!(f.row_of(ix), row);
        }
        let by_ix: Vec<_> = (0..f.blocks).filter(|&ix| f.is_shown(ix)).collect();
        assert_eq!(blocks, by_ix);
        blocks
    }

    #[test]
    fn rows_leave_out_closed_sections() {
        let mut f = folds(&parse(DOC));
        assert_eq!(shown(&f), [0, 1, 7, 8, 9, 10]);
        assert_eq!(f.toggle(1), Some(2..7));
        assert_eq!(shown(&f), [0, 1, 2, 3, 6, 7, 8, 9, 10]);
        f.toggle(3);
        assert_eq!(shown(&f).len(), 11);
        // Closed again: the one inside keeps its state.
        f.toggle(1);
        assert_eq!(shown(&f), [0, 1, 7, 8, 9, 10]);
        f.toggle(8);
        assert_eq!(shown(&f), [0, 1, 7, 8]);
        assert_eq!(
            (f.hiding(4), f.hiding(7), f.hiding(10)),
            (Some(1), None, Some(8))
        );
        assert_eq!(f.toggle(0), None);
    }

    /// `<details>` whose title is a block further down: that is its row.
    #[test]
    fn a_title_further_down() {
        // 0 a, 1 details, 2 (summary), 3 heading, 4 end, 5 b, 6 end, 7 c.
        let text = "a\n\n<details>\n\n<summary>\n\n## T\n\n</summary>\n\nb\n\n</details>\n\nc\n";
        let mut f = folds(&parse(text));
        assert_eq!(shown(&f), [0, 3, 7]);
        assert_eq!(
            (f.hiding(5), f.hiding(1), f.hiding(3)),
            (Some(3), None, None)
        );
        assert_eq!(f.toggle(3), Some(4..8 - 1));
        assert_eq!(shown(&f), [0, 3, 4, 5, 6, 7]);
        // First in the text.
        let f = folds(&parse(&text[3..]));
        assert_eq!(shown(&f), [2, 6]);
        assert_eq!(f.hiding(0), None);
    }

    /// The user's choices follow their sections through an edit.
    #[test]
    fn choices_follow_edits() {
        let mut parsed = parse(DOC);
        let mut f = folds(&parsed);
        f.toggle(1);
        f.toggle(8);
        let mut edit = |at: usize, insert: &str, text: &str, f: &Folds| {
            let mut new = text.to_string();
            new.insert_str(at, insert);
            let mut change = Change::NONE;
            change.note(at, at + insert.len(), new.len());
            let splice = parsed.reparse(new.as_str(), change, usize::MAX).unwrap();
            let f = f.updated(
                parsed.sections(),
                parsed.block_count(),
                Some(std::slice::from_ref(&splice)),
            );
            (new, f)
        };
        // Two paragraphs before everything.
        let (text, f) = edit(0, "x\n\ny\n\n", DOC, &f);
        assert!(
            f.is_open(3) == Some(true)
                && f.is_open(5) == Some(false)
                && f.is_open(10) == Some(false)
        );
        // Another section before them.
        let (text, f) = edit(0, "<details>\n\n</details>\n\n", &text, &f);
        assert!(
            f.is_open(0) == Some(false)
                && f.is_open(5) == Some(true)
                && f.is_open(12) == Some(false)
        );
        // In a title.
        let at = text.find("b\n").unwrap() - 2;
        let (_, f) = edit(at, "<summary>T</summary>", &text, &f);
        assert!(f.is_open(5) == Some(true) && f.is_open(12) == Some(false));
    }

    /// Several edits before the next look at the text.
    #[test]
    fn choices_follow_several_edits() {
        let mut parsed = parse(DOC);
        let mut f = folds(&parsed);
        f.toggle(1);
        f.toggle(8);
        let mut text = DOC.to_string();
        let mut splices = Vec::new();
        // A new section first, then one between the two, then the first
        // of the old ones removed.
        let section = "<details>\n\nnew\n\n</details>\n\n";
        for (at, del, insert) in [
            ("a\n", 0, section),
            ("d\n", 0, section),
            ("<details>\n\nb", 11, ""),
        ] {
            let at = text.find(at).unwrap();
            let old_len = text.len();
            text.replace_range(at..at + del, insert);
            let mut change = Change::NONE;
            change.note(at, at + insert.len(), text.len());
            assert_eq!(text.len(), old_len - del + insert.len());
            splices.push(parsed.reparse(text.as_str(), change, usize::MAX).unwrap());
        }
        let f = f.updated(parsed.sections(), parsed.block_count(), Some(&splices));
        let last = f.sections.last().unwrap();
        assert!(last.section.open && last.choice == Some(false));
        assert!(f.sections[0].choice.is_none(), "the new one");
        assert_eq!(f.sections.iter().filter(|f| f.choice.is_some()).count(), 1);
    }
}
