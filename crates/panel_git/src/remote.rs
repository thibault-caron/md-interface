//! Push, pull and fetch, with the user's own `git` settings. They can take
//! long, or for ever: they can be stopped. As in `git.rs`: no GPUI,
//! everything blocks.

use std::{
    io,
    process::{Child, Command, Stdio},
    sync::{
        Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use crate::git::{Status, git, read, read_aside, reading, run};

/// Between two looks at whether git has ended.
const LOOK: Duration = Duration::from_millis(25);
/// For the last of what it printed: a program it left in the background (a
/// connection kept open) would keep the output open.
const END: Duration = Duration::from_millis(500);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Fetch,
    Pull,
    Push,
}

impl Action {
    pub fn going_on(self) -> &'static str {
        match self {
            Self::Fetch => "Fetching…",
            Self::Pull => "Pulling…",
            Self::Push => "Pushing…",
        }
    }
}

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
            child.kill().ok();
        }
    }

    fn child(&self) -> MutexGuard<'_, Option<Child>> {
        self.child.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn is_stopped(&self) -> bool {
        self.stopped.load(Ordering::Relaxed)
    }

    /// Runs it: whether it went well, and all it printed.
    fn run(&self, mut command: Command) -> io::Result<(bool, String)> {
        alone(&mut command);
        command.stdin(Stdio::null());
        command.stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut child = command.spawn()?;
        let printed = [
            child.stdout.take().map(read_aside),
            child.stderr.take().map(read_aside),
        ];
        *self.child() = Some(child);
        if self.is_stopped() {
            self.stop(); // Asked just before.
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
            let text = printed.all(Some(END));
            String::from_utf8_lossy(&text).trim().to_string()
        });
        let printed: Vec<_> = printed.filter(|text| !text.is_empty()).collect();
        Ok((status.success(), printed.join("\n")))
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

/// Does it for the branch `shown`, if it is still the one. Returns what to
/// tell.
pub fn act(action: Action, shown: &Status, running: &Running) -> Result<String, String> {
    if action != Action::Fetch {
        still_there(action, shown)?;
    }
    let mut command = git(&shown.top);
    // To know its words, without changing the language of the text files.
    command.env("LANGUAGE", "en");
    match action {
        Action::Fetch => {
            command.arg("fetch");
        }
        Action::Pull => {
            command.args(["pull", "--no-edit"]);
            // Git wants a choice when both sides have commits.
            if !chose_how_to_pull(shown) {
                command.arg("--no-rebase");
            }
        }
        // Never by force.
        Action::Push if shown.published => {
            command.arg("push");
        }
        Action::Push => {
            let remote = shown.remote.as_deref().ok_or(
                "No remote repository to push to. Add one from the terminal: \
                 git remote add origin <address>",
            )?;
            let branch = format!("refs/heads/{}", shown.branch);
            command.args(["push", "--set-upstream", "--", remote, &branch]);
        }
    }
    let (well, said) = running.run(command).map_err(|err| match err.kind() {
        io::ErrorKind::NotFound => "The git program was not found".to_string(),
        _ => format!("Can't run git: {err}"),
    })?;
    if !well {
        return Err(match running.is_stopped() {
            true => "Stopped".into(),
            false => explained(said),
        });
    }
    let commits = |count: usize| match count {
        1 => "1 commit".to_string(),
        _ => format!("{count} commits"),
    };
    Ok(match action {
        Action::Push => "Pushed".into(),
        Action::Pull => match head(shown)? == shown.head {
            true => "Nothing new to pull".into(),
            false => "Pulled".into(),
        },
        Action::Fetch => match read(&shown.top) {
            Ok((now, _)) if now.behind > 0 => {
                format!("Fetched: {} to pull", commits(now.behind))
            }
            _ => "Fetched: nothing new to pull".into(),
        },
    })
}

fn head(shown: &Status) -> Result<String, String> {
    let head = run(reading(&shown.top, &["rev-parse", "--verify", "HEAD"]), b"")?;
    Ok(String::from_utf8_lossy(&head).trim().into())
}

/// What is pushed can't be taken back: only the commits shown.
fn still_there(action: Action, shown: &Status) -> Result<(), String> {
    let name = reading(&shown.top, &["symbolic-ref", "--quiet", "HEAD"]);
    let name = run(name, b"").unwrap_or_default();
    let name = String::from_utf8_lossy(&name);
    if name.trim().strip_prefix("refs/heads/") != Some(&*shown.branch) {
        return Err("Not done: the branch changed. Try again if it is right.".into());
    }
    if action == Action::Push && head(shown)? != shown.head {
        return Err("Not pushed: there are other commits now. Check them, then push again.".into());
    }
    Ok(())
}

fn chose_how_to_pull(shown: &Status) -> bool {
    let branch = format!("branch.{}.rebase", shown.branch);
    ["pull.rebase", "pull.ff", &branch].iter().any(|name| {
        let command = reading(&shown.top, &["config", "--get", name]);
        run(command, b"").is_ok()
    })
}

/// What git said, and what to do when it wanted to ask something.
fn explained(said: String) -> String {
    let asked = [
        "terminal prompts disabled",
        "Permission denied (",
        "Host key verification failed",
    ];
    match asked.iter().any(|words| said.contains(words)) {
        true => format!(
            "Git needs a password, or an answer, and can't ask for it here. \
             Do it once from the terminal, or set up a key or a password helper.\n\n{said}"
        ),
        false if said.is_empty() => "Git failed, without saying why".into(),
        false => said,
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::{Action, Running, act, explained};
    use crate::git::{Kind, tests::Repo};

    fn now(repo: &Repo, action: Action) -> Result<String, String> {
        act(action, &repo.status(), &Running::default())
    }

    fn commit(repo: &Repo, name: &str, text: &str) {
        repo.write(name, text);
        repo.stage_all();
        repo.commit(text).unwrap();
    }

    /// A repository to push to, and two that use it.
    fn three(name: &str) -> [Repo; 3] {
        let [up, a, b] = ["up", "a", "b"].map(|which| Repo::new(&format!("{name}-{which}")));
        up.git(&["config", "core.bare", "true"]);
        for repo in [&a, &b] {
            repo.git(&["remote", "add", "origin", &up.0.display().to_string()]);
        }
        [up, a, b]
    }

    #[test]
    fn push_fetch_pull() {
        let [_up, a, b] = three("remote");
        commit(&a, "a.md", "one\n");
        let status = a.status();
        assert!(!status.published);
        assert_eq!(status.remote.as_deref(), Some("origin"));
        assert_eq!(now(&a, Action::Push), Ok("Pushed".into()));
        assert!(a.status().published);

        b.git(&["pull", "--quiet", "origin", "main"]);
        b.git(&["branch", "--quiet", "--set-upstream-to=origin/main"]);
        commit(&b, "b.md", "two\n");
        assert_eq!(b.status().ahead, 1);
        assert_eq!(now(&b, Action::Push), Ok("Pushed".into()));

        assert_eq!(a.status().behind, 0, "not known yet");
        let fetched = now(&a, Action::Fetch);
        assert_eq!(fetched, Ok("Fetched: 1 commit to pull".into()));
        assert_eq!(a.status().behind, 1);
        assert_eq!(now(&a, Action::Pull), Ok("Pulled".into()));
        assert_eq!(now(&a, Action::Pull), Ok("Nothing new to pull".into()));
        let fetched = now(&a, Action::Fetch);
        assert_eq!(fetched, Ok("Fetched: nothing new to pull".into()));

        // Both have commits: refused, then merged.
        commit(&b, "b.md", "three\n");
        now(&b, Action::Push).unwrap();
        commit(&a, "a.md", "four\n");
        assert!(now(&a, Action::Push).unwrap_err().contains("[rejected]"));
        assert_eq!(now(&a, Action::Pull), Ok("Pulled".into()));
        assert_eq!(a.git(&["log", "-1", "--format=%p"]).split(' ').count(), 2);
        assert_eq!(now(&a, Action::Push), Ok("Pushed".into()));

        // As the user chose.
        commit(&b, "b.md", "five\n");
        b.git(&["config", "pull.rebase", "true"]);
        assert_eq!(now(&b, Action::Pull), Ok("Pulled".into()));
        assert_eq!(b.git(&["log", "-1", "--format=%p"]).split(' ').count(), 1);
        now(&b, Action::Push).unwrap();

        // The same line: a conflict, told and listed.
        commit(&a, "b.md", "mine\n");
        assert!(now(&a, Action::Pull).unwrap_err().contains("CONFLICT"));
        assert_eq!(a.status().unstaged[0].kind, Kind::Conflict);
    }

    #[test]
    fn only_what_is_shown_is_pushed() {
        let [_up, a, _] = three("remote-shown");
        commit(&a, "a.md", "one\n");
        let shown = a.status();
        commit(&a, "a.md", "secret\n");
        let push = |shown| act(Action::Push, shown, &Running::default()).unwrap_err();
        assert!(push(&shown).contains("other commits"));
        let shown = a.status();
        a.git(&["checkout", "--quiet", "-b", "other"]);
        assert!(push(&shown).contains("branch changed"));
    }

    #[test]
    fn no_remote() {
        let repo = Repo::new("remote-none");
        commit(&repo, "a.md", "one\n");
        assert_eq!(repo.status().remote, None);
        assert!(
            now(&repo, Action::Push)
                .unwrap_err()
                .contains("git remote add")
        );
        // Not `origin`: the only one. Of two, the one chosen.
        repo.git(&["remote", "add", "mine", "/none"]);
        assert_eq!(repo.status().remote.as_deref(), Some("mine"));
        repo.git(&["remote", "add", "other", "/none"]);
        assert_eq!(repo.status().remote, None);
        repo.git(&["config", "remote.pushDefault", "other"]);
        assert_eq!(repo.status().remote.as_deref(), Some("other"));
        repo.git(&["config", "branch.main.pushRemote", "mine"]);
        assert_eq!(repo.status().remote.as_deref(), Some("mine"));
    }

    /// Git and what it started.
    #[cfg(unix)]
    #[test]
    fn stopped() {
        use std::os::unix::fs::PermissionsExt as _;
        let [_up, a, _] = three("remote-stop");
        commit(&a, "a.md", "one\n");
        let hook = a.0.join(".git/hooks/pre-push");
        a.write(
            ".git/hooks/pre-push",
            "#!/bin/sh\necho $$ > .git/hook\nsleep 30\n",
        );
        std::fs::set_permissions(hook, std::fs::Permissions::from_mode(0o755)).unwrap();
        let (running, shown, start) = (Running::default(), a.status(), Instant::now());
        let id = std::thread::scope(|s| {
            let push = s.spawn(|| act(Action::Push, &shown, &running));
            let id = loop {
                let id = std::fs::read_to_string(a.0.join(".git/hook")).unwrap_or_default();
                if id.ends_with('\n') {
                    break id.trim().to_string();
                }
                assert!(start.elapsed() < Duration::from_secs(10));
                std::thread::sleep(Duration::from_millis(5));
            };
            running.stop();
            assert_eq!(push.join().unwrap(), Err("Stopped".into()));
            id
        });
        assert!(start.elapsed() < Duration::from_secs(10));
        // SAFETY: only asks whether it is there.
        while unsafe { libc::kill(id.parse().unwrap(), 0) } == 0 {
            assert!(
                start.elapsed() < Duration::from_secs(10),
                "the hook goes on"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
        // Stopped before it began.
        let push = act(Action::Push, &shown, &running);
        assert_eq!(push, Err("Stopped".into()));
    }

    #[test]
    fn a_password_wanted() {
        let said = "fatal: could not read Username for 'https://x': terminal prompts disabled";
        assert!(explained(said.into()).starts_with("Git needs a password"));
        assert!(explained(said.into()).ends_with(said));
        assert_eq!(explained("other".into()), "other");
    }
}
