//! Which blocks the Preview shows: all but those of closed `<details>`
//! sections. The list has one row per shown block, so a long closed section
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

impl Fold {
    fn is_open(&self) -> bool {
        self.choice.unwrap_or(self.section.open)
    }
}

impl Folds {
    /// The folds of a new parse of `blocks` blocks. The user's choices
    /// follow their sections: by their place around `splice`, else (or in
    /// it) by order, if there are as many as before.
    pub(crate) fn updated(
        &self,
        sections: Vec<Section>,
        blocks: usize,
        splice: Option<&Splice>,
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
        let (old_range, new_range) = match splice {
            Some(s) => (s.old.clone(), s.old.start..s.old.start + s.new_count),
            None => (0..self.blocks, 0..blocks),
        };
        let part = |all: &[Fold], blocks: &Range<usize>| -> Range<usize> {
            all.partition_point(|f| f.section.ix < blocks.start)
                ..all.partition_point(|f| f.section.ix < blocks.end)
        };
        let (old_in, new_in) = (
            part(&self.sections, &old_range),
            part(&new.sections, &new_range),
        );
        let mut keep = |old: Range<usize>, new_part: Range<usize>| {
            if old.len() == new_part.len() {
                for (o, n) in old.zip(new_part) {
                    new.sections[n].choice = self.sections[o].choice;
                }
            }
        };
        let new_len = new_in.end + (self.sections.len() - old_in.end);
        keep(0..old_in.start, 0..new_in.start);
        keep(old_in.clone(), new_in.clone());
        keep(old_in.end..self.sections.len(), new_in.end..new_len);
        new.hide();
        new
    }

    /// Fills `hidden` from the closed sections.
    fn hide(&mut self) {
        self.hidden.clear();
        let mut before = 0;
        let mut shown_from = 0;
        for f in &self.sections {
            let blocks = f.section.ix + 1..f.section.end.min(self.blocks);
            // One in a closed section is hidden already.
            if f.is_open() || blocks.is_empty() || f.section.ix < shown_from {
                continue;
            }
            shown_from = blocks.end;
            let len = blocks.len();
            self.hidden.push(Hidden { blocks, before });
            before += len;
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

    /// Whether the section whose title is block `ix` is open.
    pub(crate) fn is_open(&self, ix: usize) -> bool {
        self.find(ix).is_some_and(|i| self.sections[i].is_open())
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
        let blocks = ix + 1..f.section.end.min(self.blocks);
        self.hide();
        Some(blocks)
    }

    /// The outermost closed section that hides block `ix`.
    pub(crate) fn hiding(&self, ix: usize) -> Option<usize> {
        let k = self.hidden.partition_point(|h| h.blocks.end <= ix);
        let h = self.hidden.get(k)?;
        (h.blocks.start <= ix).then(|| h.blocks.start - 1)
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
            let f = f.updated(parsed.sections(), parsed.block_count(), Some(&splice));
            (new, f)
        };
        // Two paragraphs before everything.
        let (text, f) = edit(0, "x\n\ny\n\n", DOC, &f);
        assert!(f.is_open(3) && !f.is_open(5) && !f.is_open(10));
        // Another section before them.
        let (text, f) = edit(0, "<details>\n\n</details>\n\n", &text, &f);
        assert!(!f.is_open(0) && f.is_open(5) && !f.is_open(12));
        // In a title.
        let at = text.find("b\n").unwrap() - 2;
        let (_, f) = edit(at, "<summary>T</summary>", &text, &f);
        assert!(f.is_open(5) && !f.is_open(12));
    }
}
