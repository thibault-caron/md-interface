use std::path::PathBuf;

/// Emitted by any view that wants a file opened in the main area
/// (file tree, git panel, ...). The `app` crate routes it.
#[derive(Debug, Clone)]
pub struct OpenFile(pub PathBuf);
