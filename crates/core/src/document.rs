use std::{
    io,
    path::{Path, PathBuf},
};

use gpui_kit::component::input::{EditorState, Rope};
use gpui_kit::*;
use shared::FileKind;

/// The three ways to look at a file. Switching mode never changes the tab or
/// the buffer: it only swaps the view drawn over the same `Document`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ViewMode {
    /// Rendered markdown, read-only.
    #[default]
    Preview,
    /// Raw text editor.
    Source,
    /// Rendered markdown that you edit in place; markup shows near the cursor.
    LivePreview,
}

impl ViewMode {
    pub const ALL: [ViewMode; 3] = [Self::Preview, Self::Source, Self::LivePreview];

    pub fn label(self) -> &'static str {
        match self {
            Self::Preview => "Preview",
            Self::Source => "Source",
            Self::LivePreview => "Live",
        }
    }

    /// Default mode when opening a file of this kind.
    pub fn default_for(kind: FileKind) -> Self {
        if kind.supports_rendered_modes() {
            Self::Preview
        } else {
            Self::Source
        }
    }

    /// Whether this mode makes sense for this kind of file.
    pub fn available_for(self, kind: FileKind) -> bool {
        self == Self::Source || kind.supports_rendered_modes()
    }

    /// Next mode available for `kind`, wrapping around.
    pub fn next(self, kind: FileKind) -> Self {
        let start = Self::ALL.iter().position(|m| *m == self).unwrap_or(0);
        (1..=Self::ALL.len())
            .map(|i| Self::ALL[(start + i) % Self::ALL.len()])
            .find(|m| m.available_for(kind))
            .unwrap_or(Self::Source)
    }
}

/// An open file. The text lives in the editor component's state (a rope with
/// undo history, selections and search), shared by every view of the tab.
pub struct Document {
    pub path: PathBuf,
    pub kind: FileKind,
    pub editor: Entity<EditorState>,
    /// Text differs from what is on disk (as of the last load or save).
    pub dirty: bool,
    /// The text as last loaded or saved. Cloning a rope is cheap (shared
    /// nodes), and comparing checks the length first, so most edits cost O(1).
    saved: Rope,
}

impl Document {
    pub fn load(path: PathBuf, window: &mut Window, cx: &mut App) -> io::Result<Self> {
        let bytes = std::fs::read(&path)?;
        let text = String::from_utf8(bytes)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "not a UTF-8 text file"))?;
        let editor = cx.new(|cx| {
            EditorState::new(window, cx)
                .line_number(true)
                .soft_wrap(true)
                .default_value(text)
        });
        let saved = editor.read(cx).text().clone();
        Ok(Self {
            kind: FileKind::from_path(&path),
            path,
            editor,
            dirty: false,
            saved,
        })
    }

    /// The whole text. Copies it: fine for saving, avoid in hot paths.
    pub fn text(&self, cx: &App) -> SharedString {
        self.editor.read(cx).value()
    }

    /// Writes the text to disk, through a temporary file renamed over the
    /// original, so a crash never leaves a half-written file.
    pub fn save(&mut self, cx: &App) -> io::Result<()> {
        let state = self.editor.read(cx);
        write_atomic(&self.path, state.value().as_bytes())?;
        self.saved = state.text().clone();
        self.dirty = false;
        Ok(())
    }

    /// Recomputes `dirty` after an edit: undoing back to the saved text
    /// makes the document clean again.
    pub fn refresh_dirty(&mut self, cx: &App) {
        self.dirty = *self.editor.read(cx).text() != self.saved;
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
fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let target = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let dir = target.parent().unwrap_or(Path::new("."));
    let name = target.file_name().unwrap_or_default().to_string_lossy();
    let tmp = dir.join(format!(".{name}.mdi-tmp"));

    let result = (|| {
        std::fs::write(&tmp, bytes)?;
        if let Ok(meta) = std::fs::metadata(&target) {
            std::fs::set_permissions(&tmp, meta.permissions())?;
        }
        std::fs::rename(&tmp, &target)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::{FileKind, ViewMode, write_atomic};

    #[test]
    fn cycling_skips_unavailable_modes() {
        assert_eq!(ViewMode::Preview.next(FileKind::Markdown), ViewMode::Source);
        assert_eq!(
            ViewMode::LivePreview.next(FileKind::Markdown),
            ViewMode::Preview
        );
        assert_eq!(ViewMode::Source.next(FileKind::Json), ViewMode::Source);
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
        assert!(!dir.join(".a.md.mdi-tmp").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
