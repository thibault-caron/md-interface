//! What the tree does to files: no GPUI, everything blocks.

use std::path::{Component, Path, PathBuf};

/// Where a file named `typed` goes in `folder`: folders may come before the
/// name (`notes/today.md`), but not lead out of `folder`.
pub fn place(folder: &Path, typed: &str) -> Result<PathBuf, String> {
    let typed = Path::new(typed.trim());
    let inside = |c: Component| matches!(c, Component::Normal(_));
    match typed.as_os_str().is_empty() || !typed.components().all(inside) {
        true => Err(format!("\"{}\" can't be a name here", typed.display())),
        false => Ok(folder.join(typed)),
    }
}

/// Makes an empty file, or a folder, and the folders it is in.
pub fn create(path: &Path, folder: bool) -> Result<(), String> {
    let parent = path.parent().unwrap_or(path);
    let made = std::fs::create_dir_all(parent).and_then(|()| match folder {
        true => std::fs::create_dir(path),
        // Fails if there is one.
        false => std::fs::File::create_new(path).map(drop),
    });
    made.map_err(|err| said(path, err))
}

/// Renames a file or a folder; never over another one.
pub fn rename(from: &Path, to: &Path) -> Result<(), String> {
    if to.symlink_metadata().is_ok() && !is_one_name(from, to) {
        return Err(said(to, std::io::ErrorKind::AlreadyExists.into()));
    }
    let parent = to.parent().unwrap_or(to);
    let made = std::fs::create_dir_all(parent).and_then(|()| std::fs::rename(from, to));
    made.map_err(|err| said(to, err))
}

/// Whether `to`, which exists, is `from` in other letters, where `A.md` and
/// `a.md` are one name. Not a link to `from`, nor what `from` links to.
fn is_one_name(from: &Path, to: &Path) -> bool {
    let (Some(folder), Some(name)) = (to.parent(), to.file_name()) else {
        return false;
    };
    let lower = |path: &Path| path.file_name().map(|n| n.to_string_lossy().to_lowercase());
    let folder_of = |path: &Path| path.parent().map(shared::path::canonical);
    if from == to {
        return true;
    }
    if lower(from) != lower(to) || folder_of(from) != folder_of(to) {
        return false;
    }
    // Listed as it is written: then it is another file.
    std::fs::read_dir(folder)
        .is_ok_and(|mut entries| entries.all(|e| e.is_ok_and(|e| e.file_name() != name)))
}

fn said(path: &Path, err: std::io::Error) -> String {
    let name = path.file_name().unwrap_or(path.as_os_str());
    let name = name.to_string_lossy();
    match err.kind() {
        std::io::ErrorKind::AlreadyExists => format!("{name} exists already"),
        _ => format!("{name}: {err}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_is_lost() {
        let dir = std::env::temp_dir().join(format!("mdi-tree-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for refused in ["", " ", "..", "../a", "/a", "a/../../b", "."] {
            assert!(place(&dir, refused).is_err(), "{refused:?}");
        }
        let a = place(&dir, " sub/a.md ").unwrap();
        assert_eq!(a, dir.join("sub/a.md"));
        create(&a, false).unwrap();
        std::fs::write(&a, "a").unwrap();
        assert_eq!(create(&a, false).unwrap_err(), "a.md exists already");
        assert!(create(&a, true).is_err());
        let b = dir.join("b.md");
        std::fs::write(&b, "b").unwrap();
        assert_eq!(rename(&a, &b).unwrap_err(), "b.md exists already");
        assert_eq!(std::fs::read_to_string(&b).unwrap(), "b");
        rename(&a, &dir.join("c.md")).unwrap();
        assert_eq!(std::fs::read_to_string(dir.join("c.md")).unwrap(), "a");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A link renamed as its file would replace it.
    #[cfg(unix)]
    #[test]
    fn a_link_is_not_its_file() {
        let dir = std::env::temp_dir().join(format!("mdi-tree-link-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("real.md");
        std::fs::write(&file, "text").unwrap();
        for name in ["link.md", "REAL.md"] {
            let link = dir.join(name);
            // Where both are one name, there is no such link.
            if std::os::unix::fs::symlink(&file, &link).is_err() {
                continue;
            }
            assert!(rename(&link, &file).is_err());
            assert!(rename(&file, &link).is_err());
            assert_eq!(std::fs::read_to_string(&file).unwrap(), "text");
            assert!(link.is_symlink() && !file.is_symlink());
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// `A.md` for `a.md`, wherever the names are told apart or not.
    #[test]
    fn other_letters() {
        let dir = std::env::temp_dir().join(format!("mdi-tree-case-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.md"), "a").unwrap();
        rename(&dir.join("a.md"), &dir.join("A.md")).unwrap();
        let names = std::fs::read_dir(&dir).unwrap();
        let names: Vec<_> = names.map(|e| e.unwrap().file_name()).collect();
        assert_eq!(names, ["A.md"]);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
