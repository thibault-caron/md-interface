//! The lint problems, or the spelling mistakes, of one tab, as byte ranges in its current text, in a
//! sum tree: each item holds its start relative to the previous item's,
//! so an edit rewrites only the items it touched and the first one after
//! them, whatever their number (O(log n) per edit). A clone shares it all.

use std::cmp::Ordering;
use std::ops::Range;

use sum_tree::{Bias, ContextLessSummary, Dimension, SeekTarget, SumTree};

#[derive(Clone, Default)]
pub(crate) struct Problems {
    tree: SumTree<Item>,
    /// The longest range: one starting this far before a byte may reach it.
    longest: usize,
}

/// One problem.
#[derive(Clone, Debug)]
struct Item {
    /// Bytes from the previous item's start (from 0 for the first).
    lead: usize,
    len: usize,
    /// Index in the run's results.
    ix: usize,
}

impl sum_tree::Item for Item {
    type Summary = Summary;

    fn summary(&self, _: ()) -> Summary {
        Summary {
            lead: self.lead,
            count: 1,
        }
    }
}

/// The items' leads, summed (the start of the last one), and their number.
#[derive(Clone, Debug, Default)]
struct Summary {
    lead: usize,
    count: usize,
}

impl ContextLessSummary for Summary {
    fn zero() -> Self {
        Self::default()
    }

    fn add_summary(&mut self, other: &Self) {
        self.lead += other.lead;
        self.count += other.count;
    }
}

/// A cursor's position: the start of the item before its own (0 at the
/// first).
#[derive(Clone, Copy, Debug, Default)]
struct Pos(usize);

impl Dimension<'_, Summary> for Pos {
    fn zero(_: ()) -> Self {
        Self::default()
    }

    fn add_summary(&mut self, s: &Summary, _: ()) {
        self.0 += s.lead;
    }
}

/// A byte offset. An item "ends" at its own start, so `Bias::Left` stops
/// on the first item starting at or after it, `Bias::Right` on the first
/// starting after it.
struct Offset(usize);

impl SeekTarget<'_, Summary, Pos> for Offset {
    fn cmp(&self, pos: &Pos, _: ()) -> Ordering {
        Ord::cmp(&self.0, &pos.0)
    }
}

impl Problems {
    /// `ranges` sorted by start; each problem's index is its position.
    pub(crate) fn new(ranges: impl IntoIterator<Item = Range<usize>>) -> Self {
        let (mut prev, mut longest) = (0, 0);
        let items = ranges.into_iter().enumerate().map(|(ix, range)| {
            longest = longest.max(range.len());
            let lead = range.start - prev;
            prev = range.start;
            Item {
                lead,
                len: range.len(),
                ix,
            }
        });
        let tree = SumTree::from_iter(items, ());
        Self { tree, longest }
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.tree.is_empty()
    }

    /// How many there are (O(1)).
    pub(crate) fn len(&self) -> usize {
        self.tree.summary().count
    }

    /// The first problem starting after byte `offset`, else the first one
    /// (wraps); with `!forward`, the last one starting before it, else the
    /// last one. O(log n).
    pub(crate) fn next(&self, offset: usize, forward: bool) -> Option<Range<usize>> {
        let mut c = self.tree.cursor::<Pos>(());
        let at = |c: &sum_tree::Cursor<Item, Pos>| {
            let item = c.item()?;
            let start = c.start().0 + item.lead;
            Some(start..start + item.len)
        };
        if forward {
            c.seek(&Offset(offset), Bias::Right);
            if let Some(range) = at(&c) {
                return Some(range);
            }
            c = self.tree.cursor::<Pos>(());
            c.next();
            return at(&c);
        }
        c.seek(&Offset(offset), Bias::Left);
        c.prev();
        if let Some(range) = at(&c) {
            return Some(range);
        }
        c = self.tree.cursor::<Pos>(());
        c.seek(&Offset(usize::MAX), Bias::Left);
        c.prev();
        at(&c)
    }

    /// Bytes `start..old_end` became `start..new_end`: moves the problems
    /// after them and drops those it touched (see [`shift`]). Only those
    /// starting from `start - longest` to `old_end` can be touched; of
    /// those after, only the first one's lead changes.
    pub(crate) fn edit(&mut self, start: usize, old_end: usize, new_end: usize) {
        let mut c = self.tree.cursor::<Pos>(());
        let mut tree = c.slice(&Offset(start.saturating_sub(self.longest)), Bias::Left);
        let mut prev = tree.summary().lead;
        let mut at = prev;
        for item in c.slice(&Offset(old_end), Bias::Right).iter() {
            at += item.lead;
            if let Some(range) = shift(at..at + item.len, start, old_end, new_end) {
                tree.push(
                    Item {
                        lead: range.start - prev,
                        ..item.clone()
                    },
                    (),
                );
                prev = range.start;
            }
        }
        if let Some(first) = c.item() {
            let moved = c.start().0 + first.lead - old_end + new_end;
            tree.push(
                Item {
                    lead: moved - prev,
                    ..first.clone()
                },
                (),
            );
            c.next();
            tree.append(c.suffix(), ());
        }
        drop(c);
        self.tree = tree;
    }

    /// The problems that touch bytes `range` (ends included), in order:
    /// their range in the current text and index.
    pub(crate) fn within(
        &self,
        range: Range<usize>,
    ) -> impl Iterator<Item = (Range<usize>, usize)> {
        let mut c = self.tree.cursor::<Pos>(());
        c.seek(
            &Offset(range.start.saturating_sub(self.longest)),
            Bias::Left,
        );
        std::iter::from_fn(move || {
            let item = c.item()?;
            let start = c.start().0 + item.lead;
            c.next();
            Some((start..start + item.len, item.ix))
        })
        .take_while(move |(r, _)| r.start <= range.end)
        .filter(move |(r, _)| r.end >= range.start)
    }
}

/// `range` after bytes `start..old_end` became `start..new_end`; `None` if
/// the edit touched it (even at an end: typing after trailing spaces fixes
/// them).
fn shift(
    range: Range<usize>,
    start: usize,
    old_end: usize,
    new_end: usize,
) -> Option<Range<usize>> {
    if range.end < start {
        Some(range)
    } else if range.start > old_end {
        let moved = |x: usize| x - old_end + new_end;
        Some(moved(range.start)..moved(range.end))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::{Problems, shift};

    fn all(p: &Problems) -> Vec<(usize, std::ops::Range<usize>)> {
        p.within(0..usize::MAX).map(|(r, ix)| (ix, r)).collect()
    }

    #[test]
    fn next_and_previous_wrap() {
        let p = Problems::new([2..3, 10..12, 10..11, 20..25]);
        assert_eq!(p.len(), 4);
        assert_eq!(p.next(0, true), Some(2..3));
        assert_eq!(p.next(2, true), Some(10..12));
        assert_eq!(p.next(20, true), Some(2..3), "wraps to the first");
        assert_eq!(p.next(21, false), Some(20..25));
        assert_eq!(p.next(20, false), Some(10..11));
        assert_eq!(p.next(2, false), Some(20..25), "wraps to the last");
        assert_eq!(Problems::default().next(5, true), None);
        assert_eq!(Problems::default().len(), 0);
    }

    #[test]
    fn shift_keeps_moves_or_drops() {
        // "ab" inserted at 10.
        assert_eq!(shift(2..5, 10, 10, 12), Some(2..5));
        assert_eq!(shift(20..25, 10, 10, 12), Some(22..27));
        // Bytes 10..20 deleted.
        assert_eq!(shift(30..31, 10, 20, 10), Some(20..21));
        // Touched, inside or at an end.
        assert_eq!(shift(5..10, 10, 10, 12), None);
        assert_eq!(shift(10..15, 10, 10, 12), None);
        assert_eq!(shift(12..14, 10, 20, 10), None);
    }

    #[test]
    fn edits_move_or_drop_the_problems_after_them() {
        // A long one (0..30) that an edit far into it still touches.
        let mut p = Problems::new([0..30, 2..4, 10..12, 40..41, 50..50]);
        // "abc" typed at 20: touches 0..30 only.
        p.edit(20, 20, 23);
        assert_eq!(all(&p), [(1, 2..4), (2, 10..12), (3, 43..44), (4, 53..53)]);
        // 10..12 deleted.
        p.edit(10, 12, 10);
        assert_eq!(all(&p), [(1, 2..4), (3, 41..42), (4, 51..51)]);
        // Before everything.
        p.edit(0, 1, 0);
        assert_eq!(all(&p), [(1, 1..3), (3, 40..41), (4, 50..50)]);
        // After everything.
        p.edit(60, 60, 70);
        assert_eq!(all(&p), [(1, 1..3), (3, 40..41), (4, 50..50)]);
    }

    #[test]
    fn many_edits_match_a_plain_list() {
        let ranges: Vec<_> = (0..2000).map(|i| i * 10..i * 10 + 3).collect();
        let mut p = Problems::new(ranges.clone());
        let mut list: Vec<_> = ranges.into_iter().enumerate().collect();
        for k in 0..300usize {
            // Alternate inserts and deletes all over the text.
            let start = (k * 7919) % 19_000;
            let (old_end, new_end) = if k % 2 == 0 {
                (start, start + 5)
            } else {
                (start + 4, start)
            };
            p.edit(start, old_end, new_end);
            list.retain_mut(|(_, r)| match shift(r.clone(), start, old_end, new_end) {
                Some(moved) => {
                    *r = moved;
                    true
                }
                None => false,
            });
        }
        assert_eq!(all(&p), list);
    }

    #[test]
    fn within_finds_the_problems_touching_a_range() {
        let p = Problems::new([0..30, 2..4, 10..12, 40..41]);
        let found = |r| p.within(r).map(|(_, ix)| ix).collect::<Vec<_>>();
        assert_eq!(found(25..35), [0]);
        assert_eq!(found(5..10), [0, 2]);
        assert_eq!(found(41..50), [3]);
        assert_eq!(found(42..50), Vec::<usize>::new());
    }
}
