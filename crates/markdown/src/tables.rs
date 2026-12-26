//! What a table's source lines hold: for "format table" and the lint.

/// Byte positions of the `|`s that end a cell in `line`: those without a `\`
/// right before (GFM: also in code, and after `\\`).
pub fn pipes(line: &str) -> impl DoubleEndedIterator<Item = usize> + '_ {
    line.match_indices('|')
        .map(|(i, _)| i)
        .filter(|&i| !line[..i].ends_with('\\'))
}

/// [`Width`] of a text alone.
pub fn width(text: &str) -> usize {
    let mut width = Width::default();
    width.add(text);
    width.columns
}

/// Columns a text takes in a fixed-width font: 2 for CJK and emoji, 0 for
/// marks on the letter before.
#[derive(Default)]
pub struct Width {
    pub columns: usize,
    last: usize,
    joined: bool,
}

impl Width {
    pub fn add(&mut self, text: &str) {
        for c in text.chars() {
            let width = match u32::from(c) {
                0x20..=0x7e => 1,
                // An emoji joined to the one before is part of it.
                0x200d => {
                    self.joined = true;
                    continue;
                }
                _ if self.joined => 0,
                // Shown as an emoji.
                0xfe0f => usize::from(self.last == 1),
                0..0x20
                | 0x7f..0xa0
                | 0xad
                | 0x300..=0x36f
                | 0x483..=0x489
                | 0x591..=0x5bd
                | 0x610..=0x61a
                | 0x64b..=0x65f
                | 0x200b..=0x200f
                | 0x20d0..=0x20ff
                | 0xfe00..=0xfe0e
                | 0x1f3fb..=0x1f3ff
                | 0xe0000..=0xe01ef => 0,
                0x1100..=0x115f
                | 0x231a..=0x231b
                | 0x23e9..=0x23ec
                | 0x23f0
                | 0x23f3
                | 0x25fd..=0x25fe
                | 0x2614..=0x2615
                | 0x2648..=0x2653
                | 0x267f
                | 0x2693
                | 0x26a1
                | 0x26aa..=0x26ab
                | 0x26bd..=0x26be
                | 0x26c4..=0x26c5
                | 0x26ce
                | 0x26d4
                | 0x26ea
                | 0x26f2..=0x26f3
                | 0x26f5
                | 0x26fa
                | 0x26fd
                | 0x2705
                | 0x270a..=0x270b
                | 0x2728
                | 0x274c
                | 0x274e
                | 0x2753..=0x2755
                | 0x2757
                | 0x2795..=0x2797
                | 0x27b0
                | 0x27bf
                | 0x2b1b..=0x2b1c
                | 0x2b50
                | 0x2b55
                | 0x2e80..=0x303e
                | 0x3041..=0xa4cf
                | 0xa960..=0xa97f
                | 0xac00..=0xd7a3
                | 0xf900..=0xfaff
                | 0xfe30..=0xfe6f
                | 0xff01..=0xff60
                | 0xffe0..=0xffe6
                | 0x1f004
                | 0x1f0cf
                | 0x1f18e
                | 0x1f191..=0x1f19a
                | 0x1f200..=0x1f320
                | 0x1f32d..=0x1f335
                | 0x1f337..=0x1f37c
                | 0x1f37e..=0x1f393
                | 0x1f3a0..=0x1f3ca
                | 0x1f3cf..=0x1f3d3
                | 0x1f3e0..=0x1f3f0
                | 0x1f3f4
                | 0x1f3f8..=0x1f43e
                | 0x1f440
                | 0x1f442..=0x1f4fc
                | 0x1f4ff..=0x1f53d
                | 0x1f54b..=0x1f567
                | 0x1f57a
                | 0x1f595..=0x1f596
                | 0x1f5a4
                | 0x1f5fb..=0x1f64f
                | 0x1f680..=0x1f6c5
                | 0x1f6cc
                | 0x1f6d0..=0x1f6df
                | 0x1f6eb..=0x1f6ec
                | 0x1f6f4..=0x1f6fc
                | 0x1f7e0..=0x1f7eb
                | 0x1f7f0
                | 0x1f90c..=0x1f9ff
                | 0x1fa70..=0x1faff
                | 0x20000..=0x3fffd => 2,
                _ => 1,
            };
            self.joined = false;
            self.columns += width;
            if width > 0 {
                self.last = width;
            }
        }
    }
}
