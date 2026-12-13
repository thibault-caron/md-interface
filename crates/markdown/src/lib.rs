//! Markdown logic with no UI: editing commands, and the parser + flat block
//! model used by the preview (see `docs/markdown.md`). Lint comes later.
//!
//! Sits between `mdi_core` and the views: `main_area -> mdi_markdown -> mdi_core`.

pub mod commands;
mod incremental;
pub mod model;
mod parse;

pub use incremental::{Change, Splice};
pub use parse::{Parsed, parse};
