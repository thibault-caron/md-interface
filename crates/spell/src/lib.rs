//! Spelling mistakes of a markdown text, with Hunspell dictionaries. No UI.
//! Apart from `mdi_lint`: a suggestion is a guess, which "fix all" and fix on
//! save must never apply.
//!
//! No dictionary is built in: [`find`] looks for one in the folders it is
//! given, [`Dictionary::load`] reads it (some ms: not on the UI thread).

mod dictionary;
mod guess;
mod text;
mod user_words;

use std::{collections::HashSet, sync::Arc};

pub use dictionary::{Dictionary, find};
pub use guess::guess;
pub use text::{Mistake, mistakes};
pub use user_words::UserWords;

/// The language of a text when neither its front matter nor the settings
/// tell, and it can't be guessed.
pub const DEFAULT_LANGUAGE: &str = "en-US";

/// The dictionaries a text is checked with, and the user's words.
#[derive(Clone, Default)]
pub struct Speller {
    /// A word is right if one of them knows it.
    pub dictionaries: Vec<Arc<Dictionary>>,
    pub user_words: UserWords,
}

impl Speller {
    /// Whether `word` is right, or can't be judged: in a script that no
    /// dictionary is for (Greek with an English one).
    pub fn check(&self, word: &str) -> bool {
        let word = plain(word);
        if self.user_words.knows(&word) {
            return true;
        }
        let mut judges = self.judges(&word).peekable();
        judges.peek().is_none() || judges.any(|d| d.check(&word))
    }

    /// The dictionaries for the script of `word`.
    fn judges(&self, word: &str) -> impl Iterator<Item = &Arc<Dictionary>> {
        let latin = is_latin(word);
        let all = self.dictionaries.iter();
        all.filter(move |d| d.is_latin() == latin)
    }

    /// What `word` may have been meant to be, the best guesses first. Slow
    /// (up to 0.2 s): only when asked, not on the UI thread.
    pub fn suggest(&self, word: &str) -> Vec<String> {
        let plain = plain(word);
        let judges = self.judges(&plain);
        let mut lists: Vec<_> = judges.map(|d| d.suggest(&plain).into_iter()).collect();
        // The best of each dictionary, then the second ones...
        let (mut out, mut seen) = (vec![], HashSet::new());
        loop {
            let row: Vec<_> = lists.iter_mut().filter_map(Iterator::next).collect();
            if row.is_empty() {
                break;
            }
            out.extend(row.into_iter().filter(|s| seen.insert(s.clone())));
        }
        if word.contains('’') {
            out.iter_mut().for_each(|s| *s = s.replace('\'', "’"));
        }
        out
    }
}

/// With the apostrophe dictionaries use.
fn plain(word: &str) -> String {
    word.replace('’', "'").replace(text::SOFT_HYPHEN, "")
}

/// Whether its first letter is a Latin one.
fn is_latin(word: &str) -> bool {
    let first = word.chars().find(|c| c.is_alphabetic());
    first.is_none_or(|c| matches!(c, '\0'..='\u{24F}' | '\u{1E00}'..='\u{1EFF}'))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn speller() -> Speller {
        let english = "SET UTF-8\nTRY esianrtolcdugmphbyfvkwz'\nSFX S Y 1\nSFX S 0 's .\n";
        let french = "SET UTF-8\nTRY esantirulo\nPFX L Y 1\nPFX L 0 l' .\n";
        Speller {
            dictionaries: vec![
                Dictionary::new(english, "2\nhello\nfriend/S\n")
                    .unwrap()
                    .into(),
                Dictionary::new(french, "2\nhomme/L\nété/L\n")
                    .unwrap()
                    .into(),
            ],
            user_words: UserWords::parse("Obsidian\nmdi\n"),
        }
    }

    #[test]
    fn right_if_one_dictionary_knows() {
        let speller = speller();
        for word in ["hello", "Hello", "friend's", "friend’s", "l’homme", "été"] {
            assert!(speller.check(word), "{word}");
        }
        for word in ["helo", "hommme", "friend'z"] {
            assert!(!speller.check(word), "{word}");
        }
    }

    #[test]
    fn user_words() {
        let speller = speller();
        for word in ["Obsidian", "Obsidian’s", "l'Obsidian", "mdi", "Mdi"] {
            assert!(speller.check(word), "{word}");
        }
        assert!(!speller.check("obsidian"));
    }

    #[test]
    fn another_script_is_not_judged() {
        assert!(speller().check("λόγος"));
        assert!(Speller::default().check("anythng"));
    }

    #[test]
    fn suggests_with_the_same_apostrophe() {
        let speller = speller();
        assert_eq!(speller.suggest("helo")[0], "hello");
        assert!(speller.suggest("l’hommme").contains(&"l’homme".into()));
    }

    /// The dictionaries that come with the app.
    #[test]
    fn packaged_dictionaries() {
        let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../../app/assets/dictionaries");
        let load = |language| {
            let aff = find(&[folder.into()], language).unwrap();
            Speller {
                dictionaries: vec![Dictionary::load(&aff).unwrap().into()],
                ..Default::default()
            }
        };
        let english = load(DEFAULT_LANGUAGE);
        assert!(english.check("doesn’t") && english.check("Friends"));
        assert!(!english.check("recieve") && !english.check("été"));
        let french = load("fr-FR");
        assert!(french.check("l’été") && french.check("Œuvres") && french.check("qu'elles"));
        assert!(!french.check("hommme"));
    }
}

/// Keeps this crate free of UI, as `mdi_lint`.
#[cfg(test)]
mod portability {
    #[test]
    fn only_ui_free_dependencies() {
        let manifest = include_str!("../Cargo.toml");
        let deps = manifest.split("[dependencies]").nth(1).unwrap();
        for line in deps.lines().filter(|l| !l.is_empty()) {
            let name = line.split(['.', ' ', '=']).next().unwrap();
            assert!(
                ["mdi_markdown", "spellbook", "whatlang"].contains(&name),
                "`{name}`"
            );
        }
    }
}
