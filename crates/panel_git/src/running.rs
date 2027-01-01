//! A `git` that can take long, or for ever: it can be stopped.

use std::{
    io::{self, Write as _},
    process::{Child, Command, Stdio},
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver},
    },
    time::Duration,
};

use crate::git::cant_run;

/// Between two looks at whether git has ended.
const LOOK: Duration = Duration::from_millis(25);
/// For the last of what it printed: a program it left in the background (a
/// connection kept open) would keep the output open.
const END: Duration = Duration::from_millis(500);

/// The program going on, to stop it.
#[derive(Default)]
pub struct Running {
    /// Until it has ended: its number may be another program's after.
    child: Mutex<Option<Child>>,
    stopped: AtomicBool,
}

impl Running {
    /// Asks git to end, with all it started. It removes its lock files.
    pub fn stop(&self) {
        self.stopped.store(true, Ordering::Relaxed);
        if let Some(child) = &mut *self.child() {
            #[cfg(unix)]
            // SAFETY: only sends a signal, to the session `alone` began,
            // whose first program has not been waited for.
            unsafe {
                libc::kill(-(child.id() as i32), libc::SIGTERM);
            }
            #[cfg(not(unix))]
            end_all(child);
        }
    }

    fn child(&self) -> MutexGuard<'_, Option<Child>> {
        self.child.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn is_stopped(&self) -> bool {
        self.stopped.load(Ordering::Relaxed)
    }

    /// Runs it with `input`, and returns all it printed, or why it failed.
    pub fn output(&self, command: Command, input: &[u8]) -> Result<String, String> {
        let (well, said) = match self.is_stopped() {
            true => (false, String::new()),
            false => self.run(command, input).map_err(|err| cant_run(&err))?,
        };
        match well {
            true => Ok(said),
            false if self.is_stopped() => Err("Stopped".into()),
            false if said.is_empty() => Err("Git failed, without saying why".into()),
            false => Err(said),
        }
    }

    fn run(&self, mut command: Command, input: &[u8]) -> io::Result<(bool, String)> {
        alone(&mut command);
        command.stdin(Stdio::piped());
        command.stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut child = command.spawn()?;
        let printed = [
            child.stdout.take().map(read_aside),
            child.stderr.take().map(read_aside),
        ];
        let stdin = child.stdin.take();
        *self.child() = Some(child);
        if self.is_stopped() {
            self.stop(); // Asked just before.
        }
        // If git stops before reading it all, its own error says why.
        if let Some(mut stdin) = stdin {
            stdin.write_all(input).ok();
        }
        let status = loop {
            let mut going = self.child();
            if let Some(child) = &mut *going
                && let Some(status) = child.try_wait()?
            {
                *going = None;
                break status;
            }
            drop(going);
            std::thread::sleep(LOOK);
        };
        let printed = printed.into_iter().flatten().map(|printed| {
            let text = printed.all();
            String::from_utf8_lossy(&text).trim().to_string()
        });
        let printed: Vec<_> = printed.filter(|text| !text.is_empty()).collect();
        Ok((status.success(), printed.join("\n")))
    }
}

/// What a program prints, read on a thread of its own.
struct Printed {
    text: Arc<Mutex<Vec<u8>>>,
    /// Closed at the end.
    ended: Receiver<()>,
}

fn read_aside(mut from: impl io::Read + Send + 'static) -> Printed {
    let text = Arc::new(Mutex::new(Vec::new()));
    let (open, ended) = mpsc::channel();
    let to = text.clone();
    std::thread::spawn(move || {
        let _open: mpsc::Sender<()> = open;
        let mut buffer = vec![0; 1 << 16];
        loop {
            match from.read(&mut buffer) {
                Err(err) if err.kind() == io::ErrorKind::Interrupted => {}
                Ok(0) | Err(_) => return,
                Ok(len) => lock(&to).extend_from_slice(&buffer[..len]),
            }
        }
    });
    Printed { text, ended }
}

fn lock(text: &Mutex<Vec<u8>>) -> MutexGuard<'_, Vec<u8>> {
    text.lock().unwrap_or_else(|err| err.into_inner())
}

impl Printed {
    /// All of it, or what there is after `END`.
    fn all(self) -> Vec<u8> {
        self.ended.recv_timeout(END).ok();
        std::mem::take(&mut lock(&self.text))
    }
}

/// Ends it with all it started: `git.exe` alone may only be what starts the
/// real one.
#[cfg(not(unix))]
fn end_all(child: &mut Child) {
    let mut command = shared::process::command("taskkill");
    command.args(["/T", "/F", "/PID", &child.id().to_string()]);
    command.stdin(Stdio::null());
    command.stdout(Stdio::null()).stderr(Stdio::null());
    // Not waited for: this is the UI thread.
    if command.spawn().is_err() {
        child.kill().ok();
    }
}

/// Without the terminal the app may have been started from: `ssh` would ask
/// for a password there, unseen, and wait. It can still open a window.
fn alone(command: &mut Command) {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt as _;
        // SAFETY: `setsid` may be called between `fork` and `exec`.
        unsafe {
            command.pre_exec(|| match libc::setsid() {
                -1 => Err(io::Error::last_os_error()),
                _ => Ok(()),
            });
        }
    }
    #[cfg(not(unix))]
    let _ = command;
}
