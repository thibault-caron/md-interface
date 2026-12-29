//! What the panel asks of the `git` program: its status, staging,
//! committing. No GPUI here; everything blocks, so call it off the UI
//! thread.
//!
//! The program rather than a library: a commit needs it anyway (hooks,
//! signing, the user's settings), and its `--porcelain=v2` output is made
//! to be read by programs.

use std::{
    ffi::OsStr,
    io::{self, Write as _},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Modified,
    Added,
    Deleted,
    Renamed,
    /// Not known to git yet.
    New,
    /// Both sides of a merge changed it.
    Conflict,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    pub kind: Kind,
    /// From the top of the repository, to show and to open.
    pub path: String,
    /// The names to give git: this one, and the old one of a file renamed.
    names: Vec<Vec<u8>>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Status {
    /// The repository's top folder.
    pub top: PathBuf,
    /// The branch, or the commit when on none.
    pub branch: String,
    /// Commits to push and to pull, as of the last fetch.
    pub ahead: usize,
    pub behind: usize,
    /// What a commit takes. A file staged then changed is in both lists.
    pub staged: Vec<Change>,
    pub unstaged: Vec<Change>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    NotARepository,
    /// What git said.
    Failed(String),
}

/// `git` in `folder`, ready to be given arguments.
fn git(folder: &Path) -> Command {
    let mut command = shared::process::command("git");
    command.current_dir(folder);
    // Set when the app is started by git itself (as its editor, a hook).
    for var in ["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE", "GIT_PREFIX"] {
        command.env_remove(var);
    }
    // No terminal to ask for a password in; `*` in a file name is only that.
    command.env("GIT_TERMINAL_PROMPT", "0");
    command.env("GIT_LITERAL_PATHSPECS", "1");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}

/// Runs it with `input`, and returns what it printed.
fn run(mut command: Command, input: &[u8]) -> Result<Vec<u8>, String> {
    let output = (|| -> io::Result<_> {
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        // If git stops before reading it all, its own error says why.
        if let Some(mut stdin) = child.stdin.take() {
            stdin.write_all(input).ok();
        }
        child.wait_with_output()
    })()
    .map_err(|err| match err.kind() {
        io::ErrorKind::NotFound => "The git program was not found".to_string(),
        _ => format!("Can't run git: {err}"),
    })?;
    if output.status.success() {
        return Ok(output.stdout);
    }
    // Some errors are printed as plain output.
    let said = [&output.stderr, &output.stdout]
        .map(|text| String::from_utf8_lossy(text).trim().to_string())
        .into_iter()
        .find(|text| !text.is_empty());
    Err(said.unwrap_or_else(|| format!("git failed ({})", output.status)))
}

/// The state of the repository `folder` is in.
pub fn status(folder: &Path) -> Result<Status, Error> {
    let command = |args: &[&str]| {
        let mut command = git(folder);
        // Read again and again: never hold the lock another git may need,
        // nor run the program a repository may name as its monitor.
        command.args(["--no-optional-locks", "-c", "core.fsmonitor=false"]);
        command.args(args).env("LC_ALL", "C");
        command
    };
    let failed = |said: String| match said.contains("not a git repository") {
        true => Error::NotARepository,
        false => Error::Failed(said),
    };
    let top = run(command(&["rev-parse", "--show-toplevel"]), b"").map_err(failed)?;
    let top = String::from_utf8_lossy(&top);
    let args = [
        "status",
        "--porcelain=v2",
        "--branch",
        "--untracked-files=all",
        "-z",
    ];
    let mut status = parse(&run(command(&args), b"").map_err(failed)?);
    status.top = shared::path::canonical(Path::new(top.trim_end_matches(['\r', '\n'])));
    Ok(status)
}

/// Reads `git status --porcelain=v2 --branch -z` (see `git help status`).
fn parse(output: &[u8]) -> Status {
    let mut status = Status::default();
    let mut commit = String::new();
    let mut records = output.split(|&b| b == 0);
    while let Some(record) = records.next() {
        // How many fields come before the path.
        let fields = match record.first() {
            Some(b'#') => {
                header(&String::from_utf8_lossy(record), &mut status, &mut commit);
                continue;
            }
            Some(b'1') => 8,
            Some(b'2') => 9,
            Some(b'u') => 10,
            Some(b'?') => 1,
            _ => continue,
        };
        let mut parts = record.splitn(fields + 1, |&b| b == b' ');
        let xy = parts.nth(1).unwrap_or_default();
        let path = match fields {
            1 => xy,
            _ => match parts.nth(fields - 2) {
                Some(path) => path,
                None => continue,
            },
        };
        let old = (record[0] == b'2').then(|| records.next()).flatten();
        let change = |kind| {
            let mut names = vec![path.to_vec()];
            names.extend(old.filter(|_| kind == Kind::Renamed).map(<[u8]>::to_vec));
            Change {
                kind,
                path: String::from_utf8_lossy(path).into_owned(),
                names,
            }
        };
        match record[0] {
            b'?' => status.unstaged.push(change(Kind::New)),
            b'u' => status.unstaged.push(change(Kind::Conflict)),
            _ => {
                let kind = |ix: usize| kind(*xy.get(ix)?);
                status.staged.extend(kind(0).map(change));
                status.unstaged.extend(kind(1).map(change));
            }
        }
    }
    if status.branch == "(detached)" {
        let short = commit.get(..8).unwrap_or(&commit);
        status.branch = format!("detached at {short}");
    }
    // Files not known to git come last: put them among the others.
    for list in [&mut status.staged, &mut status.unstaged] {
        list.sort_by(|a, b| a.path.cmp(&b.path));
    }
    status
}

fn header(line: &str, status: &mut Status, commit: &mut String) {
    if let Some(name) = line.strip_prefix("# branch.head ") {
        status.branch = name.into();
    } else if let Some(id) = line.strip_prefix("# branch.oid ") {
        *commit = id.into();
    } else if let Some(counts) = line.strip_prefix("# branch.ab ") {
        let mut counts = counts.split(' ').map(|n| n[1..].parse().unwrap_or(0));
        status.ahead = counts.next().unwrap_or(0);
        status.behind = counts.next().unwrap_or(0);
    }
}

fn kind(letter: u8) -> Option<Kind> {
    Some(match letter {
        b'.' => return None,
        b'A' | b'C' => Kind::Added,
        b'D' => Kind::Deleted,
        b'R' => Kind::Renamed,
        _ => Kind::Modified,
    })
}

/// Stages these changes, or takes them back out. The files stay as they are.
pub fn stage(top: &Path, changes: &[Change], stage: bool) -> Result<(), String> {
    let args: &[&str] = match stage {
        true => &["add", "--all"],
        false => &["reset", "--quiet"],
    };
    let mut command = git(top);
    // By the input: a command line has a maximum length.
    command.args(args);
    command.args(["--pathspec-from-file=-", "--pathspec-file-nul"]);
    let names: Vec<_> = changes.iter().flat_map(|c| &c.names).collect();
    if names.is_empty() {
        return Ok(()); // Git would take every file.
    }
    let mut input = Vec::new();
    for name in names {
        input.extend_from_slice(name);
        input.push(0);
    }
    run(command, &input).map(drop)
}

/// Commits what is staged.
pub fn commit(top: &Path, message: &str) -> Result<(), String> {
    let mut command = git(top);
    command.args(["commit", "--quiet", "--file=-"].map(OsStr::new));
    run(command, message.as_bytes()).map(drop)
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::{Error, Kind, Status, commit, git, parse, run, stage, status};

    /// A repository in a temp folder, removed on drop.
    struct Repo(PathBuf);

    impl Repo {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("mdi-git-{}-{name}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            let repo = Self(shared::path::canonical(&dir));
            repo.git(&["init", "--quiet", "--initial-branch=main"]);
            for (key, value) in [
                ("user.name", "Test"),
                ("user.email", "test@example.com"),
                ("commit.gpgsign", "false"),
                ("core.hooksPath", ".git/hooks"),
                ("core.autocrlf", "false"),
            ] {
                repo.git(&["config", key, value]);
            }
            repo
        }

        fn git(&self, args: &[&str]) -> String {
            let mut command = git(&self.0);
            command.args(args);
            String::from_utf8(run(command, b"").unwrap()).unwrap()
        }

        fn write(&self, name: &str, text: &str) {
            let path = self.0.join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }

        fn status(&self) -> Status {
            status(&self.0).unwrap()
        }

        fn stage_all(&self) {
            stage(&self.0, &self.status().unstaged, true).unwrap();
        }
    }

    impl Drop for Repo {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    type Listed = Vec<(Kind, String)>;

    /// The staged changes, then the others.
    fn listed(status: &Status) -> (Listed, Listed) {
        let list = |changes: &[super::Change]| {
            let changes = changes.iter();
            changes.map(|c| (c.kind, c.path.clone())).collect()
        };
        (list(&status.staged), list(&status.unstaged))
    }

    #[test]
    fn reads_the_branch() {
        let status = parse(b"# branch.oid abc\0# branch.head main\0# branch.ab +2 -13\0");
        assert_eq!(
            (&*status.branch, status.ahead, status.behind),
            ("main", 2, 13)
        );
        let status = parse(b"# branch.oid 0123456789\0# branch.head (detached)\0");
        assert_eq!(status.branch, "detached at 01234567");
    }

    #[test]
    fn stage_unstage_commit() {
        let repo = Repo::new("commit");
        // Before the first commit, in a folder, names git could misread.
        repo.write("notes/a b.md", "a\n");
        repo.write("*.md", "star\n");
        repo.write("é\"x.md", "e\n");
        let status = repo.status();
        assert_eq!((&*status.branch, &status.top), ("main", &repo.0));
        let names: Vec<_> = status.unstaged.iter().map(|c| &*c.path).collect();
        assert_eq!(names, ["*.md", "notes/a b.md", "é\"x.md"]);

        stage(&repo.0, &status.unstaged[..1], true).unwrap();
        let status = repo.status();
        assert_eq!(listed(&status).0, [(Kind::Added, "*.md".into())]);
        stage(&repo.0, &status.staged, false).unwrap();
        assert_eq!(repo.status().staged, []);
        stage(&repo.0, &[], true).unwrap();
        assert_eq!(repo.status().staged, [], "none is not all");

        repo.stage_all();
        commit(&repo.0, "First: é\n\n# kept\n").unwrap();
        assert_eq!(
            repo.git(&["log", "--format=%B"]).trim(),
            "First: é\n\n# kept"
        );
        let status = repo.status();
        assert_eq!((status.staged, status.unstaged), (vec![], vec![]));
        assert!(commit(&repo.0, "Nothing").is_err());
    }

    #[test]
    fn both_lists_deleted_and_renamed() {
        let repo = Repo::new("kinds");
        let text = "some text\nlong enough\nto be followed\n";
        for name in ["both.md", "gone.md", "old.md"] {
            repo.write(name, &format!("{name}\n{text}"));
        }
        repo.stage_all();
        commit(&repo.0, "First").unwrap();

        repo.write("both.md", "staged\n");
        std::fs::remove_file(repo.0.join("gone.md")).unwrap();
        std::fs::rename(repo.0.join("old.md"), repo.0.join("new.md")).unwrap();
        repo.stage_all();
        repo.write("both.md", "changed again\n");
        let status = repo.status();
        let (staged, unstaged) = listed(&status);
        assert_eq!(
            staged,
            [
                (Kind::Modified, "both.md".into()),
                (Kind::Deleted, "gone.md".into()),
                (Kind::Renamed, "new.md".into())
            ]
        );
        assert_eq!(unstaged, [(Kind::Modified, "both.md".into())]);

        // Both names of the file renamed are taken out.
        stage(&repo.0, &status.staged[2..], false).unwrap();
        let (staged, unstaged) = listed(&repo.status());
        assert_eq!(staged.len(), 2);
        assert!(unstaged.contains(&(Kind::Deleted, "old.md".into())));
        assert!(unstaged.contains(&(Kind::New, "new.md".into())));
    }

    #[test]
    fn a_conflict() {
        let repo = Repo::new("conflict");
        let save = |text: &str| {
            repo.write("a.md", text);
            repo.stage_all();
            commit(&repo.0, text).unwrap();
        };
        save("one\n");
        repo.git(&["checkout", "--quiet", "-b", "other"]);
        save("two\n");
        repo.git(&["checkout", "--quiet", "main"]);
        save("three\n");
        let mut merge = git(&repo.0);
        merge.args(["merge", "other"]);
        run(merge, b"").unwrap_err();
        let (staged, unstaged) = listed(&repo.status());
        assert_eq!(staged, []);
        assert_eq!(unstaged, [(Kind::Conflict, "a.md".into())]);
    }

    #[cfg(unix)]
    #[test]
    fn a_hook_that_refuses_says_why() {
        use std::os::unix::fs::PermissionsExt as _;
        let repo = Repo::new("hook");
        repo.write(
            ".git/hooks/pre-commit",
            "#!/bin/sh\necho 'not today' >&2\nexit 1\n",
        );
        let hook = repo.0.join(".git/hooks/pre-commit");
        std::fs::set_permissions(hook, std::fs::Permissions::from_mode(0o755)).unwrap();
        repo.write("a.md", "a\n");
        repo.stage_all();
        assert_eq!(commit(&repo.0, "First"), Err("not today".into()));
        assert_eq!(repo.status().staged.len(), 1);
    }

    #[test]
    fn not_a_repository() {
        assert_eq!(status(Path::new("/")), Err(Error::NotARepository));
    }
}
