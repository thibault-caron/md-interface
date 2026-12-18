use std::{path::PathBuf, rc::Rc};

use gpui_kit::SharedString;

/// Emitted by any view that wants a file opened in the main area
/// (file tree, git panel, ...). The `app` crate routes it.
#[derive(Debug, Clone)]
pub struct OpenFile(pub PathBuf);

/// One heading of a document, for the outline panel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Heading {
    /// 1 to 6.
    pub level: u8,
    /// As shown (markup removed).
    pub text: SharedString,
    /// Byte offset of the heading line in the document.
    pub offset: usize,
}

/// Emitted by the main area when the active document's headings change,
/// or another tab becomes active (empty: no tab, or not markdown).
#[derive(Debug, Clone, Default)]
pub struct OutlineChanged(pub Rc<[Heading]>);

/// Emitted by a panel (the outline) to show this byte offset of the active
/// document: the cursor goes there in Source, the Preview scrolls to it.
#[derive(Debug, Clone, Copy)]
pub struct RevealOffset(pub usize);
