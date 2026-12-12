use std::path::Path;

/// What the main area knows how to display.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FileKind {
    Markdown,
    PlainText,
    Json,
    Yaml,
    Toml,
    /// Any other file that decodes as UTF-8 text (source code, config, ...).
    OtherText,
}

impl FileKind {
    /// Guess the kind from the file extension.
    pub fn from_path(path: &Path) -> Self {
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase);
        match ext.as_deref() {
            Some("md" | "markdown" | "mdown" | "mkd") => Self::Markdown,
            Some("txt" | "text" | "log") => Self::PlainText,
            Some("json" | "jsonc") => Self::Json,
            Some("yaml" | "yml") => Self::Yaml,
            Some("toml") => Self::Toml,
            _ => Self::OtherText,
        }
    }

    /// Only Markdown gets the preview and live-preview modes.
    pub fn supports_rendered_modes(self) -> bool {
        matches!(self, Self::Markdown)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_kinds() {
        assert_eq!(
            FileKind::from_path(Path::new("a/README.MD")),
            FileKind::Markdown
        );
        assert_eq!(FileKind::from_path(Path::new("c.yml")), FileKind::Yaml);
        assert_eq!(
            FileKind::from_path(Path::new("Makefile")),
            FileKind::OtherText
        );
    }
}
