//! Times a dictionary and a text, and shows the mistakes met most: `cargo run
//! --release -p mdi_spell --example time -- <folder of dictionaries> <language>
//! <file.md> [word to correct]`.

use std::{collections::HashMap, error::Error, time::Instant};

use mdi_spell::{Dictionary, Speller, find, guess, mistakes};

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [folder, language, file, words @ ..] = args.as_slice() else {
        return Err("usage: time <folder> <language> <file.md> [word]".into());
    };
    let aff = find(&[folder.into()], language).ok_or("no such dictionary")?;
    let start = Instant::now();
    let dictionaries = vec![Dictionary::load(&aff)?.into()];
    println!("{}: {:?}", aff.display(), start.elapsed());
    let speller = Speller {
        dictionaries,
        ..Default::default()
    };

    let parsed = mdi_markdown::parse(&std::fs::read_to_string(file)?);
    let start = Instant::now();
    let guessed = guess(&parsed, &[]);
    println!("guessed {guessed:?}: {:?}", start.elapsed());
    let mut found = vec![];
    for _ in 0..3 {
        let start = Instant::now();
        found = mistakes(&parsed, &speller);
        println!("checked: {:?}, {} mistakes", start.elapsed(), found.len());
    }
    let mut counts = HashMap::<_, usize>::new();
    for mistake in found {
        *counts.entry(mistake.word).or_default() += 1;
    }
    let mut counts: Vec<_> = counts.into_iter().collect();
    counts.sort_by(|a, b| (b.1, &a.0).cmp(&(a.1, &b.0)));
    for (word, count) in counts.iter().take(40) {
        print!("{word} {count}, ");
    }
    println!();
    for word in words {
        let start = Instant::now();
        let guesses = speller.suggest(word);
        println!("{word}: {guesses:?}, {:?}", start.elapsed());
    }
    Ok(())
}
