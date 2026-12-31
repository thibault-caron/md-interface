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
    // The same one: where `A.md` and `a.md` are one name.
    let same = || shared::path::canonical(from) == shared::path::canonical(to);
    if to.symlink_metadata().is_ok() && !same() {
        return Err(said(to, std::io::ErrorKind::AlreadyExists.into()));
    }
    let parent = to.parent().unwrap_or(to);
    let made = std::fs::create_dir_all(parent).and_then(|()| std::fs::rename(from, to));
    made.map_err(|err| said(to, err))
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
}
