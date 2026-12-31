//! The system's trash. The only place that uses this library: it works, but
//! its author stopped it, so it may be changed for another.

use std::path::Path;

/// Moves a file or a folder to the trash. Another in the tests.
pub type ToTrash = fn(&Path) -> Result<(), String>;

pub fn to_trash(path: &Path) -> Result<(), String> {
    trash::delete(path).map_err(|err| err.to_string())
}
