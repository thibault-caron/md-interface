//! The commits, and what one of them changed, from the `git` program. As in
//! `git.rs`: no GPUI, everything blocks.

use std::{collections::HashMap, path::Path};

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
    let mut command = printing(
        top,
        &[
            "log",
            "-z",
            "--decorate=short",
            "--date=format-local:%Y-%m-%d",
        ],
    );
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
        command.args(["--no-relative", "--submodule=short", "--raw", "-z"]);
        command.args(args).arg(id);
        command
    };
    let list = |renames| {
        let listed = run(show(&[renames, "--numstat"]), b"")?;
        let (mut listed, counts) = parse_list(&listed);
        let counts = parse_counts(counts);
        for one in &mut listed {
            one.file.lines = counts.get(&one.names[0]).copied();
        }
        Ok::<_, String>(listed)
    };
    let changed = |one: &Listed| one.file.lines.map_or(0, |(added, removed)| added + removed);
    let total = |list: &[Listed]| list.iter().map(changed).sum::<usize>();
    let mut renames = "--find-renames";
    let mut listed = list(renames)?;
    if total(&listed) > MAX_CHANGED {
        // With files left out, git would find other renames than these.
        renames = "--no-renames";
        listed = list(renames)?;
    }

    // The biggest ones are left out until the others are few enough.
    let mut left = total(&listed);
    let mut by_size: Vec<_> = (0..listed.len()).collect();
    by_size.sort_by_key(|&ix| std::cmp::Reverse(changed(&listed[ix])));
    let mut left_out = Vec::new();
    for ix in by_size {
        if left <= MAX_CHANGED {
            break;
        }
        left -= changed(&listed[ix]);
        left_out.push(ix);
    }

    // By name: leaving a file out can leave others out, those of a folder
    // that took its name.
    let mut patches = Some(HashMap::new());
    if left_out.len() <= MAX_LEFT_OUT && left_out.len() < listed.len() {
        let mut command = show(&[renames, "--patch", "--unified=3"]);
        command.args(["--", ":(top)"]);
        for name in left_out.iter().flat_map(|&ix| &listed[ix].names) {
            command.arg(name_arg(&[b":(top,exclude,literal)", &name[..]].concat()));
        }
        patches = parse_patches(&run(command, b"")?);
    }
    let files = listed.into_iter().map(|one| {
        let mut file = one.file;
        file.patch = match &mut patches {
            None => Patch::note("Git's answer was not understood: no line is shown"),
            Some(patches) => match patches.remove(&one.names[0]) {
                Some(patch) => patch,
                None if left_out.is_empty() => Patch::note("No changed lines"),
                None => Patch::note("Too many changes to show"),
            },
        };
        if file.old.is_some() && file.lines == Some((0, 0)) {
            file.patch.note = Some("Renamed, without changes");
        }
        file
    });
    Ok(files.collect())
}

/// A file as `git show --raw -z` lists it.
struct Listed {
    file: File,
    /// To give git; the old one too.
    names: Vec<Vec<u8>>,
    /// Patches it has: one to remove it and one to add it, when a file
    /// became a link for instance.
    parts: usize,
}

/// Reads `git show --raw -z`: the files, and what comes after them.
fn parse_list(output: &[u8]) -> (Vec<Listed>, &[u8]) {
    let mut listed = Vec::new();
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
        listed.push(Listed {
            file: File {
                kind: kind(letter).unwrap_or(Kind::Modified),
                path: text(&path),
                old: old.as_ref().map(text),
                lines: None,
                patch: Patch::default(),
            },
            names: [path].into_iter().chain(old).collect(),
            parts: if letter == b'T' { 2 } else { 1 },
        });
    }
    (listed, rest)
}

/// Reads `git show --raw -z --patch`: the patches by name. The list says
/// whose they are: they come in the same order.
fn parse_patches(output: &[u8]) -> Option<HashMap<Vec<u8>, Patch>> {
    let (listed, rest) = parse_list(output);
    let rest = rest.strip_prefix(b"\0").unwrap_or(rest);
    let parts: Vec<_> = listed.iter().map(|one| one.parts).collect();
    let patches = Patch::parse_files(&String::from_utf8_lossy(rest), &parts)?;
    let names = listed.into_iter().map(|mut one| one.names.swap_remove(0));
    Some(names.zip(patches).collect())
}

#[cfg(test)]
mod tests {
    use super::{Entry, ago, details, log, refs};
    use crate::git::tests::Repo;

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
        repo.git(&["config", "log.decorate", "full"]);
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
        use crate::git::Kind;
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
        repo.write("b1", "b\n");
        repo.write("b[1]", &"b\n".repeat(60_000));
        repo.write("c", "c\n");
        repo.stage_all();
        repo.commit("Big").unwrap();
        let id = &log(&repo.0, 0, 1).unwrap()[0].id;
        let files = details(&repo.0, id).unwrap().files;
        let added: Vec<_> = files.iter().map(|f| f.patch.added).collect();
        assert_eq!(added, [1, 1, 0, 1]);
        assert_eq!(files[2].patch.note, Some("Too many changes to show"));
        assert_eq!(files[2].lines, Some((60_000, 0)));
    }

    /// The lines added, by file.
    fn added(repo: &Repo) -> Vec<(String, String)> {
        let details = details(&repo.0, &repo.status().head).unwrap();
        let files = details.files.iter().map(|file| {
            let lines = file.patch.lines.iter();
            let lines = lines.filter(|line| line.old.is_none() && line.new.is_some());
            let lines: Vec<_> = lines.map(|line| &*line.text).collect();
            let text = match lines.is_empty() {
                true => file.patch.note.unwrap_or_default().to_string(),
                false => lines.join(" "),
            };
            (file.path.clone(), text)
        });
        files.collect()
    }

    fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
        let own = |&(a, b): &(&str, &str)| (a.to_string(), b.to_string());
        list.iter().map(own).collect()
    }

    /// Each patch is the one of its file, also when some are missing.
    #[test]
    fn whose_patch() {
        let repo = Repo::new("log-whose");
        let big = |word: &str| format!("{word}\n").repeat(60_000);
        repo.write("notes", &big("big"));
        repo.write("same", "1\n2\n3\n4\n5\n6\n");
        repo.write("same2", "a\nb\nc\nd\ne\nf\n");
        repo.write("z", "z\n");
        repo.stage_all();
        repo.commit("One").unwrap();
        // A folder takes the name of the file left out.
        std::fs::remove_file(repo.0.join("notes")).unwrap();
        repo.write("notes/x", "x\n");
        // Two renames, more than git may look for.
        repo.git(&["config", "diff.renameLimit", "1"]);
        repo.git(&["mv", "same", "new"]);
        repo.git(&["mv", "same2", "new2"]);
        repo.write("new", "1\n2\n3\n4\n5\n6\n7\n");
        repo.write("z", "zz\n");
        repo.stage_all();
        repo.commit("Two").unwrap();
        let many = "Too many changes to show";
        let expected = [
            ("new", "1 2 3 4 5 6 7"),
            ("new2", "a b c d e f"),
            ("notes", many),
            ("notes/x", many),
            ("same", ""),
            ("same2", ""),
            ("z", "zz"),
        ];
        assert_eq!(added(&repo), pairs(&expected));
    }

    /// The same once made text, and a file that became a link.
    #[cfg(target_os = "linux")]
    #[test]
    fn whose_patch_with_odd_names() {
        use std::{ffi::OsStr, os::unix::ffi::OsStrExt as _};
        let repo = Repo::new("log-odd");
        let write = |name: &[u8], text: &str| {
            std::fs::write(repo.0.join(OsStr::from_bytes(name)), text).unwrap()
        };
        let names: [&[u8]; 4] = [b"\xe8", b"\xe9", b"a\nb", b"link"];
        repo.git(&["config", "core.quotePath", "false"]);
        for (name, text) in names.iter().zip(["1", "2", "3", "4"]) {
            write(name, text);
        }
        repo.stage_all();
        repo.commit("One").unwrap();
        for (name, text) in names.iter().zip(["one", "two", "three"]) {
            write(name, text);
        }
        std::fs::remove_file(repo.0.join("link")).unwrap();
        std::os::unix::fs::symlink("target", repo.0.join("link")).unwrap();
        repo.write("z", "z\n");
        repo.stage_all();
        repo.commit("Two").unwrap();
        let expected = [
            ("a\nb", "three"),
            ("link", "target"),
            ("z", "z"),
            ("\u{fffd}", "one"),
            ("\u{fffd}", "two"),
        ];
        assert_eq!(added(&repo), pairs(&expected));
    }

    /// Long lines took a minute to compare word by word.
    #[test]
    fn long_lines() {
        let repo = Repo::new("log-long");
        let text = |step: usize| {
            let line = |ix: usize| {
                let words = (0..900).map(|n| ((n * step + ix) % 997).to_string());
                words.collect::<Vec<_>>().join(" ") + "\n"
            };
            (0..1000).map(line).collect::<String>()
        };
        for step in [1, 7] {
            repo.write("a.md", &text(step));
            repo.stage_all();
            repo.commit("One").unwrap();
        }
        let start = std::time::Instant::now();
        let details = details(&repo.0, &repo.status().head).unwrap();
        assert_eq!(details.files[0].patch.lines.len(), 2000);
        let took = start.elapsed();
        assert!(took < std::time::Duration::from_secs(10), "{took:?}");
    }
}
