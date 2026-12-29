//! Discarding changes that are not staged. What was on disk goes to the
//! system's trash first: it is the only copy. As in `git.rs`: no GPUI,
//! everything blocks.

use std::{fs, path::Path, time::Duration};

use crate::git::{Change, Kind, Status, name_arg, read_again, reading, restore, run};

/// Moves a file to the trash. Another in the tests.
pub type ToTrash = fn(&Path) -> Result<(), String>;

/// The system's. The only place that uses this library: it works, but its
/// author stopped it, so it may be changed for another.
pub fn to_trash(path: &Path) -> Result<(), String> {
    trash::delete(path).map_err(|err| err.to_string())
}

/// Not a conflict, whose sides git keeps apart, nor a repository inside
/// this one.
pub fn can_discard(change: &Change) -> bool {
    let known = matches!(change.kind, Kind::Modified | Kind::Deleted | Kind::New);
    known && !change.path.ends_with('/') && !change.inner
}

/// Puts back what is staged, or else committed; new files go away. `changes`
/// are of `shown`: nothing is done if they are others now.
pub fn discard(shown: &Status, changes: &[Change], to_trash: ToTrash) -> Result<(), String> {
    let now = read_again(shown)?;
    let there = |c: &&Change| now.unstaged.iter().any(|now| now.is_same(c));
    if now.head != shown.head || !changes.iter().all(|c| there(&c)) {
        return Err("Nothing discarded: the files changed. Check them, then try again.".into());
    }
    let top = &shown.top;
    if is_locked(top) {
        return Err(
            "Nothing discarded: another git is at work here. Try again after it \
                    (or remove .git/index.lock if none is)."
                .into(),
        );
    }
    let mut put_back = Vec::new();
    let mut failed = None;
    // The new files first: one may be where a file deleted was.
    let (gone, on_disk): (Vec<_>, Vec<_>) = changes.iter().partition(|c| c.kind == Kind::Deleted);
    for change in on_disk {
        let path = top.join(name_arg(change.file()));
        if let Err(said) = to_trash(&path) {
            let name = &change.path;
            failed = Some(format!(
                "{name} can't go to the trash, so it is kept: {said}"
            ));
            break;
        }
        if change.kind == Kind::Modified {
            put_back.push(change);
        }
    }
    if failed.is_none() {
        for change in gone {
            match in_the_way(top, &top.join(name_arg(change.file()))) {
                None => put_back.push(change),
                Some(what) => {
                    let name = &change.path;
                    failed = Some(format!("{name} is not put back: {what} is in its place"));
                }
            }
        }
    }
    // Also after a failure: these are in the trash.
    let not_back = put_all_back(top, &put_back).err();
    match (failed, not_back) {
        (None, None) => Ok(()),
        (Some(one), None) | (None, Some(one)) => Err(one),
        (Some(one), Some(other)) => Err(format!("{other}\n\n{one}")),
    }
}

/// Whether another git holds the lock that writing files needs.
fn is_locked(top: &Path) -> bool {
    let lock = reading(top, &["rev-parse", "--git-path", "index.lock"]);
    run(lock, b"").is_ok_and(|path| {
        let path = path.strip_suffix(b"\n").unwrap_or(&path);
        top.join(name_arg(path)).exists()
    })
}

/// Together, or else as many as can be: what was there is in the trash.
fn put_all_back(top: &Path, changes: &[&Change]) -> Result<(), String> {
    if restore(top, changes).is_ok() {
        return Ok(());
    }
    // Another git may have begun meanwhile.
    for _ in 0..10 {
        if !is_locked(top) {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let failed = changes.iter().filter_map(|change| {
        let said = restore(top, &[*change]).err()?;
        Some((*change, said))
    });
    let failed: Vec<_> = failed.collect();
    let Some((_, said)) = failed.first() else {
        return Ok(());
    };
    let names = failed.iter().take(5).map(|(change, _)| &*change.path);
    let mut names = names.collect::<Vec<_>>().join(", ");
    if failed.len() > 5 {
        names += &format!(" and {} more", failed.len() - 5);
    }
    let trashed = match failed.iter().any(|(c, _)| c.kind == Kind::Modified) {
        true => " What was on disk is in the trash.",
        false => "",
    };
    Err(format!(
        "Git could not put back {names}.{trashed}\n\n{said}"
    ))
}

/// What git would silently delete to write `path`: a file where one of its
/// folders was, or anything in its place but empty folders.
fn in_the_way(top: &Path, path: &Path) -> Option<String> {
    let name = |path: &Path| {
        let path = path.strip_prefix(top).unwrap_or(path);
        Some(path.display().to_string())
    };
    let folders = path.ancestors().skip(1).take_while(|p| *p != top);
    for folder in folders {
        if fs::symlink_metadata(folder).is_ok_and(|m| !m.is_dir()) {
            return name(folder);
        }
    }
    match fs::symlink_metadata(path) {
        Err(_) => None,
        Ok(there) if there.is_dir() && only_folders(path) => None,
        Ok(_) => name(path),
    }
}

fn only_folders(folder: &Path) -> bool {
    let Ok(entries) = fs::read_dir(folder) else {
        return false;
    };
    let mut entries = entries.map(|entry| entry.and_then(|e| Ok((e.file_type()?, e.path()))));
    entries.all(|entry| entry.is_ok_and(|(kind, path)| kind.is_dir() && only_folders(&path)))
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{can_discard, discard};
    use crate::git::{Status, stage, tests::Repo};

    /// Next to the file.
    fn aside(path: &Path) -> Result<(), String> {
        let mut to = path.as_os_str().to_owned();
        to.push(".trashed");
        std::fs::rename(path, to).map_err(|err| err.to_string())
    }

    fn all(repo: &Repo, shown: &Status) -> Result<(), String> {
        let changes = shown.unstaged.iter().filter(|c| can_discard(c));
        let trashed = |path: &str| path.ends_with(".trashed");
        let changes: Vec<_> = changes.filter(|c| !trashed(&c.path)).cloned().collect();
        assert_eq!(shown.top, repo.0);
        discard(shown, &changes, aside)
    }

    fn text(repo: &Repo, name: &str) -> Option<String> {
        std::fs::read_to_string(repo.0.join(name)).ok()
    }

    fn committed(name: &str) -> Repo {
        let repo = Repo::new(name);
        for file in ["a.md", "[a].md", "d/x.md", "gone.md"] {
            repo.write(file, "old\n");
        }
        repo.stage_all();
        repo.commit("one").unwrap();
        repo
    }

    #[test]
    fn puts_back() {
        let repo = committed("discard");
        // Staged, then changed: back to what is staged.
        repo.write("a.md", "staged\n");
        repo.stage_all();
        repo.write("a.md", "new\n");
        repo.write("[a].md", "star\n");
        repo.write("n/new.md", "new\n");
        std::fs::remove_file(repo.0.join("gone.md")).unwrap();
        // Only one, by its exact name.
        let shown = repo.status();
        let star = shown.unstaged.iter().find(|c| c.path == "[a].md").unwrap();
        discard(&shown, std::slice::from_ref(star), aside).unwrap();
        assert_eq!(text(&repo, "[a].md").as_deref(), Some("old\n"));
        assert_eq!(text(&repo, "[a].md.trashed").as_deref(), Some("star\n"));
        assert_eq!(text(&repo, "a.md").as_deref(), Some("new\n"));

        all(&repo, &repo.status()).unwrap();
        assert_eq!(text(&repo, "a.md").as_deref(), Some("staged\n"));
        assert_eq!(text(&repo, "a.md.trashed").as_deref(), Some("new\n"));
        assert_eq!(text(&repo, "gone.md").as_deref(), Some("old\n"));
        assert_eq!(text(&repo, "n/new.md"), None);
        assert_eq!(text(&repo, "n/new.md.trashed").as_deref(), Some("new\n"));
        assert_eq!(repo.status().staged.len(), 1, "still staged");
    }

    #[test]
    fn nothing_is_lost() {
        let repo = committed("discard-kept");
        // No trash: the file stays, and those before it are put back.
        repo.write("a.md", "new\n");
        repo.write("d/x.md", "new\n");
        let shown = repo.status();
        let only_a = |path: &Path| match path.ends_with("a.md") {
            true => aside(path),
            false => Err("no trash".into()),
        };
        let said = discard(&shown, &shown.unstaged, only_a).unwrap_err();
        assert_eq!(
            said,
            "d/x.md can't go to the trash, so it is kept: no trash"
        );
        assert_eq!(text(&repo, "a.md").as_deref(), Some("old\n"));
        assert_eq!(text(&repo, "d/x.md").as_deref(), Some("new\n"));

        // Staged meanwhile: not what was shown.
        let shown = repo.status();
        let change = shown.unstaged.iter().find(|c| c.path == "d/x.md").unwrap();
        stage(&repo.0, std::slice::from_ref(change), true).unwrap();
        let said = discard(&shown, std::slice::from_ref(change), aside).unwrap_err();
        assert!(said.starts_with("Nothing discarded"));
        assert_eq!(text(&repo, "d/x.md").as_deref(), Some("new\n"));
    }

    /// The files are in the trash: that is said, and the others are put back.
    #[test]
    fn git_fails_to_put_back() {
        let repo = committed("discard-fails");
        let lock = repo.0.join(".git/index.lock");
        repo.write("a.md", "new\n");
        repo.write("d/x.md", "new\n");
        std::fs::write(&lock, "").unwrap();
        let said = all(&repo, &repo.status()).unwrap_err();
        assert!(said.starts_with("Nothing discarded"), "{said}");
        assert_eq!(text(&repo, "a.md").as_deref(), Some("new\n"));
        std::fs::remove_file(&lock).unwrap();

        // Another git that begins just after the look, and stays.
        let shown = repo.status();
        let and_lock = |path: &Path| {
            let mut folder = path.parent().unwrap();
            while !folder.join(".git").exists() {
                folder = folder.parent().unwrap();
            }
            std::fs::write(folder.join(".git/index.lock"), "").unwrap();
            aside(path)
        };
        let said = discard(&shown, &shown.unstaged, and_lock).unwrap_err();
        assert!(said.starts_with("Git could not put back a.md, d/x.md."));
        assert!(said.contains("is in the trash"), "{said}");
        std::fs::remove_file(&lock).unwrap();
        repo.git(&["restore", "a.md", "d/x.md"]);

        // A filter that fails for one of them.
        repo.git(&["config", "filter.bad.clean", "cat"]);
        repo.git(&["config", "filter.bad.smudge", "false"]);
        repo.git(&["config", "filter.bad.required", "true"]);
        std::fs::write(repo.0.join(".git/info/attributes"), "a.md filter=bad\n").unwrap();
        for name in ["a.md.trashed", "d/x.md.trashed"] {
            std::fs::remove_file(repo.0.join(name)).unwrap();
        }
        repo.write("a.md", "newer\n");
        repo.write("d/x.md", "newer\n");
        let said = all(&repo, &repo.status()).unwrap_err();
        assert!(said.starts_with("Git could not put back a.md."), "{said}");
        assert_eq!(text(&repo, "a.md.trashed").as_deref(), Some("newer\n"));
        assert_eq!(text(&repo, "d/x.md").as_deref(), Some("old\n"));
    }

    /// Git deletes what is in the way without a word.
    #[test]
    fn in_the_way() {
        let repo = committed("discard-way");
        let one = |name: &str| {
            let shown = repo.status();
            let change = shown.unstaged.iter().find(|c| c.path == name).unwrap();
            discard(&shown, std::slice::from_ref(change), aside)
        };
        std::fs::remove_file(repo.0.join("gone.md")).unwrap();
        repo.write("gone.md/precious.md", "mine\n");
        std::fs::remove_dir_all(repo.0.join("d")).unwrap();
        repo.write("d", "mine\n");
        let said = one("gone.md").unwrap_err();
        assert_eq!(said, "gone.md is not put back: gone.md is in its place");
        let said = one("d/x.md").unwrap_err();
        assert_eq!(said, "d/x.md is not put back: d is in its place");
        assert_eq!(
            text(&repo, "gone.md/precious.md").as_deref(),
            Some("mine\n")
        );
        assert_eq!(text(&repo, "d").as_deref(), Some("mine\n"));

        // With them: they go to the trash first.
        one("d").unwrap();
        one("d/x.md").unwrap();
        assert_eq!(text(&repo, "d/x.md").as_deref(), Some("old\n"));
        assert_eq!(text(&repo, "d.trashed").as_deref(), Some("mine\n"));
    }

    #[test]
    fn not_a_repository_inside() {
        let repo = committed("discard-inside");
        let inner = repo.0.join("inner");
        std::fs::create_dir(&inner).unwrap();
        let inside = Repo(inner);
        inside.git(&["init", "--quiet"]);
        inside.git(&["config", "user.name", "T"]);
        inside.git(&["config", "user.email", "t@example.com"]);
        let commit = ["commit", "--quiet", "--no-gpg-sign", "--allow-empty", "-m"];
        inside.git(&[&commit[..], &["one"]].concat());
        assert!(!can_discard(&repo.status().unstaged[0]), "new");
        repo.git(&["add", "inner"]);
        inside.git(&[&commit[..], &["two"]].concat());
        let status = repo.status();
        assert_eq!(status.unstaged[0].path, "inner");
        assert!(!can_discard(&status.unstaged[0]));
    }
}
