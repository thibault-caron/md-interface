use std::path::Path;

/// What the main area knows how to display.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FileKind {
    Markdown,
    PlainText,
    Json,
    Yaml,
    Toml,
    /// Any other file, expected to be UTF-8 text (source code, config, ...).
    OtherText,
    /// Known by its extension not to be text: the app can't open it.
    Binary,
}

/// Extensions of common files that are not text. Not `ts` (TypeScript, more
/// often than video) nor `svg` (text).
#[rustfmt::skip]
const BINARY: &[&str] = &[
    // Images
    "png", "jpg", "jpeg", "gif", "webp", "avif", "bmp", "ico", "icns", "tif", "tiff", "heic",
    "jxl", "psd", "xcf", "kra",
    // Sound and video
    "mp3", "wav", "ogg", "oga", "opus", "flac", "m4a", "aac", "wma", "mp4", "m4v", "mkv", "webm",
    "mov", "avi", "wmv", "ogv",
    // Documents
    "pdf", "epub", "mobi", "djvu", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "odt", "ods",
    "odp", "odg",
    // Archives, packages, disk images
    "zip", "gz", "tgz", "bz2", "xz", "zst", "lz4", "7z", "rar", "tar", "jar", "apk", "deb", "rpm",
    "appimage", "msi", "dmg", "iso", "img",
    // Programs and data
    "exe", "dll", "so", "dylib", "a", "o", "lib", "rlib", "rmeta", "obj", "bin", "dat", "class",
    "pyc", "wasm", "db", "sqlite", "sqlite3", "parquet", "onnx", "gguf", "safetensors", "blend",
    // Fonts
    "ttf", "otf", "ttc", "woff", "woff2",
];

/// The language of a file, as gpui-kit's editor names it: for its comments,
/// and its colors if the grammar is built in.
pub fn language(path: &Path) -> &'static str {
    match FileKind::from_path(path) {
        FileKind::Markdown => "markdown",
        FileKind::Json => "json",
        FileKind::Yaml => "yaml",
        FileKind::Toml => "toml",
        FileKind::PlainText | FileKind::Binary => "text",
        FileKind::OtherText => {
            let ext = path.extension().and_then(|ext| ext.to_str());
            match ext.unwrap_or_default() {
                "sh" | "bash" | "zsh" | "fish" => "bash",
                "py" => "python",
                "rs" => "rust",
                "c" | "h" => "c",
                "js" | "mjs" | "cjs" => "javascript",
                "ts" => "typescript",
                "html" | "htm" => "html",
                "css" => "css",
                _ => "text",
            }
        }
    }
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
            Some(ext) if BINARY.contains(&ext) => Self::Binary,
            _ => Self::OtherText,
        }
    }

    /// Only Markdown gets Visual mode.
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
        assert_eq!(FileKind::from_path(Path::new("a.PNG")), FileKind::Binary);
    }
}
