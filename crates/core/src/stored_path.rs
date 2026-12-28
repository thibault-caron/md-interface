//! How the app's own files (`state.json`, the sessions) hold paths. As they
//! are; but in portable mode, those on the program's drive are relative to
//! the program, so they still work where that drive has another name.

use std::path::{Component, Path, PathBuf};

/// The program's folder in portable mode, resolved.
#[derive(Debug, Clone, Default)]
pub(crate) struct StoredPaths(Option<PathBuf>);

impl StoredPaths {
    pub fn portable(program_dir: &Path) -> Self {
        Self(Some(shared::path::canonical(program_dir)))
    }

    /// `path` (absolute) as text. A relative one starts with `./` or `../`
    /// and has `/` on every system. `None` if it is not Unicode, which JSON
    /// can't hold. In portable mode, reads the disk.
    pub fn store(&self, path: &Path) -> Option<String> {
        if let Some(base) = &self.0
            && same_drive(base, path)
        {
            return relative(base, path);
        }
        path.to_str().map(Into::into)
    }

    /// The path [`Self::store`] was given.
    pub fn read(&self, stored: &str) -> PathBuf {
        let Some(base) = &self.0 else {
            return stored.into();
        };
        // Not `is_relative`: one absolute on another system may seem so.
        if !stored.starts_with("./") && !stored.starts_with("../") {
            return stored.into();
        }
        let mut path = base.clone();
        for part in stored.split('/') {
            match part {
                "" | "." => {}
                ".." => drop(path.pop()),
                _ => path.push(part),
            }
        }
        path
    }
}

fn relative(base: &Path, path: &Path) -> Option<String> {
    let shared = base.components().zip(path.components());
    let shared = shared.take_while(|(a, b)| a == b).count();
    let up = base.components().count() - shared;
    let mut out = match up {
        0 => "./".to_string(),
        _ => "../".repeat(up),
    };
    let down = path.components().skip(shared).map(|part| match part {
        Component::Normal(part) => part.to_str(),
        // Not a resolved path.
        _ => None,
    });
    out += &down.collect::<Option<Vec<_>>>()?.join("/");
    Some(out)
}

#[cfg(unix)]
fn same_drive(base: &Path, path: &Path) -> bool {
    use std::os::unix::fs::MetadataExt as _;
    // A file may be gone: the folder it was in tells.
    let drive = |path: &Path| {
        let mut existing = path.ancestors().filter_map(|p| p.metadata().ok());
        existing.next().map(|meta| meta.dev())
    };
    path.is_absolute() && drive(base).is_some_and(|base| drive(path) == Some(base))
}

#[cfg(not(unix))]
fn same_drive(base: &Path, path: &Path) -> bool {
    // `C:`, or the machine and share.
    path.is_absolute() && base.components().next() == path.components().next()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn found_again_where_the_drive_moved() {
        let dir = std::env::temp_dir().join(format!("mdi-stored-{}", std::process::id()));
        for stick in ["here", "there"] {
            std::fs::create_dir_all(dir.join(stick).join("apps/mdi")).unwrap();
        }
        let dir = shared::path::canonical(&dir);
        let [here, there] = ["here", "there"].map(|name| dir.join(name));
        let [a, b] = [&here, &there].map(|stick| StoredPaths::portable(&stick.join("apps/mdi")));
        for (path, stored) in [
            ("notes/é.md", "../../notes/é.md"),
            ("apps/mdi/notes", "./notes"),
            ("apps/mdi", "./"),
            ("apps", "../"),
        ] {
            let path_in = |stick: &Path| stick.join(path).components().collect::<PathBuf>();
            assert_eq!(a.store(&path_in(&here)).as_deref(), Some(stored));
            assert_eq!(a.read(stored), path_in(&here));
            assert_eq!(b.read(stored), path_in(&there));
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn as_they_are_when_not_relative() {
        let normal = StoredPaths::default();
        let path = std::env::temp_dir().join("a.md");
        let stored = normal.store(&path).unwrap();
        assert_eq!(Path::new(&stored), path);
        assert_eq!(normal.read(&stored), path);
        // From another system.
        let portable = StoredPaths::portable(&std::env::temp_dir());
        for other in [r"D:\notes\a.md", "/mnt/notes/a.md"] {
            assert_eq!(portable.read(other), Path::new(other));
        }
        #[cfg(target_os = "linux")]
        assert_eq!(
            portable.store(Path::new("/proc/self")).unwrap(),
            "/proc/self"
        );
    }
}
