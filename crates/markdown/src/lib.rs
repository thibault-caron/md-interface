//! Markdown logic with no UI: editing commands, and the parser + flat block
//! model used by the preview, and markdownlint-compatible lint (see
//! `docs/markdown.md`).
//!
//! Sits under the views: `main_area -> mdi_markdown -> mdi_text`. It must
//! not depend on GPUI or `mdi_core`, so other editors (e.g. Zed) can reuse
//! it: see `docs/portability.md`.

pub mod anchor;
mod blocks;
pub mod commands;
pub mod front_matter;
mod incremental;
mod lines;
#[cfg(feature = "lint")]
pub mod lint;
pub mod model;
mod parallel;
mod parse;
pub mod selection;

pub use blocks::BlockRef;
pub use incremental::{Change, Splice, TextSource};
pub use parse::{Parsed, parse};

/// Keeps this crate portable: see `docs/portability.md`.
#[cfg(test)]
mod portability {
    #[test]
    fn only_ui_free_dependencies() {
        let manifest = include_str!("../Cargo.toml");
        let deps = manifest
            .split("[dependencies]")
            .nth(1)
            .and_then(|rest| rest.split("\n[").next())
            .unwrap_or("");
        for line in deps.lines().map(str::trim) {
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let name = line.split(['.', ' ', '=']).next().unwrap();
            assert!(
                ["mdi_text", "pulldown-cmark", "sum_tree", "rayon"].contains(&name),
                "`{name}`: mdi_markdown must stay free of UI crates (docs/portability.md)"
            );
        }
    }
}
