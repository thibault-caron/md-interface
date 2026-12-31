use std::{ops::Range, path::PathBuf, rc::Rc};

use futures::future::Shared;
use gpui_kit::{SharedString, Task};

use crate::Transaction;

/// Emitted by any view that wants a file opened in the main area (file tree,
/// search, git panel...). The `app` crate routes it.
#[derive(Debug, Clone)]
pub struct OpenMatch {
    pub path: PathBuf,
    /// The line (from 0) and the bytes to select in it: unlike an offset in
    /// the file, the same with `\r\n` or `\n`. `None`: just the file.
    pub place: Option<(usize, Range<usize>)>,
}

/// Emitted by the file tree once it has renamed a file or a folder: the open
/// files follow.
#[derive(Debug, Clone)]
pub struct FileMoved {
    pub from: PathBuf,
    pub to: PathBuf,
}

/// Emitted by the search panel to change open files, in their editors (so
/// undo works): each file's canonical path and its edits.
#[derive(Debug, Clone)]
pub struct EditOpenFiles(pub Vec<(PathBuf, Transaction)>);

/// Emitted by a panel that began writing files: the app must not end before
/// this does.
#[derive(Clone)]
pub struct Writing(pub Shared<Task<()>>);

/// One heading of a document, for the outline panel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Heading {
    /// 1 to 6.
    pub level: u8,
    /// As shown (markup removed).
    pub text: SharedString,
    /// Byte offset of the heading line in the document.
    pub offset: usize,
    /// Its `#anchor` id: unique in the document, stable while the
    /// headings above keep their text (names it across edits).
    pub id: SharedString,
}

/// Emitted by the main area when the active document's headings change,
/// or another tab becomes active (empty: no tab, or not markdown).
#[derive(Debug, Clone, Default)]
pub struct OutlineChanged {
    /// The document they belong to (`None`: no tab).
    pub path: Option<PathBuf>,
    pub headings: Rc<[Heading]>,
    /// As in [`SectionChanged`].
    pub section: Option<usize>,
    /// The heading whose section was just moved, or has another level.
    pub moved: Option<usize>,
}

/// Emitted by the main area when the cursor (Source) or the scroll position
/// (Visual) goes to another section: its heading, by index in
/// [`OutlineChanged::headings`]. `None`: before the first one.
#[derive(Debug, Clone, Copy)]
pub struct SectionChanged(pub Option<usize>);

/// Emitted by the main area when the user wants a template in the active
/// file: the `app` crate lists them.
#[derive(Debug, Clone, Copy)]
pub struct TemplateWanted;

/// Emitted by a panel (the outline) to show this byte offset of the active
/// document: the cursor goes there in Source, Visual scrolls to it.
#[derive(Debug, Clone, Copy)]
pub struct RevealOffset(pub usize);
