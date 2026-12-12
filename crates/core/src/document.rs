use std::{io, path::PathBuf};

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

/// An open file. For now the text is a plain `String`; it will become a rope
/// (with undo history) once editing lands.
#[derive(Debug, Clone)]
pub struct Document {
    pub path: PathBuf,
    pub kind: FileKind,
    pub text: String,
    pub dirty: bool,
}

impl Document {
    pub fn load(path: PathBuf) -> io::Result<Self> {
        let bytes = std::fs::read(&path)?;
        let text = String::from_utf8(bytes)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "not a UTF-8 text file"))?;
        Ok(Self {
            kind: FileKind::from_path(&path),
            path,
            text,
            dirty: false,
        })
    }

    pub fn file_name(&self) -> String {
        self.path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| self.path.display().to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cycling_skips_unavailable_modes() {
        assert_eq!(ViewMode::Preview.next(FileKind::Markdown), ViewMode::Source);
        assert_eq!(
            ViewMode::LivePreview.next(FileKind::Markdown),
            ViewMode::Preview
        );
        assert_eq!(ViewMode::Source.next(FileKind::Json), ViewMode::Source);
    }
}
