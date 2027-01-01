//! Hunspell dictionaries: finding their two files, reading them.

use std::{
    fs,
    io::{self, ErrorKind},
    path::{Path, PathBuf},
    sync::Arc,
};

/// A dictionary in memory (2 to 6 MB). Cheap to clone: shared.
#[derive(Clone)]
pub struct Dictionary {
    words: Arc<spellbook::Dictionary>,
    /// Its words are in Latin letters.
    latin: bool,
}

impl Dictionary {
    /// From the texts of its `.aff` and `.dic` files.
    pub fn new(aff: &str, dic: &str) -> Result<Self, String> {
        let words = spellbook::Dictionary::new(aff, dic).map_err(|e| e.to_string())?;
        // Most of a sample: a Greek dictionary may have a few Latin words.
        let sample = || dic.lines().skip(1).step_by(97);
        let latin = sample().filter(|word| crate::is_latin(word)).count();
        Ok(Self {
            words: Arc::new(words),
            latin: latin * 2 >= sample().count(),
        })
    }

    /// Reads the `.aff` file [`find`] gave, and the `.dic` beside it.
    pub fn load(aff: &Path) -> io::Result<Self> {
        let dic = fs::read(aff.with_extension("dic"))?;
        let aff = fs::read(aff)?;
        let invalid = |e| io::Error::new(ErrorKind::InvalidData, e);
        let charset = charset(&aff);
        let aff = decode(aff, &charset).map_err(invalid)?;
        let dic = decode(dic, &charset).map_err(invalid)?;
        Self::new(&aff, &dic).map_err(invalid)
    }

    pub(crate) fn is_latin(&self) -> bool {
        self.latin
    }

    pub(crate) fn check(&self, word: &str) -> bool {
        self.words.check(word)
    }

    pub(crate) fn suggest(&self, word: &str) -> Vec<String> {
        let mut out = vec![];
        self.words.suggest(word, &mut out);
        out
    }
}

/// The `.aff` file of a language (`fr`, `en-US`, `en_US`), its `.dic` beside
/// it, in the first of `folders` that has it. Without one for its region, one
/// for the language: `fr` for `fr-CA`, `en_US` for `en`, or any region's. The
/// file's name tells which.
pub fn find(folders: &[PathBuf], language: &str) -> Option<PathBuf> {
    // Written in a file's front matter: must not become a path.
    let valid = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
    if language.is_empty() || !language.chars().all(valid) {
        return None;
    }
    let language = language.replace('_', "-").to_lowercase();
    let base = language.split('-').next()?;
    let usual = match base {
        "en" => "en-us".to_string(),
        _ => format!("{base}-{base}"),
    };
    // (rank, folder, name): the smallest is the best.
    let mut best = None;
    for (ix, folder) in folders.iter().enumerate() {
        for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.extension().is_none_or(|e| e != "aff") {
                continue;
            }
            let Some(name) = path.file_stem().and_then(|n| n.to_str()) else {
                continue;
            };
            let name = name.replace('_', "-").to_lowercase();
            let rank = match name.as_str() {
                n if n == language => 0,
                n if n == base => 1,
                n if n == usual => 2,
                n if n.split('-').next() == Some(base) => 3,
                _ => continue,
            };
            if path.with_extension("dic").is_file() {
                let found = (rank, ix, name, path);
                if best.as_ref().is_none_or(|b| found < *b) {
                    best = Some(found);
                }
            }
        }
    }
    best.map(|(.., path)| path)
}

/// What the `.aff` file says both are written in (`SET ISO8859-1`).
fn charset(aff: &[u8]) -> String {
    let aff = String::from_utf8_lossy(aff);
    let set = aff.lines().find_map(|l| l.strip_prefix("SET "));
    set.unwrap_or("UTF-8").trim().to_uppercase()
}

/// UTF-8, or the two others of Western Europe's older dictionaries.
fn decode(bytes: Vec<u8>, charset: &str) -> Result<String, String> {
    let bytes = match String::from_utf8(bytes) {
        Ok(text) => return Ok(text),
        Err(e) => e.into_bytes(),
    };
    let latin9 = match charset.trim_start_matches("ISO").trim_start_matches('-') {
        "8859-1" => false,
        "8859-15" => true,
        _ => return Err(format!("dictionary in {charset}: not read, only UTF-8")),
    };
    let char = |b: u8| match b {
        0xA4 if latin9 => '€',
        0xA6 if latin9 => 'Š',
        0xA8 if latin9 => 'š',
        0xB4 if latin9 => 'Ž',
        0xB8 if latin9 => 'ž',
        0xBC if latin9 => 'Œ',
        0xBD if latin9 => 'œ',
        0xBE if latin9 => 'Ÿ',
        _ => char::from(b),
    };
    Ok(bytes.into_iter().map(char).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_closest() {
        let root = std::env::temp_dir().join(format!("mdi_spell_find_{}", std::process::id()));
        let folders = [root.join("a"), root.join("b"), root.join("missing")];
        for file in [
            "a/en_GB", "a/fr", "b/en-US", "b/fr_CA", "b/de_AT", "b/de_DE",
        ] {
            let path = root.join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path.with_extension("aff"), "").unwrap();
            fs::write(path.with_extension("dic"), "").unwrap();
        }
        fs::write(root.join("a/es.aff"), "").unwrap(); // no .dic
        let found = |language| {
            let path = find(&folders, language)?;
            Some(path.file_stem()?.to_str()?.to_string())
        };
        for (language, file) in [
            ("en-US", "en-US"),
            ("en_gb", "en_GB"),
            ("en", "en-US"),
            ("en-AU", "en-US"),
            ("fr", "fr"),
            ("fr-CA", "fr_CA"),
            ("fr-FR", "fr"),
            ("de", "de_DE"),
        ] {
            assert_eq!(found(language).as_deref(), Some(file), "{language}");
        }
        for language in ["es", "it", "", "../a/fr", "/etc"] {
            assert_eq!(found(language), None, "{language}");
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn reads_older_charsets() {
        let aff = b"SET ISO8859-15\n# \xBD\n".to_vec();
        let charset = charset(&aff);
        assert_eq!(
            decode(b"c\xBDur \xE9".to_vec(), &charset).unwrap(),
            "cœur é"
        );
        assert_eq!(decode(b"\xBD".to_vec(), "ISO8859-1").unwrap(), "½");
        assert_eq!(decode("œ".into(), "ISO8859-1").unwrap(), "œ");
        assert!(decode(b"\xBD".to_vec(), "KOI8-R").is_err());
    }
}
