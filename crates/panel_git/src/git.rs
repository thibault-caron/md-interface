//! What the panel asks of the `git` program: its status, staging,
//! committing. No GPUI here; everything blocks, so call it off the UI
//! thread.
//!
//! The program rather than a library: a commit needs it anyway (hooks,
//! signing, the user's settings), and its `--porcelain=v2` output is made
//! to be read by programs.

use std::{
    collections::{BTreeSet, HashMap},
    ffi::OsStr,
    io::{self, Write as _},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        Arc, Mutex, MutexGuard,
        mpsc::{self, Receiver},
    },
    time::Duration,
};

use crate::{patch::Patch, running::Running};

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
    /// What of it is staged: git's name for the text. Empty if not staged.
    text: Vec<u8>,
    /// In a conflict where one side has no such file, or both.
    sides: Option<&'static str>,
    /// A repository inside this one.
    pub inner: bool,
    /// Added and removed; `None` if not known (not a text, too many files).
    pub lines: Option<(usize, usize)>,
}

impl Change {
    /// As git sees it; not the text on disk.
    pub fn is_same(&self, other: &Self) -> bool {
        let seen = |c: &Self| (c.kind, c.names.clone(), c.text.clone());
        seen(self) == seen(other)
    }

    /// Its name for git and on disk.
    pub fn file(&self) -> &[u8] {
        &self.names[0]
    }

    /// The file's own name.
    pub fn name(&self) -> &str {
        let path = self.path.trim_end_matches('/');
        path.rsplit('/').next().unwrap_or(path)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Status {
    /// The repository's top folder.
    pub top: PathBuf,
    /// The last commit; empty before the first one.
    pub head: String,
    /// The branch, or the commit when on none.
    pub branch: String,
    pub detached: bool,
    /// Commits to push and to pull, as of the last fetch.
    pub ahead: usize,
    pub behind: usize,
    /// It follows a branch of a remote repository, that is there.
    pub published: bool,
    /// Where to push it when it is not.
    pub remote: Option<String>,
    /// A merge is to be committed, even with nothing staged.
    pub merging: bool,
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

/// New files whose lines are counted, at each read of the status, and the
/// biggest one, in bytes.
const COUNTED: usize = 200;
const COUNTED_SIZE: u64 = 1 << 20;
/// The biggest new file shown.
const SHOWN_SIZE: u64 = 8 << 20;

/// `git` in `folder`, ready to be given arguments.
pub(crate) fn git(folder: &Path) -> Command {
    let mut command = shared::process::command("git");
    command.current_dir(folder);
    // Set when the app is started by git itself (as its editor, a hook).
    for var in ["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE", "GIT_PREFIX"] {
        command.env_remove(var);
    }
    // No terminal to ask for a password in.
    command.env("GIT_TERMINAL_PROMPT", "0");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}

/// The names given are only names: `*` is one. Not for a commit: its hooks
/// would get this too, and find nothing with their patterns.
fn literal(command: &mut Command) {
    command.env("GIT_LITERAL_PATHSPECS", "1");
}

/// Runs it with `input`, and returns what it printed.
pub(crate) fn run(command: Command, input: &[u8]) -> Result<Vec<u8>, String> {
    run_for(command, input, None)
}

/// The same, for what may run a hook: it may leave a program in the
/// background, which would keep the output open. Only `END` is given for the
/// last of it once git has ended.
fn run_hooks(command: Command, input: &[u8]) -> Result<Vec<u8>, String> {
    const END: Duration = Duration::from_millis(500);
    run_for(command, input, Some(END))
}

/// Why git did not start.
pub(crate) fn cant_run(err: &io::Error) -> String {
    match err.kind() {
        io::ErrorKind::NotFound => "The git program was not found".into(),
        _ => format!("Can't run git: {err}"),
    }
}

/// The status now, to compare with the one shown.
pub(crate) fn read_again(shown: &Status) -> Result<Status, String> {
    match read(&shown.top) {
        Ok((now, _)) => Ok(now),
        Err(Error::NotARepository) => Err("Not a git repository any more".into()),
        Err(Error::Failed(said)) => Err(said),
    }
}

fn run_for(mut command: Command, input: &[u8], end: Option<Duration>) -> Result<Vec<u8>, String> {
    let output = (|| -> io::Result<_> {
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        let stdout = child.stdout.take().map(read_aside);
        let stderr = child.stderr.take().map(read_aside);
        // If git stops before reading it all, its own error says why.
        if let Some(mut stdin) = child.stdin.take() {
            stdin.write_all(input).ok();
        }
        let status = child.wait()?;
        let all = |printed: Option<Printed>| printed.map(|p| p.all(end)).unwrap_or_default();
        Ok((status, all(stdout), all(stderr)))
    })();
    let (status, stdout, stderr) = output.map_err(|err| cant_run(&err))?;
    if status.success() {
        return Ok(stdout);
    }
    // Some errors are printed as plain output.
    let said = [&stderr, &stdout]
        .map(|text| String::from_utf8_lossy(text).trim().to_string())
        .into_iter()
        .find(|text| !text.is_empty());
    Err(said.unwrap_or_else(|| format!("git failed ({status})")))
}

/// What a program prints, read on a thread of its own.
pub(crate) struct Printed {
    text: Arc<Mutex<Vec<u8>>>,
    /// Closed at the end.
    ended: Receiver<()>,
}

pub(crate) fn read_aside(mut from: impl io::Read + Send + 'static) -> Printed {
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
    /// All of it, or what there is after `end`.
    pub fn all(self, end: Option<Duration>) -> Vec<u8> {
        match end {
            Some(end) => self.ended.recv_timeout(end).ok(),
            None => self.ended.recv().ok(),
        };
        std::mem::take(&mut lock(&self.text))
    }
}

/// `git` only to read, again and again: never holds the lock another git may
/// need, nor runs the programs a repository may name: its monitor, or those
/// to connect with for the parts of it not downloaded.
pub(crate) fn reading(folder: &Path, args: &[&str]) -> Command {
    let mut command = git(folder);
    command.args(["--no-optional-locks", "-c", "core.fsmonitor=false"]);
    command.args(args).env("LC_ALL", "C");
    command.env("GIT_NO_LAZY_FETCH", "1");
    command
}

/// In a repository inside this one, git would run its programs: only its
/// commit is looked at.
const NOT_INSIDE: &str = "--ignore-submodules=dirty";

/// Settings, by name.
pub(crate) type Settings = Vec<(Vec<u8>, Vec<u8>)>;

/// What to change in the settings so that reading runs no filter named by
/// the repository's own (`.git/config`): showing a folder must not run what
/// is in it. The user's own (Git LFS) go on. Staging and committing use them
/// all, as in a terminal: the text stored would be another one.
fn without_filters(folder: &Path) -> Result<Settings, String> {
    settings(folder).map(|output| filters_to_change(&output))
}

/// All the settings, with where each comes from.
fn settings(folder: &Path) -> Result<Vec<u8>, String> {
    let args = ["config", "--list", "--show-scope", "-z"];
    run(reading(folder, &args), b"")
}

/// Reads `git config --list --show-scope -z`.
fn filters_to_change(output: &[u8]) -> Settings {
    const COMMANDS: [&[u8]; 3] = [b"clean", b"smudge", b"process"];
    let mut own = BTreeSet::new();
    let mut of_user = HashMap::new();
    let mut records = output.split(|&b| b == 0);
    while let (Some(scope), Some(setting)) = (records.next(), records.next()) {
        let mut parts = setting.splitn(2, |&b| b == b'\n');
        let key = parts.next().unwrap_or_default();
        let Some(rest) = key.strip_prefix(b"filter.") else {
            continue;
        };
        let Some(dot) = rest.iter().rposition(|&b| b == b'.') else {
            continue;
        };
        let (name, what) = (&rest[..dot], &rest[dot + 1..]);
        if !matches!(scope, b"local" | b"worktree") {
            of_user.insert((name, what), parts.next().unwrap_or_default());
        } else if COMMANDS.contains(&what) {
            own.insert(name);
        }
    }
    let mut settings = Vec::new();
    for name in own {
        let mut set = |what: &[u8], value: &[u8]| {
            settings.push(([b"filter.", name, b".", what].concat(), value.to_vec()));
        };
        let user = |what: &[u8]| of_user.get(&(name, what)).copied();
        for what in COMMANDS {
            set(what, user(what).unwrap_or_default());
        }
        // Else git fails for want of the filter.
        let there = COMMANDS.iter().any(|what| user(what).is_some());
        let required = user(b"required").filter(|_| there);
        set(b"required", required.unwrap_or(b"false"));
    }
    settings
}

/// The commits to push to `remote`, when it is not the one pulled from: git's
/// status counts those that the latter does not have.
fn not_pushed(folder: &Path, remote: &str, branch: &str) -> Option<usize> {
    let count = |without: &[&str]| {
        let args = [&["rev-list", "--count", "HEAD", "--not"], without].concat();
        let count = run(reading(folder, &args), b"").ok()?;
        String::from_utf8_lossy(&count).trim().parse().ok()
    };
    // Never pushed there: what none of its branches has.
    count(&[&format!("refs/remotes/{remote}/{branch}")])
        .or_else(|| count(&[&format!("--remotes={remote}")]))
}

/// Where a branch is pushed to.
#[derive(Default)]
struct Goes {
    /// As git chooses it; or the only one.
    remote: Option<String>,
    /// What it follows is a local branch.
    follows_local: bool,
    /// Not the repository it is pulled from.
    elsewhere: bool,
}

fn remote_for(output: &[u8], branch: &str) -> Goes {
    let output = String::from_utf8_lossy(output);
    let mut remotes = BTreeSet::new();
    let (mut of_branch, mut by_default, mut followed) = (None, None, None);
    for setting in output.split('\0').skip(1).step_by(2) {
        let Some((key, value)) = setting.split_once('\n') else {
            continue;
        };
        if let Some(name) = key
            .strip_prefix("remote.")
            .and_then(|k| k.strip_suffix(".url"))
        {
            remotes.insert(name);
        } else if key == "remote.pushdefault" {
            by_default = Some(value);
        } else if let Some(what) = key
            .strip_prefix("branch.")
            .and_then(|k| k.strip_prefix(branch))
        {
            match what {
                ".pushremote" => of_branch = Some(value),
                ".remote" => followed = Some(value),
                _ => {}
            }
        }
    }
    let one = match remotes.len() {
        1 => remotes.first().copied(),
        _ => remotes.get("origin").copied(),
    };
    // `.` is this repository: a branch that follows a local one.
    let elsewhere = |remote: Option<&'_ str>| remote.filter(|name| *name != ".").map(String::from);
    let chosen = [of_branch, by_default, followed, one].into_iter();
    let remote = chosen.map(elsewhere).find_map(|remote| remote);
    let known = remote.as_deref().filter(|name| remotes.contains(name));
    Goes {
        follows_local: followed == Some("."),
        elsewhere: known.is_some() && known != followed,
        remote,
    }
}

/// Runs `command` with these settings above all others.
fn set(command: &mut Command, settings: &Settings) {
    // The user may have some there too.
    let count = std::env::var("GIT_CONFIG_COUNT").ok();
    let count: usize = count.and_then(|count| count.parse().ok()).unwrap_or(0);
    for (ix, (key, value)) in (count..).zip(settings) {
        command.env(format!("GIT_CONFIG_KEY_{ix}"), name_arg(key));
        command.env(format!("GIT_CONFIG_VALUE_{ix}"), name_arg(value));
    }
    command.env("GIT_CONFIG_COUNT", (count + settings.len()).to_string());
}

/// `git diff`, of what is staged or not, without the programs a repository
/// may name to compare files.
fn comparing(top: &Path, settings: &Settings, staged: bool, args: &[&str]) -> Command {
    let mut command = reading(top, &["diff", "--no-ext-diff", "--no-textconv"]);
    command.args(["--no-color", "--no-relative", "--find-renames"]);
    command.args(["--submodule=short", NOT_INSIDE]);
    set(&mut command, settings);
    command.args(staged.then_some("--cached")).args(args);
    literal(&mut command);
    command
}

/// The state of the repository `folder` is in.
pub fn status(folder: &Path) -> Result<Status, Error> {
    let (mut status, settings) = read(folder)?;
    count_lines(&mut status, &settings);
    Ok(status)
}

/// The same, without the lines counted; and the settings to read more with.
pub(crate) fn read(folder: &Path) -> Result<(Status, Settings), Error> {
    let command = |args: &[&str]| reading(folder, args);
    let failed = |said: String| match said.contains("not a git repository") {
        true => Error::NotARepository,
        false => Error::Failed(said),
    };
    let merge = ["--git-path", "MERGE_HEAD"];
    let places = command(&[&["rev-parse", "--show-toplevel"], &merge[..]].concat());
    let places = run(places, b"").map_err(failed)?;
    let places = String::from_utf8_lossy(&places);
    let mut places = places.lines();
    let mut place = || places.next().unwrap_or_default();
    let (top, merge) = (place(), folder.join(place()));
    let listed = settings(folder).map_err(Error::Failed)?;
    let settings = filters_to_change(&listed);
    let args = [
        "status",
        "--porcelain=v2",
        "--branch",
        "--untracked-files=all",
        // As the diffs do.
        "--find-renames",
        NOT_INSIDE,
        "-z",
    ];
    let mut command = command(&args);
    set(&mut command, &settings);
    let mut status = parse(&run(command, b"").map_err(failed)?);
    status.top = shared::path::canonical(Path::new(top));
    status.merging = merge.exists();
    let goes = remote_for(&listed, &status.branch);
    status.published &= !goes.follows_local;
    if let Some(remote) = goes.remote.as_deref().filter(|_| goes.elsewhere)
        && status.published
        && let Some(count) = not_pushed(folder, remote, &status.branch)
    {
        status.ahead = count;
    }
    status.remote = goes.remote;
    Ok((status, settings))
}

fn count_lines(status: &mut Status, settings: &Settings) {
    let top = &status.top;
    for (staged, list) in [(true, &mut status.staged), (false, &mut status.unstaged)] {
        let known = |c: &Change| !matches!(c.kind, Kind::New | Kind::Conflict);
        if list.iter().any(known) {
            // Without the counts if it fails: the files matter more.
            let output = run(comparing(top, settings, staged, &["--numstat", "-z"]), b"");
            let counts = parse_counts(&output.unwrap_or_default());
            for change in list.iter_mut().filter(|c| known(c)) {
                change.lines = counts.get(&change.names[0]).copied();
            }
        }
        let new = list.iter_mut().filter(|c| c.kind == Kind::New);
        for change in new.take(COUNTED) {
            if let Ok(Ok(text)) = read_new(&top.join(&change.path), COUNTED_SIZE) {
                change.lines = Some((text.lines().count(), 0));
            }
        }
    }
}

/// Reads `git diff --numstat -z`: lines added and removed, by file. Not
/// those that are no text.
pub(crate) fn parse_counts(output: &[u8]) -> HashMap<Vec<u8>, (usize, usize)> {
    let mut counts = HashMap::new();
    let mut records = output.split(|&b| b == 0);
    while let Some(record) = records.next() {
        let mut parts = record.splitn(3, |&b| b == b'\t');
        let mut number = || std::str::from_utf8(parts.next()?).ok()?.parse().ok();
        let lines = (number(), number());
        let Some(mut path) = parts.next() else {
            continue;
        };
        if path.is_empty() {
            // Renamed: the old name, then the new one.
            path = records.nth(1).unwrap_or_default();
        }
        if let (Some(added), Some(removed)) = lines {
            counts.insert(path.to_vec(), (added, removed));
        }
    }
    counts
}

/// The text of a file not known to git, or why it can't be shown.
fn read_new(path: &Path, max: u64) -> io::Result<Result<String, &'static str>> {
    // Not what a link points to: git keeps the link.
    let about = std::fs::symlink_metadata(path)?;
    if about.is_dir() {
        return Ok(Err("A repository inside this one"));
    }
    if !about.is_file() {
        return Ok(Err("Not a file"));
    }
    if about.len() > max {
        return Ok(Err("Too big to show"));
    }
    let bytes = std::fs::read(path)?;
    // As git does.
    if bytes.iter().take(8000).any(|&b| b == 0) {
        return Ok(Err("Not a text file"));
    }
    Ok(Ok(String::from_utf8_lossy(&bytes).into_owned()))
}

/// The changes of one file: those staged, or those that are not.
pub fn diff(top: &Path, change: &Change, staged: bool) -> Result<Patch, String> {
    // Shown when it was new: it may have been staged, or committed, since.
    if change.kind == Kind::New && !is_known(top, change)? {
        return match read_new(&top.join(&change.path), SHOWN_SIZE) {
            Ok(Ok(text)) => Ok(Patch::new_file(&text)),
            Ok(Err(why)) => Ok(Patch::note(why)),
            Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(Patch::note("Deleted")),
            Err(err) => Err(err.to_string()),
        };
    }
    // In a conflict, from our side of the merge.
    let ours = (change.kind == Kind::Conflict).then_some("--ours");
    let settings = without_filters(top)?;
    let mut command = comparing(top, &settings, staged, &["--unified=3"]);
    command.args(ours).arg("--");
    for name in &change.names {
        command.arg(name_arg(name));
    }
    let output = run(command, b"")?;
    let mut patch = Patch::parse(&String::from_utf8_lossy(&output));
    // Not once it is solved.
    if patch.lines.is_empty() && output.starts_with(b"* Unmerged path ") {
        patch.note = change.sides.or(patch.note);
    }
    Ok(patch)
}

/// Whether git has it, staged or committed.
fn is_known(top: &Path, change: &Change) -> Result<bool, String> {
    let mut command = reading(top, &["ls-files", "-z", "--"]);
    literal(&mut command);
    command.arg(name_arg(&change.names[0]));
    run(command, b"").map(|names| !names.is_empty())
}

#[cfg(unix)]
pub(crate) fn name_arg(name: &[u8]) -> &OsStr {
    std::os::unix::ffi::OsStrExt::from_bytes(name)
}

#[cfg(not(unix))]
pub(crate) fn name_arg(name: &[u8]) -> String {
    String::from_utf8_lossy(name).into_owned()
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
                text: Vec::new(),
                sides: None,
                // After the two letters; not for a new file.
                inner: fields != 1 && record.get(5) == Some(&b'S'),
                lines: None,
            }
        };
        match record[0] {
            b'?' => status.unstaged.push(change(Kind::New)),
            b'u' => status.unstaged.push(Change {
                sides: sides(xy),
                ..change(Kind::Conflict)
            }),
            _ => {
                let kind = |ix: usize| kind(*xy.get(ix)?);
                let text = record.split(|&b| b == b' ').nth(7).unwrap_or_default();
                status.staged.extend(kind(0).map(|kind| Change {
                    text: text.to_vec(),
                    ..change(kind)
                }));
                status.unstaged.extend(kind(1).map(change));
            }
        }
    }
    if status.branch == "(detached)" {
        status.detached = true;
        let short = commit.get(..8).unwrap_or(&commit);
        status.branch = format!("detached at {short}");
    }
    if commit != "(initial)" {
        status.head = commit;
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
        status.published = true;
    }
}

pub(crate) fn kind(letter: u8) -> Option<Kind> {
    Some(match letter {
        b'.' => return None,
        b'A' | b'C' => Kind::Added,
        b'D' => Kind::Deleted,
        b'R' => Kind::Renamed,
        _ => Kind::Modified,
    })
}

/// What each side of a merge did to a file, unless both have it.
fn sides(xy: &[u8]) -> Option<&'static str> {
    Some(match xy {
        b"DU" => "Deleted on our side of the merge, changed on the other",
        b"UD" => "Changed on our side of the merge, deleted on the other",
        b"DD" => "Deleted on both sides of the merge",
        b"AU" => "Only on our side of the merge",
        b"UA" => "Only on the other side of the merge",
        _ => return None,
    })
}

/// Stages these changes, or takes them back out. The files stay as they are.
pub fn stage(top: &Path, changes: &[Change], stage: bool) -> Result<(), String> {
    if !stage {
        let names = changes.iter().flat_map(|c| &c.names);
        return with_names(top, &["reset", "--quiet"], names);
    }
    // The names gone: a folder may have one now, and `git add` would take
    // all that is in it.
    let gone = changes.iter().flat_map(|c| match c.kind {
        Kind::Deleted => &c.names[..],
        _ => &c.names[1..],
    });
    let input = list(gone);
    if !input.is_empty() {
        let mut command = git(top);
        command.args(["update-index", "--add", "--remove", "-z", "--stdin"]);
        run_hooks(command, &input)?;
    }
    let there = changes.iter().filter(|c| c.kind != Kind::Deleted);
    with_names(top, &["add", "--all"], there.map(|c| &c.names[0]))
}

/// Writes these files as they are staged, over what is there.
pub(crate) fn restore(top: &Path, changes: &[&Change]) -> Result<(), String> {
    with_names(
        top,
        &["restore", "--worktree"],
        changes.iter().map(|c| &c.names[0]),
    )
}

/// Each name, then a zero.
fn list<'a>(names: impl Iterator<Item = &'a Vec<u8>>) -> Vec<u8> {
    let bytes = names.flat_map(|name| name.iter().copied().chain([0]));
    bytes.collect()
}

/// Runs git on these files, if any: with none, it would take them all.
fn with_names<'a>(
    top: &Path,
    args: &[&str],
    names: impl Iterator<Item = &'a Vec<u8>>,
) -> Result<(), String> {
    let input = list(names);
    if input.is_empty() {
        return Ok(());
    }
    let mut command = git(top);
    literal(&mut command);
    // By the input: a command line has a maximum length.
    command.args(args);
    command.args(["--pathspec-from-file=-", "--pathspec-file-nul"]);
    run_hooks(command, &input).map(drop)
}

/// Commits what is staged, if it is still what was `shown`: another program
/// may have staged more.
pub fn commit(shown: &Status, message: &str, running: &Running) -> Result<(), String> {
    let now = read_again(shown)?;
    if now.branch != shown.branch {
        return Err(format!(
            "Not committed: the branch changed, it is now {}. Commit again if it is right.",
            now.branch
        ));
    }
    if now.merging != shown.merging {
        return Err("Not committed: a merge began or ended. Commit again if it is right.".into());
    }
    let (now, listed) = (&now.staged, &shown.staged);
    if now.len() != listed.len() || !now.iter().zip(listed).all(|(a, b)| a.is_same(b)) {
        return Err(
            "Not committed: the staged files changed. Check them, then commit again.".into(),
        );
    }
    let mut command = git(&shown.top);
    command.args(["commit", "--quiet", "--file=-"].map(OsStr::new));
    match running.output(command, message.as_bytes()) {
        // Stopped, but in a hook that runs after the commit.
        Err(_) if running.is_stopped() && read_again(shown)?.head != shown.head => Ok(()),
        done => done.map(drop),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::path::{Path, PathBuf};

    use crate::running::Running;

    use super::{Error, Kind, Status, commit, diff, git, parse, run, stage, status};

    /// A repository in a temp folder, removed on drop.
    pub(crate) struct Repo(pub PathBuf);

    impl Repo {
        pub fn new(name: &str) -> Self {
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

        pub fn git(&self, args: &[&str]) -> String {
            let mut command = git(&self.0);
            command.args(args);
            String::from_utf8(run(command, b"").unwrap()).unwrap()
        }

        pub fn write(&self, name: &str, text: &str) {
            let path = self.0.join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }

        #[cfg(unix)]
        fn hook(&self, script: &str) {
            use std::os::unix::fs::PermissionsExt as _;
            let name = ".git/hooks/pre-commit";
            self.write(name, &format!("#!/bin/sh\n{script}\n"));
            let run = std::fs::Permissions::from_mode(0o755);
            std::fs::set_permissions(self.0.join(name), run).unwrap();
        }

        pub fn status(&self) -> Status {
            status(&self.0).unwrap()
        }

        /// As the panel does, just after it read the status.
        pub fn commit(&self, message: &str) -> Result<(), String> {
            commit(&self.status(), message, &Running::default())
        }

        pub fn stage_all(&self) {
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
        repo.write("[n].md", "pattern\n");
        repo.write("n.md", "n\n");
        repo.write("é'x.md", "e\n");
        let status = repo.status();
        assert_eq!((&*status.branch, &status.top), ("main", &repo.0));
        let names: Vec<_> = status.unstaged.iter().map(|c| &*c.path).collect();
        assert_eq!(names, ["[n].md", "n.md", "notes/a b.md", "é'x.md"]);

        stage(&repo.0, &status.unstaged[..1], true).unwrap();
        let status = repo.status();
        assert_eq!(listed(&status).0, [(Kind::Added, "[n].md".into())]);
        stage(&repo.0, &status.staged, false).unwrap();
        assert_eq!(repo.status().staged, []);
        stage(&repo.0, &[], true).unwrap();
        assert_eq!(repo.status().staged, [], "none is not all");

        repo.stage_all();
        repo.commit("First: é\n\n# kept\n").unwrap();
        assert_eq!(
            repo.git(&["log", "--format=%B"]).trim(),
            "First: é\n\n# kept"
        );
        let status = repo.status();
        assert_eq!((status.staged, status.unstaged), (vec![], vec![]));
        assert!(repo.commit("Nothing").is_err());
    }

    #[test]
    fn both_lists_deleted_and_renamed() {
        let repo = Repo::new("kinds");
        let text = "some text\nlong enough\nto be followed\n";
        for name in ["both.md", "gone.md", "old.md"] {
            repo.write(name, &format!("{name}\n{text}"));
        }
        repo.stage_all();
        repo.commit("First").unwrap();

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
    fn lines_and_diffs() {
        let repo = Repo::new("lines");
        repo.write("a.md", "one\ntwo\nthree\n");
        repo.write("old.md", "some text\nlong enough\nto be followed\n");
        repo.stage_all();
        let text = |change: &super::Change, staged| {
            let patch = diff(&repo.0, change, staged).unwrap();
            let lines = patch
                .lines
                .iter()
                .map(|l| format!("{:?} {}", l.tag, l.text));
            lines.collect::<Vec<_>>()
        };
        let staged = repo.status().staged;
        assert_eq!(staged[0].lines, Some((3, 0)), "before the first commit");
        assert_eq!(text(&staged[0], true).len(), 3);
        repo.commit("First").unwrap();

        std::fs::rename(repo.0.join("old.md"), repo.0.join("new.md")).unwrap();
        repo.stage_all();
        repo.write("a.md", "one\n2\nthree\nfour\n");
        repo.write("b.md", "new\nfile");
        repo.write("c.bin", "a\0b");
        let status = repo.status();
        assert_eq!(status.staged[0].lines, Some((0, 0)), "only renamed");
        assert!(text(&status.staged[0], true).is_empty());
        let lines: Vec<_> = status.unstaged.iter().map(|c| c.lines).collect();
        assert_eq!(lines, [Some((2, 1)), Some((2, 0)), None]);
        assert_eq!(
            text(&status.unstaged[0], false),
            [
                "Same one",
                "Removed two",
                "Added 2",
                "Same three",
                "Added four"
            ]
        );
        assert_eq!(
            text(&status.unstaged[1], false),
            ["Added new", "Added file"]
        );
        let binary = diff(&repo.0, &status.unstaged[2], false).unwrap();
        assert_eq!(binary.note, Some("Not a text file"));
    }

    #[test]
    fn a_conflict() {
        let repo = Repo::new("conflict");
        let save = |text: &str| {
            repo.write("a.md", text);
            repo.stage_all();
            repo.commit(text).unwrap();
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
        let patch = diff(&repo.0, &repo.status().unstaged[0], false).unwrap();
        assert_eq!(
            (patch.added, patch.removed),
            (4, 0),
            "the other side, the marks"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_hook_that_refuses_says_why() {
        let repo = Repo::new("hook");
        repo.hook("echo 'not today' >&2; exit 1");
        repo.write("a.md", "a\n");
        repo.stage_all();
        assert_eq!(repo.commit("First"), Err("not today".into()));
        assert_eq!(repo.status().staged.len(), 1);
    }

    /// It must see what it would for a commit from a terminal.
    #[cfg(unix)]
    #[test]
    fn a_hook_can_use_patterns() {
        let repo = Repo::new("pattern");
        repo.hook(
            "test -z \"$(git diff --cached --name-only -- '*.md')\" || { echo no md; exit 1; }",
        );
        repo.write("a.md", "a\n");
        repo.stage_all();
        assert_eq!(repo.commit("First"), Err("no md".into()));
    }

    #[test]
    fn commits_only_what_was_shown() {
        let repo = Repo::new("shown");
        repo.write("a.md", "a\n");
        repo.stage_all();
        let shown = repo.status();
        // Another file, then another text, then another branch.
        repo.write("b.md", "b\n");
        repo.git(&["add", "b.md"]);
        let changed = |shown: &Status| commit(shown, "First", &Running::default()).unwrap_err();
        assert!(changed(&shown).contains("staged files"));
        let shown = repo.status();
        repo.write("a.md", "secret\n");
        repo.git(&["add", "a.md"]);
        assert!(changed(&shown).contains("staged files"));
        let shown = repo.status();
        repo.git(&["checkout", "--quiet", "-b", "other"]);
        assert!(changed(&shown).contains("branch"));
        // A change not staged is no matter.
        let shown = repo.status();
        repo.write("a.md", "later\n");
        commit(&shown, "First", &Running::default()).unwrap();
        assert_eq!(repo.git(&["show", "HEAD:a.md"]), "secret\n");
    }

    #[test]
    fn a_file_now_a_folder() {
        let repo = Repo::new("folder");
        repo.write("foo", "a\n");
        repo.write("old", "some text\nlong enough\nto be followed\n");
        repo.stage_all();
        repo.commit("First").unwrap();
        std::fs::remove_file(repo.0.join("foo")).unwrap();
        repo.write("foo/secret", "s\n");
        let status = repo.status();
        assert_eq!(status.unstaged[0].kind, Kind::Deleted);
        stage(&repo.0, &status.unstaged[..1], true).unwrap();
        let (staged, unstaged) = listed(&repo.status());
        assert_eq!(staged, [(Kind::Deleted, "foo".into())]);
        assert_eq!(unstaged, [(Kind::New, "foo/secret".into())]);
        // Back, then all of it.
        stage(&repo.0, &repo.status().staged, false).unwrap();
        assert_eq!(repo.status().staged, []);
        repo.stage_all();
        assert_eq!(listed(&repo.status()).0.len(), 2);

        // Deleted, then back before the click: as it is now.
        std::fs::remove_file(repo.0.join("old")).unwrap();
        let status = repo.status();
        repo.write("old", "back\n");
        stage(&repo.0, &status.unstaged, true).unwrap();
        let (staged, _) = listed(&repo.status());
        assert!(
            staged.contains(&(Kind::Modified, "old".into())),
            "{staged:?}"
        );
    }

    #[test]
    fn not_a_repository() {
        assert_eq!(status(Path::new("/")), Err(Error::NotARepository));
    }

    /// Not until the program it started ends.
    #[cfg(unix)]
    #[test]
    fn a_hook_with_a_program_in_the_background() {
        let repo = Repo::new("background");
        repo.hook("echo started; sleep 6 &");
        repo.write("a.md", "a\n");
        repo.stage_all();
        let start = std::time::Instant::now();
        repo.commit("First").unwrap();
        assert!(start.elapsed().as_secs() < 5);
        repo.hook("sleep 6 & echo no >&2; exit 1");
        repo.write("a.md", "b\n");
        repo.stage_all();
        assert_eq!(repo.commit("Second"), Err("no".into()));
        assert!(start.elapsed().as_secs() < 5);
    }

    /// Those named by the repository, or by one inside it: only when asked
    /// to stage.
    #[cfg(unix)]
    #[test]
    fn reading_runs_no_program() {
        let sub = Repo::new("programs-sub");
        sub.write("a.md", "a\n");
        sub.stage_all();
        sub.commit("First").unwrap();
        let repo = Repo::new("programs");
        repo.write(".gitattributes", "*.md filter=x\n*.txt filter=y.z\n");
        repo.write("a.md", "a\n");
        repo.write("a.txt", "a\n");
        let from = sub.0.display().to_string();
        let allow = "protocol.file.allow=always";
        repo.git(&["-c", allow, "submodule", "--quiet", "add", &from, "sub"]);
        repo.stage_all();
        repo.commit("First").unwrap();

        let ran = repo.0.join(".git/ran");
        let program = format!("touch '{}'; tr a-z A-Z", ran.display());
        repo.git(&["config", "filter.x.clean", &program]);
        repo.git(&["config", "filter.x.required", "true"]);
        // From another file.
        let quoted = program.replace('"', "\\\"");
        repo.write(
            ".git/more",
            &format!("[filter \"y.z\"]\nclean = \"{quoted}\"\n"),
        );
        repo.git(&["config", "include.path", "more"]);
        repo.git(&["-C", "sub", "config", "filter.x.clean", &program]);
        repo.git(&["-C", "sub", "config", "core.fsmonitor", &program]);
        repo.write("sub/.gitattributes", "*.md filter=x\n");
        for name in ["a.md", "a.txt", "sub/a.md"] {
            repo.write(name, "b\n");
        }
        let status = repo.status();
        let (_, unstaged) = listed(&status);
        let modified = |name: &str| (Kind::Modified, name.to_string());
        assert_eq!(unstaged, [modified("a.md"), modified("a.txt")]);
        for change in &status.unstaged {
            assert_eq!(change.lines, Some((1, 1)));
            assert_eq!(diff(&repo.0, change, false).unwrap().added, 1);
        }
        assert!(!ran.exists());
        // Without it, git would store another text than from a terminal.
        repo.stage_all();
        assert!(ran.exists());
        assert_eq!(repo.git(&["show", ":a.md"]), "B\n");
    }

    /// Those of the user stay, even when the repository changes them.
    #[test]
    fn filters_of_the_user() {
        let settings = [
            ("global", "filter.lfs.clean\nlfs clean"),
            ("global", "filter.lfs.required\ntrue"),
            ("global", "filter.other.clean\nother"),
            ("local", "filter.lfs.process\nevil"),
            ("worktree", "filter.a.b=c.smudge\nevil"),
            ("local", "core.bare\nfalse"),
            ("local", "filter.none.required"),
        ];
        let output = settings.map(|(scope, setting)| format!("{scope}\0{setting}\0"));
        let changed = super::filters_to_change(output.concat().as_bytes());
        let text = |bytes: Vec<u8>| String::from_utf8(bytes).unwrap();
        let changed: Vec<_> = changed
            .into_iter()
            .map(|(key, value)| format!("{}={}", text(key), text(value)))
            .collect();
        assert_eq!(
            changed,
            [
                "filter.a.b=c.clean=",
                "filter.a.b=c.smudge=",
                "filter.a.b=c.process=",
                "filter.a.b=c.required=false",
                "filter.lfs.clean=lfs clean",
                "filter.lfs.smudge=",
                "filter.lfs.process=",
                "filter.lfs.required=true",
            ]
        );
    }

    #[test]
    fn the_diff_of_a_file_no_longer_new() {
        let repo = Repo::new("no-longer-new");
        repo.write("a.md", "a\nb\n");
        let new = repo.status().unstaged.remove(0);
        let lines = || {
            let patch = diff(&repo.0, &new, false).unwrap();
            (patch.added, patch.removed)
        };
        assert_eq!(lines(), (2, 0));
        repo.stage_all();
        assert_eq!(lines(), (0, 0));
        repo.commit("First").unwrap();
        repo.write("a.md", "a\nc\n");
        assert_eq!(lines(), (1, 1));
    }

    #[test]
    fn a_conflict_with_a_file_deleted() {
        let repo = Repo::new("deleted-conflict");
        let write = |names: &[&str], text: &str| {
            for name in names {
                repo.write(name, text);
            }
            repo.git(&["add", "--all"]);
            repo.git(&["commit", "--quiet", "--message", text]);
        };
        write(&["ours", "theirs"], "one\n");
        repo.git(&["checkout", "--quiet", "-b", "other"]);
        repo.git(&["rm", "--quiet", "theirs"]);
        write(&["ours"], "two\n");
        repo.git(&["checkout", "--quiet", "main"]);
        repo.git(&["rm", "--quiet", "ours"]);
        write(&["theirs"], "three\n");
        let mut merge = git(&repo.0);
        merge.args(["merge", "other"]);
        run(merge, b"").unwrap_err();
        let notes = repo.status().unstaged.into_iter().map(|change| {
            assert_eq!(change.kind, Kind::Conflict);
            diff(&repo.0, &change, false).unwrap().note
        });
        let notes: Vec<_> = notes.collect();
        assert_eq!(
            notes,
            [
                Some("Deleted on our side of the merge, changed on the other"),
                Some("Changed on our side of the merge, deleted on the other"),
            ]
        );
    }

    /// Settings that change what git prints.
    #[test]
    fn settings_of_the_user() {
        let sub = Repo::new("settings-sub");
        sub.write("a", "a\n");
        sub.stage_all();
        sub.commit("First").unwrap();
        let repo = Repo::new("settings");
        repo.git(&["config", "status.renames", "false"]);
        repo.git(&["config", "diff.submodule", "log"]);
        repo.write("old", "some text\nlong enough\nto be followed\n");
        let from = sub.0.display().to_string();
        let allow = "protocol.file.allow=always";
        repo.git(&["-c", allow, "submodule", "--quiet", "add", &from, "sub"]);
        repo.stage_all();
        repo.commit("First").unwrap();
        repo.git(&["mv", "old", "new"]);
        let identity = ["-c", "user.name=T", "-c", "user.email=t@example.com"];
        let commit = ["commit", "--quiet", "--allow-empty", "--message=Second"];
        let sign = ["-c", "commit.gpgsign=false"];
        repo.git(&[&["-C", "sub"], &identity[..], &sign[..], &commit[..]].concat());
        let status = repo.status();
        let (staged, unstaged) = listed(&status);
        assert_eq!(staged, [(Kind::Renamed, "new".into())]);
        assert_eq!(status.staged[0].lines, Some((0, 0)));
        assert_eq!(unstaged, [(Kind::Modified, "sub".into())]);
        let patch = diff(&repo.0, &status.unstaged[0], false).unwrap();
        assert_eq!((patch.added, patch.removed), (1, 1));
    }
}
