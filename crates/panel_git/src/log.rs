//! The commits, and what one of them changed, from the `git` program. As in
//! `git.rs`: no GPUI, everything blocks.

use std::path::Path;

use crate::{
    git::{Kind, kind, name_arg, parse_counts, reading, run},
    patch::Patch,
};

/// More lines changed by one commit are not shown: its biggest files are
/// left out.
const MAX_CHANGED: usize = 50_000;
/// More files left out: none is shown, as a command line has a maximum
/// length.
const MAX_LEFT_OUT: usize = 100;
/// The rest of a longer message is not shown.
const MAX_MESSAGE: usize = 20_000;

/// A commit, in the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub id: String,
    pub author: String,
    /// In seconds, as the system's clock.
    pub time: u64,
    /// The day, for one not recent.
    pub day: String,
    /// Branches and tags on it.
    pub refs: Vec<String>,
    pub subject: String,
}

/// A commit, to show.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Details {
    pub author: String,
    pub email: String,
    pub date: String,
    /// More than one: a merge, shown as what it brought to the first.
    pub parents: usize,
    pub subject: String,
    /// The message after its first line.
    pub body: String,
    pub files: Vec<File>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct File {
    pub kind: Kind,
    pub path: String,
    /// Before it was renamed.
    pub old: Option<String>,
    /// Added and removed; `None`: not a text.
    pub lines: Option<(usize, usize)>,
    pub patch: Patch,
}

/// `git log` or `git show`, whatever the user's settings. No signature
/// checked: that runs a program the repository may name.
fn printing(top: &Path, args: &[&str]) -> std::process::Command {
    let settings = ["-c", "log.showSignature=false", "-c", "log.showRoot=true"];
    let mut command = reading(top, &settings);
    command.args(args).arg("--encoding=UTF-8");
    command
}

/// The commits of the current branch, the last one first.
pub fn log(top: &Path, skip: usize, count: usize) -> Result<Vec<Entry>, String> {
    let mut command = printing(top, &["log", "-z", "--date=format-local:%Y-%m-%d"]);
    command.args([format!("--skip={skip}"), format!("--max-count={count}")]);
    command.arg("--format=tformat:%H%x00%an%x00%at%x00%ad%x00%D%x00%s");
    let output = run(command, b"")?;
    let text = String::from_utf8_lossy(&output);
    let fields: Vec<_> = text.split_terminator('\0').collect();
    let entries = fields.as_chunks::<6>().0.iter().map(|fields| Entry {
        id: fields[0].into(),
        author: fields[1].into(),
        time: fields[2].parse().unwrap_or(0),
        day: fields[3].into(),
        refs: refs(fields[4]),
        subject: fields[5].into(),
    });
    Ok(entries.collect())
}

/// Reads `HEAD -> main, tag: v1, origin/main`.
fn refs(text: &str) -> Vec<String> {
    let names = text.split(", ").map(|name| {
        let name = name.strip_prefix("HEAD -> ").unwrap_or(name);
        name.strip_prefix("tag: ").unwrap_or(name)
    });
    let names = names.filter(|name| !name.is_empty() && *name != "HEAD");
    names.map(Into::into).collect()
}

/// How long ago, or the day after a week.
pub fn ago(entry: &Entry, now: u64) -> String {
    let past = now.saturating_sub(entry.time);
    match past {
        0..60 => "now".into(),
        60..3600 => format!("{} min ago", past / 60),
        3600..86_400 => format!("{} h ago", past / 3600),
        86_400..172_800 => "1 day ago".into(),
        172_800..604_800 => format!("{} days ago", past / 86_400),
        _ => entry.day.clone(),
    }
}

/// The commit `id`, with what it changed.
pub fn details(top: &Path, id: &str) -> Result<Details, String> {
    let format = "--format=tformat:%an%x00%ae%x00%ad%x00%P%x00%B";
    let date = "--date=format-local:%Y-%m-%d %H:%M";
    let about = printing(top, &["show", "--no-patch", date, format, id]);
    let about = run(about, b"")?;
    let about = String::from_utf8_lossy(&about);
    let mut about = about.splitn(5, '\0');
    let mut field = || about.next().unwrap_or_default().trim();
    let (author, email, date) = (field().into(), field().into(), field().into());
    let parents = field().split_whitespace().count();
    let message: String = field().chars().take(MAX_MESSAGE).collect();
    let (subject, body) = message.split_once('\n').unwrap_or((&message, ""));
    Ok(Details {
        author,
        email,
        date,
        parents,
        subject: subject.trim().into(),
        body: body.trim().into(),
        files: files(top, id)?,
    })
}

fn files(top: &Path, id: &str) -> Result<Vec<File>, String> {
    let show = |args: &[&str]| {
        let mut command = printing(top, &["show", "--format=", "--diff-merges=first-parent"]);
        command.args(["--no-ext-diff", "--no-textconv", "--no-color"]);
        command.args(["--no-relative", "--find-renames", "--submodule=short"]);
        command.args(args).arg(id);
        command
    };
    let (mut files, names) = parse_files(&run(show(&["--raw", "--numstat", "-z"]), b"")?);

    // The biggest ones are left out until the others are few enough.
    let changed = |file: &File| file.lines.map_or(0, |(added, removed)| added + removed);
    let mut left: usize = files.iter().map(changed).sum();
    let mut by_size: Vec<_> = (0..files.len()).collect();
    by_size.sort_by_key(|&ix| std::cmp::Reverse(changed(&files[ix])));
    let mut left_out = vec![false; files.len()];
    let mut count = 0;
    for ix in by_size {
        if left <= MAX_CHANGED {
            break;
        }
        left -= changed(&files[ix]);
        (left_out[ix], count) = (true, count + 1);
    }
    let too_many = count > MAX_LEFT_OUT;

    let mut patches = Vec::new();
    if !too_many && count < files.len() {
        let mut command = show(&["--patch", "--unified=3"]);
        command.args(["--", ":(top)"]);
        for name in (names.iter().zip(&left_out)).filter_map(|(names, out)| out.then_some(names)) {
            for name in name {
                command.arg(name_arg(&[b":(top,exclude,literal)", &name[..]].concat()));
            }
        }
        patches = Patch::parse_files(&String::from_utf8_lossy(&run(command, b"")?));
    }
    // In the same order.
    let mut patches = patches.into_iter();
    for (file, left_out) in files.iter_mut().zip(left_out) {
        file.patch = match left_out || too_many {
            true => Patch::note("Too many changes to show"),
            false => patches.next().unwrap_or_default(),
        };
        if file.patch.lines.is_empty() && file.old.is_some() && !left_out {
            file.patch.note = Some("Renamed, without changes");
        }
    }
    Ok(files)
}

/// Reads `git show --raw --numstat -z`: the files, and the names of each to
/// give git (the old one too).
fn parse_files(output: &[u8]) -> (Vec<File>, Vec<Vec<Vec<u8>>>) {
    let (mut files, mut names) = (Vec::new(), Vec::new());
    let mut rest = output;
    let next = |rest: &mut &[u8]| {
        let end = rest.iter().position(|&b| b == 0).unwrap_or(rest.len());
        let field = rest[..end].to_vec();
        *rest = rest.get(end + 1..).unwrap_or_default();
        field
    };
    while rest.starts_with(b":") {
        // `:100644 100644 94ebaf9 94ebaf9 R100`, then the names.
        let about = next(&mut rest);
        let letter = about.split(|&b| b == b' ').nth(4).and_then(|s| s.first());
        let letter = letter.copied().unwrap_or(b'M');
        let old = matches!(letter, b'R' | b'C').then(|| next(&mut rest));
        let path = next(&mut rest);
        let text = |name: &Vec<u8>| String::from_utf8_lossy(name).into_owned();
        files.push(File {
            kind: kind(letter).unwrap_or(Kind::Modified),
            path: text(&path),
            old: old.as_ref().map(text),
            lines: None,
            patch: Patch::default(),
        });
        names.push([path].into_iter().chain(old).collect::<Vec<_>>());
    }
    let counts = parse_counts(rest);
    for (file, names) in files.iter_mut().zip(&names) {
        file.lines = counts.get(&names[0]).copied();
    }
    (files, names)
}

#[cfg(test)]
mod tests {
    use super::{Entry, ago, details, log, refs};
    use crate::git::{Kind, tests::Repo};

    #[test]
    fn the_commits() {
        let repo = Repo::new("log");
        for name in ["One", "Two, three", "É"] {
            repo.write("a.md", name);
            repo.stage_all();
            repo.commit(name).unwrap();
        }
        repo.git(&["tag", "v1", "HEAD~1"]);
        // Would run a program, and print more.
        repo.git(&["config", "log.showSignature", "true"]);
        let all = log(&repo.0, 0, 10).unwrap();
        let subjects: Vec<_> = all.iter().map(|c| &*c.subject).collect();
        assert_eq!(subjects, ["É", "Two, three", "One"]);
        assert_eq!((&*all[0].author, all[0].id.len()), ("Test", 40));
        assert_eq!(
            (&all[0].refs[..], &all[1].refs[..]),
            (&["main".into()][..], &["v1".into()][..])
        );
        assert_eq!(log(&repo.0, 1, 1).unwrap(), all[1..2]);
        assert_eq!(log(&repo.0, 3, 10).unwrap(), []);
        assert_eq!(
            refs("HEAD -> main, tag: v1, origin/main"),
            ["main", "v1", "origin/main"]
        );
        assert!(refs("HEAD").is_empty());
    }

    #[test]
    fn how_long_ago() {
        let mut entry = Entry {
            time: 1_000_000,
            day: "2026-12-29".into(),
            ..log_entry()
        };
        let said = |past: u64| ago(&entry, 1_000_000 + past);
        let past = [0, 120, 7300, 90_000, 200_000, 700_000].map(said);
        assert_eq!(
            past,
            [
                "now",
                "2 min ago",
                "2 h ago",
                "1 day ago",
                "2 days ago",
                "2026-12-29"
            ]
        );
        // A clock ahead of ours.
        entry.time += 50;
        assert_eq!(ago(&entry, 1_000_000), "now");
    }

    fn log_entry() -> Entry {
        Entry {
            id: String::new(),
            author: String::new(),
            time: 0,
            day: String::new(),
            refs: Vec::new(),
            subject: String::new(),
        }
    }

    /// Each file gets its own patch, whatever its kind.
    #[cfg(unix)]
    #[test]
    fn what_a_commit_changed() {
        use std::os::unix::fs::{PermissionsExt as _, symlink};
        let repo = Repo::new("details");
        // Settings that would change what is printed.
        repo.git(&["config", "log.showRoot", "false"]);
        repo.git(&["config", "diff.renames", "false"]);
        repo.git(&["config", "diff.noprefix", "true"]);
        for (name, text) in [
            ("bin", "a\0b"),
            ("gone", "bye\n"),
            ("link", "x\n"),
            ("mode", "m\n"),
            ("old", "1\n2\n3\n4\n"),
        ] {
            repo.write(name, text);
        }
        repo.stage_all();
        repo.commit("First\n\nWhy, and\nhow.\n").unwrap();
        repo.write("bin", "a\0c");
        std::fs::remove_file(repo.0.join("gone")).unwrap();
        std::fs::remove_file(repo.0.join("link")).unwrap();
        symlink("old", repo.0.join("link")).unwrap();
        let run = std::fs::Permissions::from_mode(0o755);
        std::fs::set_permissions(repo.0.join("mode"), run).unwrap();
        repo.git(&["mv", "old", "sub é.md"]);
        repo.write("text", "diff --git a/x b/x\n");
        repo.git(&["add", "--all"]);
        repo.commit("Second").unwrap();

        let ids: Vec<_> = log(&repo.0, 0, 9).unwrap();
        let first = details(&repo.0, &ids[1].id).unwrap();
        assert_eq!((&*first.subject, &*first.body), ("First", "Why, and\nhow."));
        assert_eq!(
            (&*first.author, &*first.email),
            ("Test", "test@example.com")
        );
        assert_eq!((first.parents, first.files.len()), (0, 5));
        assert_eq!(first.files[4].patch.added, 4);

        let second = details(&repo.0, &ids[0].id).unwrap();
        let files = second.files.iter().map(|f| {
            let lines = (f.patch.added, f.patch.removed);
            (&*f.path, f.kind, lines, f.patch.note)
        });
        let not_text = Some("Not a text file");
        let none = Some("No changed lines");
        let renamed = Some("Renamed, without changes");
        assert_eq!(
            files.collect::<Vec<_>>(),
            [
                ("bin", Kind::Modified, (0, 0), not_text),
                ("gone", Kind::Deleted, (0, 1), None),
                ("link", Kind::Modified, (1, 1), None),
                ("mode", Kind::Modified, (0, 0), none),
                ("sub é.md", Kind::Renamed, (0, 0), renamed),
                ("text", Kind::Added, (1, 0), None),
            ]
        );
        assert_eq!(second.files[4].old.as_deref(), Some("old"));
    }

    /// As what it brought to the branch.
    #[test]
    fn a_merge() {
        let repo = Repo::new("log-merge");
        let commit = |name: &str| {
            repo.write(name, "a\n");
            repo.stage_all();
            repo.commit(name).unwrap();
        };
        commit("base");
        repo.git(&["checkout", "--quiet", "-b", "other"]);
        commit("theirs");
        repo.git(&["checkout", "--quiet", "main"]);
        commit("ours");
        repo.git(&["merge", "--quiet", "--no-edit", "other"]);
        let merge = &log(&repo.0, 0, 1).unwrap()[0];
        let merge = details(&repo.0, &merge.id).unwrap();
        assert_eq!(merge.parents, 2);
        let files: Vec<_> = merge.files.iter().map(|f| &*f.path).collect();
        assert_eq!(files, ["theirs"]);
        assert_eq!(merge.files[0].patch.added, 1);
    }

    #[test]
    fn a_big_file_is_left_out() {
        let repo = Repo::new("log-big");
        repo.write("a", "a\n");
        // A name git could take for a pattern.
        repo.write("b[1]*", &"b\n".repeat(60_000));
        repo.write("c", "c\n");
        repo.stage_all();
        repo.commit("Big").unwrap();
        let id = &log(&repo.0, 0, 1).unwrap()[0].id;
        let files = details(&repo.0, id).unwrap().files;
        let added: Vec<_> = files.iter().map(|f| f.patch.added).collect();
        assert_eq!(added, [1, 0, 1]);
        assert_eq!(files[1].patch.note, Some("Too many changes to show"));
        assert_eq!(files[1].lines, Some((60_000, 0)));
    }
}
