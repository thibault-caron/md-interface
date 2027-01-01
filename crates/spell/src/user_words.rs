//! The words the user added: a text file, one word a line.

use std::{
    collections::HashSet,
    fs::{self, OpenOptions},
    io::{self, ErrorKind, Write as _},
    path::Path,
};

#[derive(Clone, Debug, Default)]
pub struct UserWords(HashSet<String>);

impl UserWords {
    pub fn parse(text: &str) -> Self {
        let words = text.lines().map(str::trim).filter(|w| !w.is_empty());
        Self(words.map(crate::plain).collect())
    }

    /// None if there is no such file.
    pub fn load(path: &Path) -> io::Result<Self> {
        Ok(Self::parse(&read(path)?))
    }

    /// Adds `word`, and writes it at the end of the file.
    pub fn add(&mut self, word: &str, path: &Path) -> io::Result<()> {
        let word = crate::plain(word.trim());
        if word.is_empty() || self.0.contains(&word) {
            return Ok(());
        }
        // Edited by hand, the file may lack its last line break.
        let text = read(path)?;
        let gap = if text.is_empty() || text.ends_with('\n') {
            ""
        } else {
            "\n"
        };
        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder)?;
        }
        let mut file = OpenOptions::new().create(true).append(true).open(path)?;
        file.write_all(format!("{gap}{word}\n").as_bytes())?;
        self.0.insert(word);
        Ok(())
    }

    /// Whether `word` was added: as it is, or in lower case (`mdi` is for
    /// `Mdi` too, `Obsidian` not for `obsidian`), or with something around
    /// its apostrophe (`Obsidian's`, `l'Obsidian`).
    pub(crate) fn knows(&self, word: &str) -> bool {
        if self.0.is_empty() {
            return false;
        }
        let added = |w: &str| self.0.contains(w) || self.0.contains(&w.to_lowercase());
        added(word)
            || word.split_once('\'').is_some_and(|(_, w)| added(w))
            || word.rsplit_once('\'').is_some_and(|(w, _)| added(w))
    }
}

fn read(path: &Path) -> io::Result<String> {
    match fs::read_to_string(path) {
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(String::new()),
        read => read,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adds_to_the_file() {
        let folder = std::env::temp_dir().join(format!("mdi_spell_words_{}", std::process::id()));
        let path = folder.join("words.txt");
        let mut words = UserWords::load(&path).unwrap();
        assert!(!words.knows("gpui"));
        words.add("gpui", &path).unwrap();
        fs::write(&path, "gpui\nzed").unwrap();
        words.add("rope", &path).unwrap();
        words.add("rope", &path).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "gpui\nzed\nrope\n");
        assert!(UserWords::load(&path).unwrap().knows("zed"));
        fs::remove_dir_all(folder).unwrap();
    }
}
