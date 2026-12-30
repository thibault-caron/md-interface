//! A shell and what its terminal holds: `alacritty_terminal` runs both, on a
//! thread of its own.

#[cfg(unix)]
use std::io::ErrorKind;
use std::{borrow::Cow, collections::HashMap, io, path::Path, sync::Arc};

use alacritty_terminal::{
    Term,
    event::{Event, EventListener, WindowSize},
    event_loop::{EventLoop, EventLoopSender, Msg},
    grid::Dimensions,
    sync::FairMutex,
    term, tty,
};
use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};

/// Lines kept above the screen.
const HISTORY: usize = 10_000;
/// How long a shell closed can take to end.
#[cfg(unix)]
const DRAIN: std::time::Duration = std::time::Duration::from_secs(10);

/// Sends the terminal's events to the panel.
#[derive(Clone)]
pub struct Listener(UnboundedSender<Event>);

impl EventListener for Listener {
    fn send_event(&self, event: Event) {
        // The panel is gone: nobody to tell.
        self.0.unbounded_send(event).ok();
    }
}

/// The screen, in cells of so many pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Screen {
    pub columns: u16,
    pub lines: u16,
    pub cell: (u16, u16),
}

impl Dimensions for Screen {
    fn total_lines(&self) -> usize {
        self.screen_lines()
    }

    fn screen_lines(&self) -> usize {
        self.lines.into()
    }

    fn columns(&self) -> usize {
        self.columns.into()
    }
}

impl From<Screen> for WindowSize {
    fn from(screen: Screen) -> Self {
        Self {
            num_lines: screen.lines,
            num_cols: screen.columns,
            cell_width: screen.cell.0,
            cell_height: screen.cell.1,
        }
    }
}

/// Whether the shell has ended, and all it printed is there: not yet at
/// `ChildExit`.
pub fn has_ended(event: &Event) -> bool {
    matches!(event, Event::Exit)
}

/// Dropping it ends the shell.
pub struct Shell {
    pub term: Arc<FairMutex<Term<Listener>>>,
    loop_: EventLoopSender,
    pub screen: Screen,
    /// The terminal's file and the shell's process: to know what runs.
    #[cfg(unix)]
    process: (std::fs::File, u32),
}

impl Shell {
    /// Starts the user's shell in `folder`, or `program` with its arguments.
    pub fn start(
        folder: &Path,
        program: Option<(String, Vec<String>)>,
        screen: Screen,
    ) -> io::Result<(Self, UnboundedReceiver<Event>)> {
        let (events, receiver) = unbounded();
        let listener = Listener(events);
        let env = [
            // What most programs know, with all colors.
            ("TERM", "xterm-256color"),
            ("COLORTERM", "truecolor"),
            ("TERM_PROGRAM", "mdi"),
        ];
        let options = tty::Options {
            shell: program
                .or_else(user_shell)
                .map(|(program, args)| tty::Shell::new(program, args)),
            working_directory: Some(folder.to_path_buf()),
            drain_on_exit: true,
            env: HashMap::from(env.map(|(k, v)| (k.to_string(), v.to_string()))),
            #[cfg(windows)]
            escape_args: true,
        };
        let pty = tty::new(&options, screen.into(), 0)?;
        #[cfg(unix)]
        let process = (pty.file().try_clone()?, pty.child().id());
        let config = term::Config {
            scrolling_history: HISTORY,
            kitty_keyboard: true,
            ..Default::default()
        };
        let term = Term::new(config, &screen, listener.clone());
        let term = Arc::new(FairMutex::new(term));
        let event_loop = EventLoop::new(term.clone(), listener, pty, true, false)?;
        let loop_ = event_loop.channel();
        event_loop.spawn();
        let shell = Self {
            term,
            loop_,
            screen,
            #[cfg(unix)]
            process,
        };
        Ok((shell, receiver))
    }

    /// Sends what is typed. Nothing once the shell ended.
    pub fn write(&self, bytes: impl Into<Cow<'static, [u8]>>) {
        let bytes = bytes.into();
        if !bytes.is_empty() {
            self.loop_.send(Msg::Input(bytes)).ok();
        }
    }

    /// The folder the shell is in. Only Linux tells.
    pub fn folder(&self) -> Option<std::path::PathBuf> {
        #[cfg(target_os = "linux")]
        return std::fs::read_link(format!("/proc/{}/cwd", self.process.1)).ok();
        #[cfg(not(target_os = "linux"))]
        None
    }

    /// The name of the program the shell runs and waits for. Windows doesn't
    /// tell.
    pub fn running(&self) -> Option<String> {
        #[cfg(unix)]
        {
            use std::os::fd::AsRawFd as _;
            let (file, shell) = &self.process;
            // SAFETY: only asks, about a file open as long as `file` lives.
            let group = unsafe { libc::tcgetpgrp(file.as_raw_fd()) };
            // The first program of a pipe leads its group.
            let group = u32::try_from(group).ok().filter(|g| *g > 0 && g != shell)?;
            let name = std::fs::read_to_string(format!("/proc/{group}/comm"));
            let name = name.map(|name| name.trim().to_string()).unwrap_or_default();
            Some(match name.is_empty() {
                true => "A program".into(),
                false => name,
            })
        }
        #[cfg(not(unix))]
        None
    }

    pub fn resize(&mut self, screen: Screen) {
        if self.screen != screen {
            self.screen = screen;
            // First: told, a program draws for the new size at once.
            self.term.lock().resize(screen);
            self.loop_.send(Msg::Resize(screen.into())).ok();
        }
    }
}

impl Drop for Shell {
    fn drop(&mut self) {
        // The thread then tells the shell, and waits for it to end.
        self.loop_.send(Msg::Shutdown).ok();
        #[cfg(unix)]
        if let Ok(file) = self.process.0.try_clone() {
            let term = Arc::downgrade(&self.term);
            // The thread drops its terminal after the shell has ended.
            let ended = move || term.strong_count() == 0;
            let drain = move || drain(file, ended);
            std::thread::Builder::new()
                .name("PTY drain".into())
                .spawn(drain)
                .ok();
        }
    }
}

/// Reads what is still printed, for nobody, until the shell has `ended`: with
/// no one to read it, a program that prints a lot blocks, and fish and zsh
/// never end.
#[cfg(unix)]
fn drain(mut file: std::fs::File, ended: impl Fn() -> bool) {
    use std::{io::Read as _, os::fd::AsRawFd as _, time::Instant};

    // A shell that won't end is left alone after a while.
    let start = Instant::now();
    let mut buffer = vec![0; 1 << 16];
    while !ended() && start.elapsed() < DRAIN {
        let mut poll = libc::pollfd {
            fd: file.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        };
        // SAFETY: one entry, about a file open as long as `file` lives.
        if unsafe { libc::poll(&mut poll, 1, 50) } <= 0 {
            continue;
        }
        match file.read(&mut buffer) {
            Err(err) if matches!(err.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted) => {}
            // No program has the terminal any more.
            Ok(0) | Err(_) => return,
            Ok(_) => {}
        }
    }
}

/// The user's shell without the variables the app set for itself, as
/// `shared::process::command` does. `None`: nothing to remove, or no `env`.
fn user_shell() -> Option<(String, Vec<String>)> {
    let vars = shared::process::vars_of_app();
    if !cfg!(unix) || vars.is_empty() {
        return None;
    }
    let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".into());
    Some(without(vars, shell))
}

/// `shell` started without these variables: `env` becomes the shell.
fn without(vars: &[&str], shell: String) -> (String, Vec<String>) {
    let mut args: Vec<String> = Vec::new();
    for var in vars {
        args.extend(["-u".into(), var.to_string()]);
    }
    args.push(shell);
    ("/usr/bin/env".into(), args)
}

#[cfg(all(test, unix))]
mod tests {
    use std::time::{Duration, Instant};

    use alacritty_terminal::index::{Column, Line, Point};

    use super::*;

    const SCREEN: Screen = Screen {
        columns: 40,
        lines: 5,
        cell: (8, 16),
    };

    fn text(shell: &Shell) -> String {
        let term = shell.term.lock();
        let end = Point::new(term.bottommost_line(), term.last_column());
        term.bounds_to_string(Point::new(term.topmost_line(), Column(0)), end)
    }

    fn wait(what: &str, mut done: impl FnMut() -> bool) {
        let end = Instant::now() + Duration::from_secs(10);
        while !done() {
            assert!(Instant::now() < end, "{what}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn a_shell_runs() {
        let program = Some(("/bin/sh".to_string(), Vec::new()));
        let dir = std::fs::canonicalize(std::env::temp_dir()).unwrap();
        let (mut shell, mut events) = Shell::start(&dir, program, SCREEN).unwrap();
        // Not in the text typed: only in what is printed.
        shell.write(&b"echo \"[$PWD]\" $TERM $((40 + 2))\r"[..]);
        let printed = format!("[{}]", dir.display());
        wait("printed", || {
            let text = text(&shell).replace('\n', "");
            text.contains(&printed) && text.contains("xterm-256color 42")
        });
        shell.resize(Screen {
            columns: 60,
            ..SCREEN
        });
        shell.write(&b"stty size\r"[..]);
        wait("resized", || text(&shell).contains("5 60"));
        assert_eq!(shell.term.lock().columns(), 60);
        assert!(shell.term.lock().topmost_line() <= Line(0));

        wait("ended", || shell.running().is_none());
        shell.write(&b"sleep 100\r"[..]);
        wait("running", || shell.running().is_some());
        if cfg!(target_os = "linux") {
            wait("named", || shell.running().as_deref() == Some("sleep"));
        }
        shell.write(&b"\x03"[..]);
        wait("stopped", || shell.running().is_none());

        shell.write(&b"exit\r"[..]);
        let mut ended = false;
        wait("ended", || {
            while let Ok(event) = events.try_recv() {
                ended |= has_ended(&event);
            }
            ended
        });
    }

    /// As on a computer with two graphics cards.
    #[test]
    fn a_shell_without_the_variables_of_the_app() {
        let program = without(&["TERM_PROGRAM", "NOT_SET"], "/bin/sh".into());
        let dir = std::env::temp_dir();
        let (shell, _events) = Shell::start(&dir, Some(program), SCREEN).unwrap();
        shell.write(&b"echo \"<$TERM_PROGRAM>$TERM\"\r"[..]);
        wait("printed", || text(&shell).contains("<>xterm-256color"));
    }

    /// Closing the panel ends the shell and what it runs.
    #[test]
    fn dropped_the_shell_ends() {
        let program = Some(("/bin/sh".to_string(), Vec::new()));
        let dir = std::env::temp_dir();
        let (shell, _events) = Shell::start(&dir, program, SCREEN).unwrap();
        shell.write(&b"echo pid=$$.\r"[..]);
        let mut pid = None;
        wait("pid", || {
            let text = text(&shell);
            let found = text.split("pid=").skip(1).find_map(|rest| {
                let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
                digits.parse::<u32>().ok()
            });
            pid = found;
            pid.is_some()
        });
        let pid = pid.unwrap().to_string();
        let alive = || {
            let mut kill = std::process::Command::new("kill");
            let kill = kill.args(["-0", &pid]).stderr(std::process::Stdio::null());
            kill.status().unwrap().success()
        };
        assert!(alive());
        drop(shell);
        wait("the shell ended", || !alive());
    }

    /// Closed while its program prints without end: the shell must not wait
    /// for someone to read it.
    #[cfg(target_os = "linux")]
    #[test]
    fn ends_while_printing() {
        // Without the user's settings.
        for (name, arg) in [("fish", "--no-config"), ("zsh", "-f"), ("sh", "-i")] {
            let there = |dir: &str| Path::new(dir).join(name).exists();
            if !["/bin", "/usr/bin"].into_iter().any(there) {
                continue;
            }
            let program = Some((name.to_string(), vec![arg.to_string()]));
            let started = Shell::start(&std::env::temp_dir(), program, SCREEN);
            let (shell, mut events) = started.unwrap();
            shell.write(&b"yes\n"[..]);
            wait(&format!("{name}: `yes` started"), || {
                // It may ask what the terminal is, and wait.
                while let Ok(event) = events.try_recv() {
                    if let Event::PtyWrite(answer) = event {
                        shell.write(answer.into_bytes());
                    }
                }
                shell.running().as_deref() == Some("yes")
            });
            let shell_id = shell.process.1;
            // SAFETY: only asks, as `running` does.
            let yes = unsafe { libc::tcgetpgrp(std::os::fd::AsRawFd::as_raw_fd(&shell.process.0)) };
            drop(shell);
            for id in [shell_id, yes as u32] {
                let place = format!("/proc/{id}");
                wait(&format!("{name}: {id} ended"), || {
                    !Path::new(&place).exists()
                });
            }
        }
    }

    /// A program told of its new size draws for it at once.
    #[test]
    fn resized_before_the_program_is_told() {
        let program = Some(("/bin/sh".to_string(), Vec::new()));
        let (mut shell, _events) = Shell::start(&std::env::temp_dir(), program, SCREEN).unwrap();
        let file = shell.process.0.try_clone().unwrap();
        let columns = || {
            // SAFETY: plain numbers; only asks, about a file open.
            unsafe {
                let mut size: libc::winsize = std::mem::zeroed();
                let fd = std::os::fd::AsRawFd::as_raw_fd(&file);
                assert_eq!(libc::ioctl(fd, libc::TIOCGWINSZ, &mut size), 0);
                size.ws_col
            }
        };
        let term = shell.term.clone();
        let held = term.lock();
        let screen = Screen {
            columns: 60,
            ..SCREEN
        };
        let resize = std::thread::spawn(move || {
            shell.resize(screen);
            shell
        });
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(columns(), 40, "the terminal does not have it yet");
        drop(held);
        let _shell = resize.join().unwrap();
        wait("told", || columns() == 60);
    }

    /// Ended: all it printed is there.
    #[test]
    fn the_last_output() {
        let start = |script: &str| {
            let args = vec!["-c".to_string(), script.to_string()];
            let program = Some(("/bin/sh".to_string(), args));
            Shell::start(&std::env::temp_dir(), program, SCREEN).unwrap()
        };
        let (shell, mut events) = start("sleep 0.1; echo last");
        let mut ended = || events.try_recv().is_ok_and(|event| has_ended(&event));
        wait("ended", &mut ended);
        assert!(text(&shell).contains("last"));

        // The program has ended, but what it printed can't be put in yet.
        // (Nothing here: `alacritty_terminal` would lose it.)
        let (shell, mut events) = start("sleep 0.1");
        let held = shell.term.lock();
        wait("the program ended", || {
            let event = events.try_recv();
            let exited = matches!(event, Ok(Event::ChildExit(_)));
            assert!(!event.is_ok_and(|event| has_ended(&event)), "too early");
            exited
        });
        drop(held);
        wait("ended", || {
            events.try_recv().is_ok_and(|event| has_ended(&event))
        });
    }
}
