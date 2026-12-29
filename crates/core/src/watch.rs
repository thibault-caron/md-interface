//! Tells which files other programs change, in the folders asked for (not in
//! theirs: a big project costs nothing). Folders rather than files: many
//! programs save by putting a new file in place of the old one.
//!
//! Best effort: some drives (network ones) say nothing, so what matters is
//! also checked when the window is used again.

use std::{
    collections::HashSet,
    path::PathBuf,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use gpui_kit::{App, Task};
use notify::{
    Config, Event, EventKind, EventKindMask, RecommendedWatcher, RecursiveMode, Watcher as _,
    event::ModifyKind,
};

/// How often to look for a folder that is not there. Nothing tells of it when
/// it comes back: its own folder is not always watched.
const RETRY: Duration = Duration::from_secs(2);

/// What changed. Our own saves are told too.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    /// A file or folder in a folder watched, or this one itself. `None`:
    /// anything may have.
    pub path: Option<PathBuf>,
    /// Something appeared, went or was renamed; else only what it holds.
    pub names: bool,
}

/// Watches folders, until dropped.
pub struct FolderWatcher {
    shared: Arc<Shared>,
    /// The last call of `watch`, going on while a folder is not there.
    task: Mutex<Option<Task<()>>>,
}

struct Shared {
    changes: UnboundedSender<Change>,
    /// The folders asked for last.
    wanted: Mutex<HashSet<PathBuf>>,
    watching: Mutex<Watching>,
    /// Folders gone: watched again if they come back. Not in `watching`,
    /// locked while the thread that tells of them is waited for.
    gone: Arc<Mutex<HashSet<PathBuf>>>,
}

#[derive(Default)]
struct Watching {
    watcher: Option<RecommendedWatcher>,
    folders: HashSet<PathBuf>,
}

impl FolderWatcher {
    /// `None` if the app doesn't watch files.
    pub fn new(cx: &App) -> Option<(Self, UnboundedReceiver<Change>)> {
        cx.has_global::<crate::InApp>().then(Self::start)
    }

    fn start() -> (Self, UnboundedReceiver<Change>) {
        let (changes, receiver) = unbounded();
        let shared = Arc::new(Shared {
            changes,
            wanted: Mutex::default(),
            watching: Mutex::default(),
            gone: Arc::default(),
        });
        let task = Mutex::default();
        (Self { shared, task }, receiver)
    }

    /// Watches these folders, and no longer the others. A folder newly
    /// watched is told as changed: it may have been just before.
    pub fn watch(&self, folders: HashSet<PathBuf>, cx: &App) {
        *lock(&self.shared.wanted) = folders;
        // The drive may be slow.
        let shared = self.shared.clone();
        let executor = cx.background_executor().clone();
        let task = cx.background_executor().spawn(async move {
            while !shared.update() {
                executor.timer(RETRY).await;
            }
        });
        // In place of the one before, which wanted other folders.
        *lock(&self.task) = Some(task);
    }
}

impl Shared {
    /// False if a folder can't be watched now.
    fn update(&self) -> bool {
        let mut watching = lock(&self.watching);
        // The last ones, whichever call this is.
        let wanted = lock(&self.wanted).clone();
        for folder in lock(&self.gone).drain() {
            watching.folders.remove(&folder);
        }
        let Watching { watcher, folders } = &mut *watching;
        if watcher.is_none() && !wanted.is_empty() {
            match self.watcher() {
                Ok(new) => *watcher = Some(new),
                Err(err) => {
                    eprintln!("not watching files: {err}");
                    return true; // Nor later.
                }
            }
        }
        let Some(watcher) = watcher else { return true };
        folders.retain(|folder| {
            let keep = wanted.contains(folder);
            if !keep {
                watcher.unwatch(folder).ok();
            }
            keep
        });
        let mut all = true;
        for folder in wanted {
            if folders.contains(&folder) {
                continue;
            }
            // Not there, or too many watched.
            if watcher.watch(&folder, RecursiveMode::NonRecursive).is_err() {
                all = false;
                continue;
            }
            folders.insert(folder.clone());
            let path = Some(folder);
            self.changes
                .unbounded_send(Change { path, names: true })
                .ok();
        }
        all
    }

    fn watcher(&self) -> notify::Result<RecommendedWatcher> {
        let (changes, gone) = (self.changes.clone(), self.gone.clone());
        let tell = move |event: notify::Result<Event>| {
            // `Any`: all that Windows says of what a file holds.
            let names = |kind| {
                use ModifyKind::{Any, Data, Metadata};
                !matches!(kind, EventKind::Modify(Any | Data(_) | Metadata(_)))
            };
            // The one there now may be another one, not watched.
            let replaced = matches!(
                event.as_ref().map(|event| event.kind),
                Ok(EventKind::Remove(_) | EventKind::Modify(ModifyKind::Name(_)))
            );
            let (paths, names) = match event {
                Ok(event) if !event.need_rescan() => (event.paths, names(event.kind)),
                // Too many at once, or unknown.
                _ => (Vec::new(), true),
            };
            if paths.is_empty() {
                let change = Change { path: None, names };
                changes.unbounded_send(change).ok();
            }
            for path in paths {
                if replaced || names && !path.exists() {
                    lock(&gone).insert(path.clone());
                }
                let path = Some(path);
                changes.unbounded_send(Change { path, names }).ok();
            }
        };
        // Not reads: ours would be told, and make us read again.
        let config = Config::default().with_event_kinds(EventKindMask::CORE);
        RecommendedWatcher::new(tell, config)
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::*;

    /// Waits for a change of `path` (`names` or not).
    fn wait(changes: &mut UnboundedReceiver<Change>, path: &std::path::Path, names: bool) {
        let end = Instant::now() + Duration::from_secs(10);
        while Instant::now() < end {
            match changes.try_recv() {
                Ok(c) if c.path.as_deref() == Some(path) && c.names == names => return,
                Ok(_) => {}
                Err(_) => std::thread::sleep(Duration::from_millis(5)),
            }
        }
        panic!("not told of {}", path.display());
    }

    fn drain(changes: &mut UnboundedReceiver<Change>) -> usize {
        std::thread::sleep(Duration::from_millis(100));
        std::iter::from_fn(|| changes.try_recv().ok()).count()
    }

    #[test]
    fn changes_are_told() {
        let dir = std::env::temp_dir().join(format!("mdi-watch-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        let dir = std::fs::canonicalize(&dir).unwrap();
        let sub = dir.join("sub");
        let (watcher, mut changes) = FolderWatcher::start();
        let watch = |folders: &[&PathBuf]| {
            *lock(&watcher.shared.wanted) = folders.iter().map(|f| f.to_path_buf()).collect();
            watcher.shared.update();
        };
        watch(&[&dir, &sub]);
        wait(&mut changes, &sub, true);

        let file = sub.join("a.md");
        std::fs::write(&file, "a").unwrap();
        wait(&mut changes, &file, true);
        drain(&mut changes);
        std::fs::write(&file, "b").unwrap();
        wait(&mut changes, &file, false);
        // As we save.
        crate::write_atomic(&file, b"c").unwrap();
        wait(&mut changes, &file, true);
        drain(&mut changes);
        std::fs::read(&file).unwrap();
        assert_eq!(drain(&mut changes), 0, "only read");

        // A folder deleted, then back, as when changing git branch.
        std::fs::remove_dir_all(&sub).unwrap();
        wait(&mut changes, &sub, true);
        drain(&mut changes);
        std::fs::create_dir(&sub).unwrap();
        wait(&mut changes, &sub, true);
        watch(&[&dir, &sub]);
        std::fs::write(&file, "d").unwrap();
        wait(&mut changes, &file, true);

        watch(&[&dir]);
        drain(&mut changes);
        std::fs::write(&file, "e").unwrap();
        assert_eq!(drain(&mut changes), 0, "no longer watched");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Deleted and back at once, before anything looks.
    #[test]
    fn a_folder_made_again() {
        let dir = std::env::temp_dir().join(format!("mdi-again-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        let dir = std::fs::canonicalize(&dir).unwrap();
        let sub = dir.join("sub");
        let (watcher, mut changes) = FolderWatcher::start();
        *lock(&watcher.shared.wanted) = HashSet::from([sub.clone()]);
        watcher.shared.update();
        for _ in 0..10 {
            std::fs::remove_dir(&sub).unwrap();
            std::fs::create_dir(&sub).unwrap();
            // As the app: looks again each time it is told of the folder.
            while drain(&mut changes) > 0 {
                watcher.shared.update();
            }
            let file = sub.join("a.md");
            std::fs::write(&file, "a").unwrap();
            wait(&mut changes, &file, true);
            std::fs::remove_file(&file).unwrap();
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
