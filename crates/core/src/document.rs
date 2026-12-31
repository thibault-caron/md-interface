use std::{
    collections::VecDeque,
    fs::Metadata,
    io,
    path::{Path, PathBuf},
    time::SystemTime,
};

use gpui_kit::component::input::{EditorState, Rope};
use gpui_kit::*;
use shared::FileKind;

use crate::FileFormat;

/// The two ways to look at a file. Switching mode never changes the tab or
/// the buffer: it only swaps the view drawn over the same `Document`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewMode {
    /// Rendered markdown, edited in place unless the tab is locked; markup
    /// shows near the cursor.
    Visual,
    /// Raw text editor.
    Source,
}

impl ViewMode {
    pub const ALL: [ViewMode; 2] = [Self::Visual, Self::Source];

    pub fn label(self) -> &'static str {
        match self {
            Self::Visual => "Visual",
            Self::Source => "Source",
        }
    }

    /// Default mode when opening a file of this kind.
    pub fn default_for(kind: FileKind) -> Self {
        if kind.supports_rendered_modes() {
            Self::Visual
        } else {
            Self::Source
        }
    }

    /// Whether this mode makes sense for this kind of file.
    pub fn available_for(self, kind: FileKind) -> bool {
        self == Self::Source || kind.supports_rendered_modes()
    }

    pub fn other(self) -> Self {
        match self {
            Self::Visual => Self::Source,
            Self::Source => Self::Visual,
        }
    }
}

/// An open file. The text lives in the editor component's state (a rope with
/// undo history, selections and search), shared by every view of the tab.
pub struct Document {
    pub path: PathBuf,
    pub kind: FileKind,
    pub editor: Entity<EditorState>,
    /// Text differs from what is on disk (as of the last load or finished
    /// save).
    pub dirty: bool,
    /// Line endings and BOM of the file on disk, restored when saving.
    pub format: FileFormat,
    saved: SavedText,
    /// The file on disk when `saved` was read from it or written to it.
    stamp: Stamp,
    /// The texts of the saves not finished yet, oldest first.
    saving: VecDeque<SavedText>,
    /// Goes up with each edit and save.
    version: usize,
}

/// The text as last loaded or saved, plus how much of each end is known to
/// be untouched since. Lets the dirty check compare only the edited window
/// instead of the whole file.
struct SavedText {
    /// Cloning a rope is cheap: it shares nodes with the editor's.
    rope: Rope,
    /// The first `head` bytes have not been edited since the save.
    head: usize,
    /// Nor have the last `tail` bytes.
    tail: usize,
}

impl SavedText {
    fn new(rope: Rope) -> Self {
        Self {
            rope,
            head: usize::MAX,
            tail: usize::MAX,
        }
    }

    /// Records an edit (`start..new_end` in the text after it, which is
    /// `len` bytes long).
    fn note(&mut self, start: usize, new_end: usize, len: usize) {
        self.head = self.head.min(start);
        self.tail = self.tail.min(len - new_end);
    }

    /// Whether `text` equals the saved text. Outside the edited window both
    /// are the same by construction, so with equal lengths only the window
    /// needs comparing: O(1) for most edits, O(window) at worst.
    fn matches(&self, text: &Rope) -> bool {
        let len = text.len();
        if len != self.rope.len() {
            return false;
        }
        let end = len.saturating_sub(self.tail);
        self.head >= end || self.rope.slice(self.head..end) == text.slice(self.head..end)
    }
}

/// Tells cheaply that a file has not changed. If it differs, the content
/// may still be the same: compare it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stamp {
    /// `None` where the system has no such time.
    modified: Option<SystemTime>,
    len: u64,
}

impl Stamp {
    fn of(meta: &Metadata) -> Self {
        Self {
            modified: meta.modified().ok(),
            len: meta.len(),
        }
    }
}

/// The file as we last read or wrote it, to tell whether another program
/// changed it since.
pub struct OnDisk {
    path: PathBuf,
    stamp: Stamp,
    text: Rope,
    format: FileFormat,
}

/// A file, compared to what we last read or wrote.
pub enum DiskState {
    /// The same text, maybe written again: its stamp now.
    Same(Stamp),
    Changed(LoadedFile),
    Gone,
}

impl OnDisk {
    /// Whether another program changed the file since. The same content
    /// written again is no change. A file deleted is not one either: saving
    /// loses nothing.
    pub fn is_changed(&self) -> io::Result<bool> {
        match self.state() {
            Ok(state) => Ok(matches!(state, DiskState::Changed(_))),
            // Not UTF-8 any more.
            Err(err) if err.kind() == io::ErrorKind::InvalidData => Ok(true),
            Err(err) => Err(err),
        }
    }

    /// Reads the file if its date or size changed.
    pub fn state(&self) -> io::Result<DiskState> {
        let file = std::fs::metadata(&self.path).and_then(|meta| {
            if meta.modified().is_ok() && Stamp::of(&meta) == self.stamp {
                return Ok(None);
            }
            LoadedFile::read(&self.path).map(Some)
        });
        let file = match file {
            Ok(None) => return Ok(DiskState::Same(self.stamp)),
            Ok(Some(file)) => file,
            Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(DiskState::Gone),
            Err(err) => return Err(err),
        };
        // Ours as it reads once written: pasted `\r\n` are gone, and a single
        // line has no line endings to tell.
        let ours = self.text.to_string();
        let ours = self.format.encode(&ours).into_owned().into_bytes();
        let (text, format) = FileFormat::decode(ours)?;
        Ok(match text == file.text && format == file.format {
            true => DiskState::Same(file.stamp),
            false => DiskState::Changed(file),
        })
    }
}

/// A file read and decoded (UTF-8, BOM, line endings). Plain I/O, no
/// GPUI: can run off the UI thread.
pub struct LoadedFile {
    pub text: String,
    pub format: FileFormat,
    stamp: Stamp,
}

impl LoadedFile {
    pub fn read(path: &Path) -> io::Result<Self> {
        // Before the text: a change in between then shows as one.
        let meta = std::fs::metadata(path)?;
        // A device or a pipe may never end.
        if !meta.is_file() {
            return Err(io::Error::other("not a regular file"));
        }
        let stamp = Stamp::of(&meta);
        let (text, format) = FileFormat::decode(std::fs::read(path)?)?;
        Ok(Self {
            text,
            format,
            stamp,
        })
    }
}

/// What a save writes: the text as it was when the save started. Plain
/// data, no GPUI: [`SaveJob::write`] can run off the UI thread.
pub struct SaveJob {
    path: PathBuf,
    format: FileFormat,
    text: Rope,
}

impl SaveJob {
    /// Writes the text to disk, through a temporary file renamed over the
    /// original, so a crash never leaves a half-written file. Line endings
    /// and BOM are written back as the file had them.
    pub fn write(&self) -> io::Result<Stamp> {
        let text = self.text.to_string();
        write_atomic(&self.path, self.format.encode(&text).as_bytes())
    }

    /// The same over a file that is there. If it is not any more, even at
    /// the last moment, nothing is written and the error is `NotFound`: it
    /// may have been renamed.
    pub fn write_over(&self) -> io::Result<Stamp> {
        let text = self.text.to_string();
        write_file(&self.path, self.format.encode(&text).as_bytes(), true)
    }

    /// To where the document's file is now.
    pub fn follow(&mut self, document: &Document) {
        self.path.clone_from(&document.path);
    }

    /// Makes the folder to write in, deleted with the file.
    pub fn make_folder(&self) -> io::Result<()> {
        match link_target(&self.path).parent() {
            Some(folder) => std::fs::create_dir_all(folder),
            None => Ok(()),
        }
    }
}

impl Document {
    /// The editor for a file already read. UI thread (the editor is a GPUI
    /// entity).
    pub fn new(path: PathBuf, file: LoadedFile, window: &mut Window, cx: &mut App) -> Self {
        let editor = cx.new(|cx| {
            EditorState::new(window, cx)
                .language(shared::file_kind::language(&path))
                // Brackets and quotes stay as they are typed.
                .auto_close(false)
                .line_number(true)
                .soft_wrap(true)
                .default_value(file.text)
        });
        let saved = SavedText::new(editor.read(cx).text().clone());
        Self {
            kind: FileKind::from_path(&path),
            path,
            editor,
            dirty: false,
            format: file.format,
            saved,
            stamp: file.stamp,
            saving: VecDeque::new(),
            version: 0,
        }
    }

    /// Starts a save: a snapshot of the text to write (cheap: the rope is
    /// shared). Write the jobs of a document one at a time, in order, and
    /// tell [`Self::finish_save`] of each.
    pub fn start_save(&mut self, cx: &App) -> SaveJob {
        let text = self.editor.read(cx).text().clone();
        self.saving.push_back(SavedText::new(text.clone()));
        SaveJob {
            path: self.path.clone(),
            format: self.format,
            text,
        }
    }

    /// The file as last read or written, for [`OnDisk::is_changed`] (cheap:
    /// the rope is shared). A save not finished is not in it.
    pub fn on_disk(&self) -> OnDisk {
        OnDisk {
            path: self.path.clone(),
            stamp: self.stamp,
            text: self.saved.rope.clone(),
            format: self.format,
        }
    }

    /// The oldest save started is over. If it worked (`written`), its text
    /// is the one on disk: the document is clean unless edited since.
    pub fn finish_save(&mut self, written: Option<Stamp>, cx: &App) {
        let Some(text) = self.saving.pop_front() else {
            return;
        };
        self.version += 1;
        if let Some(stamp) = written {
            self.stamp = stamp;
            self.saved = text;
            self.dirty = !self.saved.matches(self.editor.read(cx).text());
        }
    }

    /// The same as before: no edit nor save since.
    pub fn version(&self) -> usize {
        self.version
    }

    /// The editor now holds what `file` does. If it doesn't, the difference
    /// is an unsaved change.
    pub fn adopt(&mut self, file: LoadedFile, cx: &App) {
        self.version += 1;
        let text = self.editor.read(cx).text();
        self.dirty = *text != *file.text;
        self.saved = match self.dirty {
            false => SavedText::new(text.clone()),
            true => SavedText {
                head: 0,
                tail: 0,
                ..SavedText::new(Rope::from(file.text))
            },
        };
        self.format = file.format;
        self.stamp = file.stamp;
    }

    /// The file has another path now, as its folder may.
    pub fn moved(&mut self, path: PathBuf) {
        // What is being read of the old one is of no use.
        self.version += 1;
        self.path = path;
    }

    /// The file was only written again, the same as `known`.
    pub fn restamp(&mut self, known: &OnDisk, stamp: Stamp) {
        if self.stamp == known.stamp {
            self.stamp = stamp;
        }
    }

    /// Whether a save started is not finished.
    pub fn is_saving(&self) -> bool {
        !self.saving.is_empty()
    }

    /// Updates `dirty` after an edit, `start..new_end` in `text`, the text
    /// after it: undoing back to the saved text makes the document clean
    /// again.
    pub fn note_edit(&mut self, start: usize, new_end: usize, text: &Rope) {
        self.version += 1;
        for saved in self.saving.iter_mut().chain([&mut self.saved]) {
            saved.note(start, new_end, text.len());
        }
        self.dirty = !self.saved.matches(text);
    }

    pub fn file_name(&self) -> String {
        self.path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| self.path.display().to_string())
    }
}

/// Writes `bytes` to `path` via a sibling temporary file and a rename.
/// Follows symlinks (the link stays a link) and keeps the file's permissions.
/// Refuses read-only files rather than silently replacing them.
///
/// The temporary file gets a new name and is created fresh (never opened
/// if it exists, so a planted symlink is not followed), private until it
/// gets the original's permissions, and flushed to disk before the rename.
/// Returns the stamp of the file written.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<Stamp> {
    write_file(path, bytes, false)
}

/// [`write_atomic`]; if `over`, only over a file that is there.
fn write_file(path: &Path, bytes: &[u8], over: bool) -> io::Result<Stamp> {
    use std::io::Write as _;

    let target = link_target(path);
    let there = || match over {
        true => std::fs::symlink_metadata(&target).map(drop),
        false => Ok(()),
    };
    there()?;
    let meta = std::fs::metadata(&target).ok();
    if meta.as_ref().is_some_and(|m| m.permissions().readonly()) {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "the file is read-only",
        ));
    }
    let dir = target.parent().unwrap_or(Path::new("."));
    let (tmp, mut file) = create_temp(dir, &target)?;

    let result = (|| {
        if let Some(meta) = &meta {
            file.set_permissions(meta.permissions())?;
        }
        file.write_all(bytes)?;
        file.sync_all()?;
        // The rename doesn't change it.
        let stamp = Stamp::of(&file.metadata()?);
        drop(file);
        // Flushing takes a while.
        there()?;
        rename_over(&tmp, &target)?;
        // Makes the rename itself durable (best effort).
        #[cfg(unix)]
        let _ = std::fs::File::open(dir).and_then(|d| d.sync_all());
        Ok(stamp)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

/// The file `path` leads to through symlinks, even if it is gone.
fn link_target(path: &Path) -> PathBuf {
    let mut path = path.to_path_buf();
    // A few links at most: they may go in circles.
    for _ in 0..8 {
        if let Ok(target) = std::fs::canonicalize(&path) {
            return target;
        }
        match std::fs::read_link(&path) {
            Ok(target) => path = path.parent().unwrap_or(Path::new(".")).join(target),
            Err(_) => break,
        }
    }
    path
}

/// Creates `.{name}.{pid}-{n}.mdi-tmp` next to `target`, failing rather
/// than opening a file that is already there (tries a few names).
fn create_temp(dir: &Path, target: &Path) -> io::Result<(std::path::PathBuf, std::fs::File)> {
    use std::sync::atomic::{AtomicU32, Ordering};
    static COUNTER: AtomicU32 = AtomicU32::new(0);

    let name = target.file_name().unwrap_or_default().to_string_lossy();
    let mut last_err = None;
    for _ in 0..8 {
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let tmp = dir.join(format!(".{name}.{}-{n}.mdi-tmp", std::process::id()));
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        match options.open(&tmp) {
            Ok(file) => return Ok((tmp, file)),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => last_err = Some(e),
            Err(e) => return Err(e),
        }
    }
    Err(last_err.expect("tried at least once"))
}

/// Moves `from` over `to`. On Windows, retried briefly: replacing a file
/// fails while another program (antivirus, indexer, cloud sync) holds it
/// open for a moment. Waits at most ~150 ms in total.
fn rename_over(from: &Path, to: &Path) -> io::Result<()> {
    #[cfg(windows)]
    for delay_ms in [10, 20, 40, 80] {
        match replace_file(from, to) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => {
                std::thread::sleep(std::time::Duration::from_millis(delay_ms));
            }
            other => return other,
        }
    }
    replace_file(from, to)
}

#[cfg(not(windows))]
fn replace_file(from: &Path, to: &Path) -> io::Result<()> {
    std::fs::rename(from, to)
}

/// `ReplaceFileW` keeps what a plain rename would lose on Windows: the
/// original's creation date, ACLs, attributes and alternate data streams.
/// New files (nothing to replace) fall back to a rename.
#[cfg(windows)]
fn replace_file(from: &Path, to: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt as _;
    use windows_sys::Win32::Storage::FileSystem::{REPLACEFILE_IGNORE_MERGE_ERRORS, ReplaceFileW};

    if !to.exists() {
        return std::fs::rename(from, to);
    }
    let wide = |p: &Path| -> Vec<u16> { p.as_os_str().encode_wide().chain([0]).collect() };
    let (to_w, from_w) = (wide(to), wide(from));
    // SAFETY: both pointers are NUL-terminated UTF-16 strings that outlive
    // the call; the backup name, exclude and reserved arguments may be null.
    let ok = unsafe {
        ReplaceFileW(
            to_w.as_ptr(),
            from_w.as_ptr(),
            std::ptr::null(),
            REPLACEFILE_IGNORE_MERGE_ERRORS,
            std::ptr::null(),
            std::ptr::null(),
        )
    };
    if ok != 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

#[cfg(test)]
mod tests {
    use super::{LoadedFile, OnDisk, Rope, SavedText, write_atomic};

    /// Applies `text[start..end] = new` like the editor would, recording it.
    fn edit(saved: &mut SavedText, text: &mut Rope, start: usize, end: usize, new: &str) {
        text.remove(start..end);
        text.insert(start, new);
        saved.note(start, start + new.len(), text.len());
    }

    #[test]
    fn dirty_check_sees_undo_and_same_length_edits() {
        let mut text = Rope::from_str("hello world");
        let mut saved = SavedText::new(text.clone());
        assert!(saved.matches(&text));

        edit(&mut saved, &mut text, 0, 1, "j"); // same length, different
        assert!(!saved.matches(&text));
        edit(&mut saved, &mut text, 0, 1, "h"); // back to the saved text
        assert!(saved.matches(&text));

        edit(&mut saved, &mut text, 11, 11, "!"); // longer
        assert!(!saved.matches(&text));
        edit(&mut saved, &mut text, 11, 12, ""); // undone
        assert!(saved.matches(&text));

        // Changes at both ends, then one undone: still dirty.
        edit(&mut saved, &mut text, 0, 1, "H");
        edit(&mut saved, &mut text, 10, 11, "D");
        edit(&mut saved, &mut text, 0, 1, "h");
        assert!(!saved.matches(&text));
        edit(&mut saved, &mut text, 10, 11, "d");
        assert!(saved.matches(&text));
    }

    #[test]
    #[cfg(unix)]
    fn atomic_write_keeps_symlinks_and_permissions() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = std::env::temp_dir().join(format!("mdi-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("a.md");
        let link = dir.join("link.md");
        std::fs::write(&file, "old").unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o640)).unwrap();
        let _ = std::fs::remove_file(&link);
        std::os::unix::fs::symlink(&file, &link).unwrap();

        write_atomic(&link, b"new").unwrap();

        assert!(link.symlink_metadata().unwrap().file_type().is_symlink());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "new");
        let mode = std::fs::metadata(&file).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o640);
        assert_no_temp_files(&dir);

        // The file is gone: written again, the link stays.
        std::fs::remove_file(&file).unwrap();
        write_atomic(&link, b"again").unwrap();
        assert!(link.symlink_metadata().unwrap().file_type().is_symlink());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "again");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn atomic_write_refuses_read_only_files() {
        let dir = std::env::temp_dir().join(format!("mdi-test-ro-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("ro.md");
        std::fs::write(&file, "old").unwrap();
        let mut perms = std::fs::metadata(&file).unwrap().permissions();
        perms.set_readonly(true);
        std::fs::set_permissions(&file, perms.clone()).unwrap();

        let err = write_atomic(&file, b"new").unwrap_err();

        assert_eq!(err.kind(), std::io::ErrorKind::PermissionDenied);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "old");
        assert_no_temp_files(&dir);
        #[allow(clippy::permissions_set_readonly_false)]
        perms.set_readonly(false);
        std::fs::set_permissions(&file, perms).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_changed_file_is_told_from_a_touched_one() {
        let dir = std::env::temp_dir().join(format!("mdi-test-disk-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("a.md");
        // Mixed line endings: not what we would write.
        let text = "a\r\nb\nc";
        std::fs::write(&path, text).unwrap();
        let file = LoadedFile::read(&path).unwrap();
        let mut known = OnDisk {
            path: path.clone(),
            stamp: file.stamp,
            text: Rope::from_str(&file.text),
            format: file.format,
        };
        let changed = |known: &OnDisk| known.is_changed().unwrap();
        assert!(!changed(&known));

        let touch = || {
            let file = std::fs::File::options().write(true).open(&path).unwrap();
            file.set_modified(std::time::UNIX_EPOCH).unwrap();
        };
        touch();
        assert!(!changed(&known), "same content, another date");
        std::fs::write(&path, "a\r\nB\nc").unwrap();
        touch();
        assert!(changed(&known), "same length");
        std::fs::write(&path, "a\nb\nc").unwrap();
        assert!(changed(&known), "other line endings");
        std::fs::write(&path, b"\xff").unwrap();
        assert!(changed(&known), "not text");
        known.stamp = write_atomic(&path, text.as_bytes()).unwrap();
        let meta = std::fs::metadata(&path).unwrap();
        assert_eq!(super::Stamp::of(&meta), known.stamp, "ours");
        std::fs::remove_file(&path).unwrap();
        assert!(!changed(&known), "gone");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Our own text, touched by another program, is ours whatever it holds.
    #[test]
    fn our_own_text_is_not_changed() {
        let dir = std::env::temp_dir().join(format!("mdi-test-own-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("a.md");
        for crlf in [false, true] {
            for text in ["one line", "", "pasted\r\nlines\n", "a\nb\n"] {
                let format = crate::FileFormat { crlf, bom: true };
                write_atomic(&path, format.encode(text).as_bytes()).unwrap();
                let known = OnDisk {
                    path: path.clone(),
                    stamp: super::Stamp {
                        modified: None,
                        len: 0,
                    },
                    text: Rope::from_str(text),
                    format,
                };
                assert!(!known.is_changed().unwrap(), "{text:?} {crlf}");
            }
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    #[cfg(unix)]
    fn only_regular_files_are_read() {
        for path in ["/dev/zero", "/"] {
            assert!(LoadedFile::read(path.as_ref()).is_err(), "{path}");
        }
    }

    fn assert_no_temp_files(dir: &std::path::Path) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let name = entry.unwrap().file_name();
            assert!(!name.to_string_lossy().ends_with(".mdi-tmp"), "{name:?}");
        }
    }

    /// A symlink planted where the old fixed temp name was is ignored.
    #[test]
    #[cfg(unix)]
    fn atomic_write_ignores_planted_temp_symlinks() {
        let dir = std::env::temp_dir().join(format!("mdi-test-plant-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("a.md");
        let victim = dir.join("victim");
        std::fs::write(&file, "old").unwrap();
        std::fs::write(&victim, "keep").unwrap();
        std::os::unix::fs::symlink(&victim, dir.join(".a.md.mdi-tmp")).unwrap();

        write_atomic(&file, b"new").unwrap();

        assert_eq!(std::fs::read_to_string(&file).unwrap(), "new");
        assert_eq!(std::fs::read_to_string(&victim).unwrap(), "keep");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
