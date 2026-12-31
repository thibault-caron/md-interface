//! Path helpers that behave the same on every OS.

use std::path::{Component, Path, PathBuf};

/// The file's canonical path, or `path` itself if it can't be resolved
/// (e.g. it doesn't exist). Resolves symlinks and, on Windows, the on-disk
/// letter case, so two spellings of one file compare equal. Unlike
/// `std::fs::canonicalize`, avoids `\\?\` prefixes on Windows when possible.
pub fn canonical(path: &Path) -> PathBuf {
    dunce::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// The last part of `path`, to show; all of it if it has none (`/`).
pub fn name(path: &Path) -> String {
    let name = path.file_name().unwrap_or(path.as_os_str());
    name.to_string_lossy().into_owned()
}

/// `path` once `from` is `to`; `None` if it is not `from`, nor in it.
pub fn moved(path: &Path, from: &Path, to: &Path) -> Option<PathBuf> {
    let rest = path.strip_prefix(from).ok()?;
    Some(match rest.as_os_str().is_empty() {
        true => to.to_path_buf(),
        false => to.join(rest),
    })
}

/// `path` from the folder `base` (`../images/a.png`), both absolute; `None`
/// if they are on different drives.
pub fn relative(path: &Path, base: &Path) -> Option<PathBuf> {
    let (mut to, mut from) = (path.components().peekable(), base.components().peekable());
    if to.peek() != from.peek() {
        return None;
    }
    while to.peek().is_some() && to.peek() == from.peek() {
        to.next();
        from.next();
    }
    Some(from.map(|_| Component::ParentDir).chain(to).collect())
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{canonical, moved, relative};

    #[test]
    fn different_spellings_of_one_file_match() {
        let dir = std::env::temp_dir().join(format!("mdi-path-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        let file = dir.join("a.md");
        std::fs::write(&file, "").unwrap();

        assert_eq!(canonical(&file), canonical(&dir.join("sub/../a.md")));
        assert_ne!(canonical(&file), canonical(&dir.join("b.md")));
        #[cfg(windows)]
        assert_eq!(canonical(&file), canonical(&dir.join("A.MD")));

        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn relative_to_a_folder() {
        let at = |path| relative(Path::new(path), Path::new("/a/b"));
        assert_eq!(at("/a/b/c/d.png"), Some("c/d.png".into()));
        assert_eq!(at("/a/c/d.png"), Some("../c/d.png".into()));
        assert_eq!(at("/d.png"), Some("../../d.png".into()));
        #[cfg(windows)]
        assert_eq!(relative(Path::new("D:/a.png"), Path::new("C:/a")), None);
    }

    #[test]
    fn what_is_in_a_folder_moves() {
        let at = |path| moved(Path::new(path), Path::new("/a/b"), Path::new("/a/c"));
        assert_eq!(at("/a/b"), Some("/a/c".into()));
        assert_eq!(at("/a/b/d.md"), Some("/a/c/d.md".into()));
        assert_eq!(at("/a/bb"), None);
    }
}
