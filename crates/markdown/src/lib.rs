//! Markdown logic with no UI. Today: editing commands. Later: the parser,
//! the block model shared by Preview and Live, and lint (see
//! `docs/markdown.md`).
//!
//! Sits between `mdi_core` and the views: `main_area -> mdi_markdown -> mdi_core`.

pub mod commands;
