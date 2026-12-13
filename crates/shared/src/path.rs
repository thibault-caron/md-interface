//! Path helpers that behave the same on every OS.

use std::path::{Path, PathBuf};

/// The file's canonical path, or `path` itself if it can't be resolved
/// (e.g. it doesn't exist). Resolves symlinks and, on Windows, the on-disk
/// letter case, so two spellings of one file compare equal. Unlike
/// `std::fs::canonicalize`, avoids `\\?\` prefixes on Windows when possible.
pub fn canonical(path: &Path) -> PathBuf {
    dunce::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// Whether `a` and `b` name the same file.
pub fn same_file(a: &Path, b: &Path) -> bool {
    a == b || canonical(a) == canonical(b)
}

#[cfg(test)]
mod tests {
    use super::same_file;

    #[test]
    fn different_spellings_of_one_file_match() {
        let dir = std::env::temp_dir().join(format!("mdi-path-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        let file = dir.join("a.md");
        std::fs::write(&file, "").unwrap();

        assert!(same_file(&file, &dir.join("sub/../a.md")));
        assert!(!same_file(&file, &dir.join("b.md")));
        #[cfg(windows)]
        assert!(same_file(&file, &dir.join("A.MD")));

        std::fs::remove_dir_all(&dir).unwrap();
    }
}
