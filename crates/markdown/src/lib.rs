//! Markdown logic with no UI: editing commands, and the parser + flat block
//! model used by the views and by lint (`mdi_lint`; see
//! `docs/parser.md`).
//!
//! Sits under the views: `main_area -> mdi_markdown -> mdi_text`. It must
//! not depend on GPUI or `mdi_core`, so other editors (e.g. Zed) can reuse
//! it: see `docs/portability.md`.

pub mod anchor;
mod blocks;
pub mod commands;
mod copy;
mod drawn_edit;
pub mod footnotes;
pub mod front_matter;
mod html;
mod incremental;
mod inline_tags;
pub mod lines;
pub mod link_targets;
pub mod model;
mod parallel;
mod parse;
mod reveal;
pub mod selection;
mod source_map;
mod spoken;
pub mod tables;

pub use blocks::{BlockRef, Definition, Fold};
pub use copy::pasted;
pub use drawn_edit::{DrawnEdit, Undrawn};
pub use html::{Section, Tag, tags};
pub use incremental::{Change, Splice, TextSource};
pub use parse::{Parsed, normalize_label, parse};
pub use reveal::Reveal;
pub use source_map::Side;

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
