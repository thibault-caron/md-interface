//! Starting other programs (the terminal's shell, git, linters...).
//!
//! Use [`command`] instead of `std::process::Command::new`: it removes the
//! environment variables the app set for itself at startup (the GPU driver
//! choice, `app/src/gpu.rs`), so a program started from mdi sees the same
//! environment as one started from the user's own shell.

use std::ffi::OsStr;
use std::process::Command;
use std::sync::OnceLock;

static SET_BY_APP: OnceLock<Vec<&'static str>> = OnceLock::new();

/// Records the variables the app set for itself; called once, at startup.
pub fn set_by_app(vars: Vec<&'static str>) {
    let _ = SET_BY_APP.set(vars);
}

/// Whether the app set any variable for itself.
pub fn app_set_vars() -> bool {
    SET_BY_APP.get().is_some_and(|vars| !vars.is_empty())
}

/// The variables the app set for itself, for programs not started with
/// [`command`].
pub fn vars_of_app() -> &'static [&'static str] {
    SET_BY_APP.get().map_or(&[], Vec::as_slice)
}

/// A [`Command`] for `program`, without the app's own variables.
pub fn command(program: impl AsRef<OsStr>) -> Command {
    let mut command = Command::new(program);
    for var in SET_BY_APP.get().into_iter().flatten() {
        command.env_remove(var);
    }
    command
}
