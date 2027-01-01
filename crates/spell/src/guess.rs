//! Which language a text is in, from its letters: no dictionary is read.

use mdi_markdown::Parsed;
use whatlang::{Detector, Lang};

use crate::{DEFAULT_LANGUAGE, text::prose};

/// Characters read, from the start: enough to be sure (0.1 ms).
const SAMPLE: usize = 2000;

/// The languages to check a text in, when it does not tell: those among
/// `wanted` for the language it is in; the first one if that is not clear (a
/// few words). With none wanted, any language, else [`DEFAULT_LANGUAGE`].
/// All of `wanted` if one is a language that can't be told.
pub fn guess(parsed: &Parsed, wanted: &[String]) -> Vec<String> {
    let codes: Option<Vec<_>> = wanted.iter().map(|w| lang(w)).collect();
    let Some(codes) = codes else {
        return wanted.to_vec();
    };
    // Nothing to choose from: one language, or regions of one.
    if let [first, rest @ ..] = &codes[..]
        && rest.iter().all(|code| code == first)
    {
        return wanted.to_vec();
    }
    let detector = match codes.is_empty() {
        true => Detector::new(),
        false => Detector::with_allowlist(codes.clone()),
    };
    let found = detector.detect(&sample(parsed));
    let found = found.filter(|found| found.is_reliable()).map(|f| f.lang());
    match (wanted, found) {
        ([], found) => {
            let found = found.and_then(|lang| LANGUAGES.iter().find(|l| l.1 == lang));
            vec![found.map_or(DEFAULT_LANGUAGE, |l| l.0).to_string()]
        }
        ([first, ..], None) => vec![first.clone()],
        (_, Some(lang)) => {
            let wanted = wanted.iter().zip(codes).filter(|(_, code)| *code == lang);
            wanted.map(|(w, _)| w.clone()).collect()
        }
    }
}

fn sample(parsed: &Parsed) -> String {
    let mut out = String::new();
    for (_, inlines) in prose(parsed) {
        out.extend(inlines.text.chars().take(SAMPLE));
        out.push('\n');
        if out.len() >= SAMPLE {
            break;
        }
    }
    out
}

/// `fr`, `en-US`, `pt_BR`.
fn lang(tag: &str) -> Option<Lang> {
    let base = tag.split(['-', '_']).next()?.to_lowercase();
    let base = match base.as_str() {
        "no" => "nb",
        base => base,
    };
    Some(LANGUAGES.iter().find(|l| l.0 == base)?.1)
}

/// The languages told apart, by the code dictionaries are named with.
#[rustfmt::skip]
const LANGUAGES: &[(&str, Lang)] = &[
    ("af", Lang::Afr), ("ak", Lang::Aka), ("am", Lang::Amh), ("ar", Lang::Ara),
    ("az", Lang::Aze), ("be", Lang::Bel), ("bg", Lang::Bul), ("bn", Lang::Ben),
    ("ca", Lang::Cat), ("cs", Lang::Ces), ("da", Lang::Dan), ("de", Lang::Deu),
    ("el", Lang::Ell), ("en", Lang::Eng), ("eo", Lang::Epo), ("es", Lang::Spa),
    ("et", Lang::Est), ("fa", Lang::Pes), ("fi", Lang::Fin), ("fr", Lang::Fra),
    ("gu", Lang::Guj), ("he", Lang::Heb), ("hi", Lang::Hin), ("hr", Lang::Hrv),
    ("hu", Lang::Hun), ("hy", Lang::Hye), ("id", Lang::Ind), ("it", Lang::Ita),
    ("ja", Lang::Jpn), ("jv", Lang::Jav), ("ka", Lang::Kat), ("km", Lang::Khm),
    ("kn", Lang::Kan), ("ko", Lang::Kor), ("la", Lang::Lat), ("lt", Lang::Lit),
    ("lv", Lang::Lav), ("mk", Lang::Mkd), ("ml", Lang::Mal), ("mr", Lang::Mar),
    ("my", Lang::Mya), ("nb", Lang::Nob), ("ne", Lang::Nep), ("nl", Lang::Nld),
    ("or", Lang::Ori), ("pa", Lang::Pan), ("pl", Lang::Pol), ("pt", Lang::Por),
    ("ro", Lang::Ron), ("ru", Lang::Rus), ("si", Lang::Sin), ("sk", Lang::Slk),
    ("sl", Lang::Slv), ("sn", Lang::Sna), ("sr", Lang::Srp), ("sv", Lang::Swe),
    ("ta", Lang::Tam), ("te", Lang::Tel), ("th", Lang::Tha), ("tk", Lang::Tuk),
    ("tl", Lang::Tgl), ("tr", Lang::Tur), ("uk", Lang::Ukr), ("ur", Lang::Urd),
    ("uz", Lang::Uzb), ("vi", Lang::Vie), ("yi", Lang::Yid), ("zh", Lang::Cmn),
    ("zu", Lang::Zul),
];

#[cfg(test)]
mod tests {
    use super::*;
    use mdi_markdown::parse;

    const ENGLISH: &str = "# Notes\n\nThis is a text about the weather, which was quite nice \
        yesterday. We walked along the river with our friends, and then we had lunch in a \
        small place that they know well.\n";
    const FRENCH: &str = "# Notes\n\nCeci est un texte sur le temps, qui était plutôt beau hier. \
        Nous avons marché le long de la rivière avec nos amis, puis nous avons déjeuné dans un \
        petit endroit qu'ils connaissent bien.\n";
    const GERMAN: &str = "Das ist ein Text über das Wetter, das gestern ziemlich schön war. Wir \
        sind mit unseren Freunden am Fluss entlang gegangen und haben dann zu Mittag gegessen.\n";

    fn guessed(text: &str, wanted: &[&str]) -> Vec<String> {
        let wanted: Vec<_> = wanted.iter().map(|w| w.to_string()).collect();
        guess(&parse(text), &wanted)
    }

    #[test]
    fn among_those_wanted() {
        let wanted = ["en-US", "fr", "en-GB", "de_DE"];
        assert_eq!(guessed(ENGLISH, &wanted), ["en-US", "en-GB"]);
        assert_eq!(guessed(FRENCH, &wanted), ["fr"]);
        assert_eq!(guessed(GERMAN, &wanted), ["de_DE"]);
        // Too short: the first.
        assert_eq!(guessed("# Todo\n", &["fr", "en"]), ["fr"]);
        assert_eq!(guessed("", &["fr", "en"]), ["fr"]);
    }

    #[test]
    fn among_all() {
        assert_eq!(guessed(FRENCH, &[]), ["fr"]);
        assert_eq!(guessed(GERMAN, &[]), ["de"]);
        assert_eq!(guessed("# Todo\n", &[]), ["en-US"]);
    }

    #[test]
    fn nothing_to_choose() {
        assert_eq!(guessed(FRENCH, &["en"]), ["en"]);
        // Breton can't be told.
        assert_eq!(guessed(FRENCH, &["en", "br"]), ["en", "br"]);
    }

    /// Code in another language does not count.
    #[test]
    fn from_the_prose() {
        let code = "```\nthe code of this is in English and it is rather long\n```\n\n".repeat(40);
        assert_eq!(guessed(&format!("{code}{FRENCH}"), &["en", "fr"]), ["fr"]);
    }
}
