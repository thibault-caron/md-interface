//! The editor's rope as a `TextSource` for the markdown re-parse, so a key
//! press reads only the re-parsed window instead of copying the whole
//! text (docs/performance.md, fix 2).

use std::{borrow::Cow, ops::Range};

use gpui_kit::component::input::Rope;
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
}
