//! Starting other programs (the terminal's shell, git, linters...).
//!
//! Use [`command`] instead of `std::process::Command::new`: it removes the
//! environment variables the app set for itself at startup (the GPU driver
//! choice, `app/src/gpu.rs`), so a program started from mdi sees the same
//! environment as one started from the user's own shell.

use std::ffi::OsStr;
use std::path::Path;
use std::process::Command;
use std::sync::OnceLock;

use gpui_kit::App;

static SET_BY_APP: OnceLock<Vec<&'static str>> = OnceLock::new();

/// Records the variables the app set for itself; called once, at startup.
pub fn set_by_app(vars: Vec<&'static str>) {
    let _ = SET_BY_APP.set(vars);
}

/// The variables the app set for itself, for programs not started with
/// [`command`].
pub fn vars_of_app() -> &'static [&'static str] {
    SET_BY_APP.get().map_or(&[], Vec::as_slice)
}

/// A [`Command`] for `program`, without the app's own variables, nor a console
/// window on Windows.
pub fn command(program: impl AsRef<OsStr>) -> Command {
    let mut command = Command::new(program);
    for var in SET_BY_APP.get().into_iter().flatten() {
        command.env_remove(var);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}

/// Opens a file in the system's default app for it.
///
/// On Linux, not with GPUI's `cx.open_with_system`: its `xdg-open` inherits
/// the app's own variables, and an app started without OpenGL may show no
/// window at all (calibre's viewer). To remove with `app/src/gpu.rs`
/// (`docs/gpui-kit.md`).
#[cfg(target_os = "linux")]
pub fn open_with_system(path: &Path, cx: &App) {
    let mut open = command("xdg-open");
    open.arg(path);
    if let Some(environment) = cx.graphical_environment() {
        environment.apply_to(&mut open);
    }
    cx.background_executor()
        .spawn(async move {
            match open.status() {
                Ok(status) if status.success() => {}
                Ok(status) => eprintln!("mdi: xdg-open failed: {status}"),
                Err(error) => eprintln!("mdi: can't start xdg-open: {error}"),
            }
        })
        .detach();
}

/// Opens a file in the system's default app for it.
#[cfg(not(target_os = "linux"))]
pub fn open_with_system(path: &Path, cx: &App) {
    cx.open_with_system(path);
}
