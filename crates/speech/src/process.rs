//! The process of an engine: one at a time, ended from another thread.

use std::io::{BufReader, Error, ErrorKind, Result};
use std::process::{Child, ChildStdin, ChildStdout, Command, ExitStatus, Stdio};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

#[derive(Default)]
struct State {
    child: Option<Child>,
    stopped: bool,
}

#[derive(Default)]
pub(crate) struct Process(Mutex<State>);

impl Process {
    /// What a thread that panicked left is still good to stop.
    fn lock(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Runs `command` in place of the one before, which is ended.
    pub(crate) fn start(
        &self,
        command: &mut Command,
    ) -> Result<(ChildStdin, BufReader<ChildStdout>)> {
        command.stdin(Stdio::piped()).stdout(Stdio::piped());
        // To end it with all it starts: a shell's command may be several.
        #[cfg(unix)]
        std::os::unix::process::CommandExt::process_group(command, 0);
        #[cfg(windows)]
        {
            // No console window.
            use std::os::windows::process::CommandExt as _;
            command.creation_flags(0x0800_0000);
        }
        self.end();
        let mut child = command.spawn()?;
        let pipes = child.stdin.take().zip(child.stdout.take());
        let mut state = self.lock();
        // Stopped while it started.
        if state.stopped {
            kill(&mut child);
        }
        state.child = Some(child);
        let (input, output) = pipes.ok_or_else(|| Error::other("no pipes"))?;
        Ok((input, BufReader::new(output)))
    }

    /// Ends the one that runs, if any; another can start.
    pub(crate) fn end(&self) {
        if let Some(mut child) = self.lock().child.take() {
            kill(&mut child);
            child.wait().ok();
        }
    }

    /// Ends it, and any started later. Does not wait.
    pub(crate) fn stop(&self) {
        let mut state = self.lock();
        state.stopped = true;
        if let Some(child) = &mut state.child {
            kill(child);
        }
    }

    pub(crate) fn is_stopped(&self) -> bool {
        self.lock().stopped
    }

    /// Waits for it to end by itself, or by [`Self::stop`]. An error if it
    /// failed.
    pub(crate) fn wait(&self) -> Result<()> {
        let status: ExitStatus = loop {
            let mut state = self.lock();
            let running = state.child.as_mut().ok_or(ErrorKind::NotFound)?;
            if let Some(status) = running.try_wait()? {
                // Its number may be another's from now on.
                state.child = None;
                break status;
            }
            drop(state);
            // Not long: its output has ended.
            std::thread::sleep(Duration::from_millis(2));
        };
        match status.success() {
            true => Ok(()),
            false => Err(Error::other(status.to_string())),
        }
    }
}

/// Ends a process with all it started, without waiting.
fn kill(process: &mut Child) {
    // SAFETY: no memory involved. It leads its group, and its number is still
    // its own: it was not waited for.
    #[cfg(unix)]
    unsafe {
        libc::kill(-(process.id() as i32), libc::SIGKILL);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        let mut command = Command::new("taskkill");
        command.args(["/T", "/F", "/PID", &process.id().to_string()]);
        // No console window.
        if command.creation_flags(0x0800_0000).spawn().is_err() {
            process.kill().ok();
        }
    }
}
