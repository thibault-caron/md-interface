//! Lowest layer of the workspace.
//!
//! Anything here must be usable by every other crate and must **not** know
//! about the app's state (workspace, docks, tabs...). That lives in `mdi_core`.
//!
//! Rule of thumb:
//! - "Is this a generic helper / widget / pure function?" -> `shared`
//! - "Is this about *our* app's state, actions or contracts?" -> `core`

pub mod file_kind;
pub mod jsonc;
pub mod menu;
pub mod path;
pub mod process;
pub mod trash;
pub mod ui;

pub use file_kind::FileKind;
