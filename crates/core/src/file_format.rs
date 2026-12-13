//! How a text file is laid out on disk, beyond its characters: line endings
//! and a UTF-8 byte order mark. The editor always works on `\n` text with no
//! BOM; `FileFormat` remembers what the file had so saving writes it back.

use std::{borrow::Cow, io};

const BOM: &str = "\u{feff}";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FileFormat {
    /// Lines end with `\r\n` (Windows) rather than `\n`.
    pub crlf: bool,
    /// The file starts with a UTF-8 byte order mark.
    pub bom: bool,
}

impl FileFormat {
    /// Decodes file bytes into editor text (`\n` line breaks, no BOM).
    /// The first line break decides the style; a file mixing both is saved
    /// with that one everywhere. A lone `\r` is kept as is.
    pub fn decode(bytes: Vec<u8>) -> io::Result<(String, Self)> {
        let mut text = String::from_utf8(bytes)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "not a UTF-8 text file"))?;
        let bom = text.starts_with(BOM);
        if bom {
            text.drain(..BOM.len());
        }
        let crlf = text
            .find('\n')
            .is_some_and(|i| text.as_bytes()[..i].ends_with(b"\r"));
        if text.contains("\r\n") {
            text = text.replace("\r\n", "\n");
        }
        Ok((text, Self { crlf, bom }))
    }

    /// Encodes editor text for writing. Every `\n` and `\r\n` becomes this
    /// format's line break (pasted text may bring `\r\n` into the editor).
    /// Borrows `text` when nothing changes, the common case on Linux.
    pub fn encode<'a>(&self, text: &'a str) -> Cow<'a, str> {
        let fix_breaks = if self.crlf {
            has_bare_lf(text)
        } else {
            text.contains("\r\n")
        };
        if !fix_breaks && !self.bom {
            return Cow::Borrowed(text);
        }

        let mut out = String::with_capacity(text.len() + text.len() / 32 + BOM.len());
        if self.bom {
            out.push_str(BOM);
        }
        if !fix_breaks {
            out.push_str(text);
            return Cow::Owned(out);
        }
        let eol = if self.crlf { "\r\n" } else { "\n" };
        let mut parts = text.split('\n').peekable();
        while let Some(part) = parts.next() {
            if parts.peek().is_some() {
                out.push_str(part.strip_suffix('\r').unwrap_or(part));
                out.push_str(eol);
            } else {
                out.push_str(part);
            }
        }
        Cow::Owned(out)
    }
}

/// Whether `text` has a `\n` not preceded by `\r`.
fn has_bare_lf(text: &str) -> bool {
    let b = text.as_bytes();
    b.iter()
        .enumerate()
        .any(|(i, &c)| c == b'\n' && (i == 0 || b[i - 1] != b'\r'))
}

#[cfg(test)]
mod tests {
    use super::FileFormat;

    fn decode(s: &str) -> (String, FileFormat) {
        FileFormat::decode(s.as_bytes().to_vec()).unwrap()
    }

    #[test]
    fn lf_files_round_trip_without_copying() {
        let (text, format) = decode("a\nb\n");
        assert_eq!(format, FileFormat::default());
        assert!(matches!(
            format.encode(&text),
            std::borrow::Cow::Borrowed("a\nb\n")
        ));
    }

    #[test]
    fn crlf_files_edit_as_lf_and_save_as_crlf() {
        let (text, format) = decode("a\r\nb\r\n");
        assert_eq!(text, "a\nb\n");
        assert!(format.crlf);
        assert_eq!(format.encode(&text), "a\r\nb\r\n");
        // Text pasted with `\r\n` is not doubled.
        assert_eq!(format.encode("a\r\nb\nc"), "a\r\nb\r\nc");
    }

    #[test]
    fn first_break_decides_and_lone_cr_is_kept() {
        let (text, format) = decode("a\nb\r\nc\rd");
        assert!(!format.crlf);
        assert_eq!(text, "a\nb\nc\rd");
        assert_eq!(format.encode(&text), "a\nb\nc\rd");
        // Pasted `\r\n` in an LF file becomes `\n`.
        assert_eq!(format.encode("x\r\ny"), "x\ny");
    }

    #[test]
    fn bom_is_hidden_and_restored() {
        let (text, format) = decode("\u{feff}# Title\r\n");
        assert_eq!(text, "# Title\n");
        assert_eq!(
            format,
            FileFormat {
                crlf: true,
                bom: true
            }
        );
        assert_eq!(format.encode(&text), "\u{feff}# Title\r\n");
    }

    #[test]
    fn rejects_non_utf8() {
        assert!(FileFormat::decode(vec![0xff, 0xfe, 0x00]).is_err());
    }
}
