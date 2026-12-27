//! [`SharedParse`]: the parse of one text, kept current as it is edited,
//! for every view of that text. The Preview reads it; so can the host (the
//! app colors its Source editor and builds its outline from the same
//! parse), so the text is parsed once, not once per view.

use std::{cell::RefCell, collections::VecDeque, rc::Rc, sync::Arc};

use gpui_kit::*;
use mdi_markdown::{Change, Parsed, Splice, TextSource};

/// Above this many bytes, a parse runs off the UI thread.
const MAX_SYNC_PARSE: usize = 256 * 1024;

/// Splices kept: a view further behind starts over.
const MAX_SPLICES: usize = 1024;

/// The parse of one text. Clones share it. The host notes each edit
/// ([`Self::note_edit`]) and then calls [`Self::sync`].
///
/// A `Parsed` is one shared sum tree: cloning it (or keeping the
/// `Rc<Parsed>` of [`Self::parsed`]) is cheap, and the next re-parse copies
/// only the tree nodes it changes.
#[derive(Clone, Default)]
pub struct SharedParse(Rc<RefCell<State>>);

/// The text of a parse.
pub(crate) type Source = Arc<dyn TextSource + Send + Sync>;

struct State {
    parsed: Rc<Parsed>,
    /// The text it is of; the host may have a newer one.
    source: Source,
    /// Bumped each time `parsed` changes; 0 until the first parse is done.
    version: u64,
    /// The last version whose headings (levels, texts, ids) may differ
    /// from the version before: a whole parse, or a re-parse that touched
    /// a heading.
    headings_version: u64,
    /// The re-parses around edits since the last whole parse: how the
    /// blocks of each version became the next one's.
    splices: VecDeque<Step>,
    /// The version the first of them starts from.
    oldest: u64,
    /// Edits since the text `parsed` came from (or since the text handed to
    /// the running parse).
    change: Change,
    /// A whole-text parse is running; its result replaces `parsed`.
    parsing: Option<Task<()>>,
}

/// The versions up to `to` (from the step before) came by this same splice:
/// typing in a paragraph replaces it by itself at each key.
struct Step {
    to: u64,
    splice: Splice,
}

impl Default for State {
    fn default() -> Self {
        Self {
            parsed: Rc::default(),
            source: Arc::new(String::new()),
            version: 0,
            headings_version: 0,
            splices: VecDeque::new(),
            oldest: 0,
            change: Change::NONE,
            parsing: None,
        }
    }
}

impl State {
    /// A whole parse is in: it replaces the old one.
    fn replace(&mut self, parsed: Parsed, source: Source) {
        self.parsed = Rc::new(parsed);
        self.source = source;
        self.version += 1;
        self.headings_version = self.version;
        self.splices.clear();
        self.oldest = self.version;
    }

    /// `splice` made the current version.
    fn push_splice(&mut self, splice: Splice) {
        let in_place = splice.old.len() == splice.new_count;
        match self.splices.back_mut() {
            // Moves no other block: once or many times is the same.
            Some(last)
                if in_place
                    && last.splice.old == splice.old
                    && last.splice.new_count == splice.new_count =>
            {
                last.to = self.version;
            }
            _ => self.splices.push_back(Step {
                to: self.version,
                splice,
            }),
        }
        if self.splices.len() > MAX_SPLICES
            && let Some(step) = self.splices.pop_front()
        {
            self.oldest = step.to;
        }
    }
}

impl SharedParse {
    /// Changes each time the parse does; 0 until the first parse is done.
    pub fn version(&self) -> u64 {
        self.0.borrow().version
    }

    /// The last version whose headings may differ from the one before.
    /// Headings read at version `v >= headings_version()` are current except
    /// for their offsets (an edit before a heading moves it).
    pub fn headings_version(&self) -> u64 {
        self.0.borrow().headings_version
    }

    /// The latest parse (empty before the first one; behind the text while
    /// a whole parse runs).
    pub fn parsed(&self) -> Rc<Parsed> {
        self.0.borrow().parsed.clone()
    }

    /// A copy of the parse (cheap: one shared tree) if it matches the
    /// text: done, no edit since, no whole parse running. For work off the
    /// UI thread on the same text (lint).
    pub fn current(&self) -> Option<Parsed> {
        self.is_current().then(|| (*self.0.borrow().parsed).clone())
    }

    /// Whether the parse matches the text.
    pub fn is_current(&self) -> bool {
        let s = self.0.borrow();
        s.version > 0 && s.parsing.is_none() && s.change.is_none()
    }

    /// The text [`Self::parsed`] is of.
    pub(crate) fn source(&self) -> Source {
        self.0.borrow().source.clone()
    }

    /// Reads the latest parse without cloning it.
    pub fn read<R>(&self, f: impl FnOnce(&Parsed) -> R) -> R {
        f(&self.0.borrow().parsed)
    }

    /// The splices that turn the blocks of version `from` into the current
    /// ones, in order. `None` after a whole parse, or too many edits.
    pub(crate) fn splices_from(&self, from: u64) -> Option<Vec<Splice>> {
        let s = self.0.borrow();
        if !(s.oldest..s.version).contains(&from) {
            return None;
        }
        let first = s.splices.partition_point(|step| step.to <= from);
        let steps = s.splices.range(first..);
        Some(steps.map(|step| step.splice.clone()).collect())
    }

    /// The text changed: bytes `start..old end` became `start..new_end`,
    /// and the text is now `len` bytes long.
    pub fn note_edit(&self, start: usize, new_end: usize, len: usize) {
        self.0.borrow_mut().change.note(start, new_end, len);
    }

    /// Brings the parse up to date with `text`: re-parses around the edits
    /// on the UI thread, or parses the whole text off it (the old parse
    /// stays meanwhile). Returns true if the parse changed now. When a
    /// whole parse was started instead, `done` runs on the UI thread once
    /// it is in: call `sync` again then, for the edits made meanwhile.
    ///
    /// `text` can be a cheap snapshot (a rope): a re-parse reads only the
    /// window around the edits, and a whole parse copies it to a string off
    /// the UI thread. It is kept as long as its parse.
    pub fn sync(
        &self,
        text: impl TextSource + Send + Sync + 'static,
        cx: &mut App,
        done: impl FnOnce(&mut App) + 'static,
    ) -> bool {
        let mut s = self.0.borrow_mut();
        let ready = s.version > 0;
        if s.parsing.is_some() || (ready && s.change.is_none()) {
            return false;
        }
        let len = text.len();
        let text: Source = Arc::new(text);
        if ready {
            let change = std::mem::replace(&mut s.change, Change::NONE);
            if let Some(splice) =
                Rc::make_mut(&mut s.parsed).reparse(&*text, change, MAX_SYNC_PARSE)
            {
                s.version += 1;
                s.source = text;
                if splice.headings {
                    s.headings_version = s.version;
                }
                s.push_splice(splice);
                return true;
            }
        } else if len <= MAX_SYNC_PARSE {
            let parsed = mdi_markdown::parse(&text.slice(0..len));
            s.replace(parsed, text);
            s.change = Change::NONE;
            return true;
        }
        s.change = Change::NONE;
        let parsed = cx.background_spawn(async move {
            let parsed = mdi_markdown::parse(&text.slice(0..len));
            (parsed, text)
        });
        let weak = Rc::downgrade(&self.0);
        s.parsing = Some(cx.spawn(async move |cx| {
            let (parsed, text) = parsed.await;
            let Some(state) = weak.upgrade() else {
                return;
            };
            {
                let mut s = state.borrow_mut();
                s.replace(parsed, text);
                s.parsing = None;
            }
            cx.update(done);
        }));
        false
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::Cell, rc::Rc};

    use gpui_kit::TestAppContext;

    use super::SharedParse;

    fn headings(parse: &SharedParse) -> usize {
        parse.read(|p| p.headings().count())
    }

    #[gpui_kit::test]
    fn small_text_parses_at_once_then_splices(cx: &mut TestAppContext) {
        let parse = SharedParse::default();
        cx.update(|cx| {
            assert!(parse.sync("# A\n\n".to_string(), cx, |_| panic!()));
            assert_eq!((parse.version(), headings(&parse)), (1, 1));
            // Nothing new: nothing to do.
            assert!(!parse.sync("# A\n\n".to_string(), cx, |_| panic!()));
            parse.note_edit(5, 9, 9);
            assert!(parse.sync("# A\n\n# B\n".to_string(), cx, |_| panic!()));
            assert_eq!((parse.version(), headings(&parse)), (2, 2));
            assert_eq!(parse.splices_from(1).unwrap().len(), 1);
            assert!(parse.splices_from(0).is_none());
            assert_eq!(parse.headings_version(), 2, "a heading was added");
            // A paragraph after it (the window starts at the heading).
            parse.note_edit(9, 15, 15);
            assert!(parse.sync("# A\n\n# B\n\npara\n".to_string(), cx, |_| panic!()));
            assert_eq!(parse.headings_version(), 3);
            // Typing in that paragraph: no heading touched.
            parse.note_edit(12, 13, 16);
            assert!(parse.sync("# A\n\n# B\n\npaxra\n".to_string(), cx, |_| panic!()));
            assert_eq!((parse.version(), parse.headings_version()), (4, 3));
            // Once more: the same splice, kept once.
            parse.note_edit(12, 13, 17);
            assert!(parse.sync("# A\n\n# B\n\npayxra\n".to_string(), cx, |_| panic!()));
            assert_eq!(parse.splices_from(1).unwrap().len(), 3);
            assert_eq!(parse.splices_from(3).unwrap().len(), 1);
            assert_eq!(parse.splices_from(4).unwrap().len(), 1);
            assert!(parse.splices_from(5).is_none(), "current");
        });
    }

    #[gpui_kit::test]
    fn big_text_parses_off_the_ui_thread(cx: &mut TestAppContext) {
        let text = "# H\n\n".repeat(60_000); // 300 KB
        let parse = SharedParse::default();
        let done = Rc::new(Cell::new(false));
        cx.update(|cx| {
            let (t, d) = (text.clone(), done.clone());
            assert!(!parse.sync(t, cx, move |_| d.set(true)));
            // An edit while it runs: noted, synced once it is in.
            parse.note_edit(0, 0, text.len());
            assert!(!parse.sync(text.clone(), cx, |_| {}));
        });
        cx.run_until_parked();
        assert!(done.get());
        assert_eq!((parse.version(), headings(&parse)), (1, 60_000));
        cx.update(|cx| {
            let t = text.clone();
            assert!(parse.sync(t, cx, |_| panic!()));
        });
        assert_eq!(parse.version(), 2);
    }
}
