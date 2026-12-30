//! The editor's rope as a `TextSource` for the markdown re-parse, so a key
//! press reads only the re-parsed window instead of copying the whole
//! text (docs/performance.md, fix 2).

use std::{borrow::Cow, ops::Range};

use gpui_kit::component::input::{Rope, RopeExt as _};
use mdi_markdown::TextSource;

/// A snapshot of the text (cloning a rope is cheap: it shares its nodes).
pub(crate) struct RopeText(pub Rope);

impl TextSource for RopeText {
    fn len(&self) -> usize {
        self.0.len()
    }

    fn byte(&self, pos: usize) -> Option<u8> {
        self.0.get_byte(pos)
    }

    /// Borrowed when the range lies in one chunk of the rope.
    fn slice(&self, range: Range<usize>) -> Cow<'_, str> {
        self.0.slice(range).into()
    }

    fn line_of(&self, pos: usize) -> usize {
        self.0.offset_to_point(pos.min(self.0.len())).row
    }
}

/// Compared at once from the end.
const BLOCK: usize = 64 * 1024;

/// What differs between two texts: the bytes `start..old_end` of `old` are
/// `start..new_end` of `new`. `None`: nothing.
pub(crate) fn changed(old: &Rope, new: &Rope) -> Option<(usize, usize, usize)> {
    let least = old.len().min(new.len());
    let same = |old_at: Range<usize>, new_at: Range<usize>| {
        // An error: not between two characters.
        match (old.try_slice(old_at), new.try_slice(new_at)) {
            (Ok(a), Ok(b)) => a == b,
            _ => false,
        }
    };
    // The bytes alike: by blocks, then one by one in the block that differs.
    let common =
        |most: usize, block: &dyn Fn(Range<usize>) -> bool, byte: &dyn Fn(usize) -> bool| {
            let mut len = 0;
            while len < most {
                let next = (len + BLOCK).min(most);
                if !block(len..next) {
                    // Also a block that starts or ends inside a character.
                    while len < next && byte(len) {
                        len += 1;
                    }
                    if len < next {
                        break;
                    }
                }
                len = next;
            }
            len
        };
    let mut start = common(least, &|r| same(r.clone(), r), &|i| {
        old.get_byte(i) == new.get_byte(i)
    });
    if start == least && old.len() == new.len() {
        return None;
    }
    let inside = |text: &Rope, at| text.get_byte(at).is_some_and(|b| b & 0xC0 == 0x80);
    while inside(old, start) || inside(new, start) {
        start -= 1;
    }
    let from_end = |text: &Rope, r: Range<usize>| text.len() - r.end..text.len() - r.start;
    let mut tail = common(
        least - start,
        &|r| same(from_end(old, r.clone()), from_end(new, r)),
        &|i| old.get_byte(old.len() - 1 - i) == new.get_byte(new.len() - 1 - i),
    );
    while inside(old, old.len() - tail) || inside(new, new.len() - tail) {
        tail -= 1;
    }
    Some((start, old.len() - tail, new.len() - tail))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines() {
        let text = "a\né\n\nb";
        let rope = RopeText(Rope::from(text));
        for (at, _) in text.char_indices().chain([(text.len(), ' ')]) {
            assert_eq!(rope.line_of(at), text.line_of(at), "{at}");
        }
    }

    #[test]
    fn what_changed() {
        let diff = |a: &str, b: &str| changed(&Rope::from(a), &Rope::from(b));
        assert_eq!(diff("abc", "abc"), None);
        assert_eq!(diff("", "x"), Some((0, 0, 1)));
        assert_eq!(diff("abc", "abxc"), Some((2, 2, 3)));
        assert_eq!(diff("aa", "aaa"), Some((2, 2, 3)));
        assert_eq!(diff("abc", "ac"), Some((1, 2, 1)));
        // Whole characters: `é` and `è` start alike, `é` and `ĩ` end alike.
        assert_eq!(diff("aéb", "aèb"), Some((1, 3, 3)));
        assert_eq!(diff("aéb", "aĩb"), Some((1, 3, 3)));
        for at in [0, 1, BLOCK - 1, BLOCK, BLOCK * 2 + 7, BLOCK * 3] {
            let old = "é".repeat(BLOCK * 2);
            let at = at / 2 * 2;
            let mut new = old.clone();
            new.insert(at, '^');
            assert_eq!(diff(&old, &new), Some((at, at, at + 1)));
            assert_eq!(diff(&new, &old), Some((at, at + 1, at)));
        }
    }
}
