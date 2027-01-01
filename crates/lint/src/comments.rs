//! markdownlint's comments that turn rules on and off inside a file:
//! `<!-- markdownlint-disable MD013 -->`, `-enable`, `-disable-line`,
//! `-disable-next-line`, `-disable-file`, `-enable-file`, `-capture`,
//! `-restore`. After the word: rule IDs, aliases or tags (any case, others
//! ignored); none means every rule, but turns on no preference (`mdi`) the
//! config has off. A change counts from its own line on.
//!
//! Only real comments count: not those shown in code (rumdl does the same;
//! markdownlint takes them).

use mdi_markdown::model::MarkKind;

use crate::{doc::Doc, rules};

/// A set of rules: bit `i` is `rules()[i]`.
pub(crate) type Set = u64;

const PREFIX: &str = "markdownlint-";

/// Which rules run on which lines.
pub(crate) struct Lines {
    /// Rules on from a line on, until the next entry. Never empty.
    from: Vec<(usize, Set)>,
    /// Rules off on one line only, in line order.
    off: Vec<(usize, Set)>,
}

impl Lines {
    /// `on`: the config's rules.
    pub fn new(doc: &Doc, on: Set) -> Self {
        let mut found = directives(doc);
        let ours = rules().iter().enumerate();
        let off = ours
            .filter(|(i, r)| r.is_preference() && on >> i & 1 == 0)
            .fold(0, |set: Set, (i, _)| set | 1 << i);
        for d in &mut found {
            if d.rules == Set::MAX && d.word.starts_with("enable") {
                d.rules &= !off;
            }
        }
        let start = found.iter().fold(on, |on, d| match d.word {
            "disable-file" => on & !d.rules,
            "enable-file" => on | d.rules,
            _ => on,
        });
        let mut lines = Lines {
            from: vec![(0, start)],
            off: vec![],
        };
        // (Nothing captured: `restore` goes back to the config.)
        let (mut now, mut captured) = (start, on);
        for d in found {
            match d.word {
                "disable" => now &= !d.rules,
                "enable" => now |= d.rules,
                "capture" => captured = now,
                "restore" => now = captured,
                "disable-line" => lines.off.push((d.line, d.rules)),
                "disable-next-line" => lines.off.push((d.line + 1, d.rules)),
                _ => {}
            }
            if lines.from.last().is_some_and(|&(_, set)| set != now) {
                lines.from.push((d.line, now));
            }
        }
        lines.off.sort_by_key(|&(line, _)| line);
        lines
    }

    /// The rules on somewhere.
    pub fn any(&self) -> Set {
        self.from.iter().fold(0, |all, (_, set)| all | set)
    }

    /// No comment changes anything: [`Self::any`] is on everywhere.
    pub fn is_uniform(&self) -> bool {
        self.from.len() == 1 && self.off.is_empty()
    }

    pub fn is_on(&self, rule: usize, line: usize) -> bool {
        let k = self.from.partition_point(|&(from, _)| from <= line);
        let k_off = self.off.partition_point(|&(at, _)| at < line);
        let mut off = self.off[k_off..].iter().take_while(|&&(at, _)| at == line);
        // (Entry 0 starts at line 0.)
        self.from[k - 1].1 >> rule & 1 == 1 && off.all(|(_, set)| set >> rule & 1 == 0)
    }
}

struct Directive<'a> {
    line: usize,
    word: &'a str,
    rules: Set,
}

fn directives<'a>(doc: &Doc<'a>) -> Vec<Directive<'a>> {
    let mut out = Vec::new();
    for mark in doc.marks.iter().filter(|m| m.kind == MarkKind::Html) {
        let html = &doc.text[mark.range.clone()];
        let mut at = 0;
        while let Some(i) = html[at..].find("<!--") {
            let start = at + i + 4;
            let Some(len) = html[start..].find("-->") else {
                break;
            };
            at = start + len + 3;
            // On one line, as markdownlint wants it.
            let comment = html[start..start + len].trim_matches([' ', '\t']);
            let named = comment
                .get(..PREFIX.len())
                .is_some_and(|p| p.eq_ignore_ascii_case(PREFIX));
            if !named || comment.contains('\n') {
                continue;
            }
            let mut words = comment[PREFIX.len()..].split_whitespace();
            let Some(word) = words.next().and_then(known) else {
                continue;
            };
            let names: Vec<&str> = words.collect();
            let rules = match names.is_empty() {
                true => Set::MAX,
                false => names.iter().fold(0, |set, name| set | named_rules(name)),
            };
            out.push(Directive {
                line: doc.line_of(mark.range.start + start),
                word,
                rules,
            });
        }
    }
    out
}

fn known(word: &str) -> Option<&'static str> {
    const WORDS: [&str; 8] = [
        "disable",
        "enable",
        "disable-line",
        "disable-next-line",
        "disable-file",
        "enable-file",
        "capture",
        "restore",
    ];
    WORDS.into_iter().find(|w| w.eq_ignore_ascii_case(word))
}

/// The rules `name` is the ID, an alias or a tag of.
fn named_rules(name: &str) -> Set {
    let rules = rules().iter().enumerate();
    rules
        .filter(|(_, r)| r.is_named(name) || r.has_tag(name))
        .fold(0, |set, (i, _)| set | 1 << i)
}

#[cfg(test)]
mod tests {
    use crate::tests::found;

    /// The lines MD009 is reported on.
    fn lines(text: &str) -> Vec<usize> {
        let found = found(text).into_iter();
        found
            .filter(|(id, _)| *id == "MD009")
            .map(|(_, line)| line)
            .collect()
    }

    #[test]
    fn disable_and_enable() {
        let text = "a   \n\n<!-- markdownlint-disable MD009 -->\na   \n<!-- markdownlint-enable MD009 -->\n\nb   \nc   \n";
        assert_eq!(lines(text), [1, 7, 8]);
        // Every rule, an alias, a tag, any case; other words are ignored.
        for names in ["", "no-trailing-spaces", "WHITESPACE", "md009 too noisy"] {
            let text = format!("a   \n\n<!--markdownlint-DISABLE {names} -->\na   \n");
            assert_eq!(lines(&text), [1], "{names}");
        }
        // From the comment's own line on.
        assert_eq!(lines("# A\n\na <!-- markdownlint-disable --> b   \n"), []);
        // No rule of ours, or of anyone.
        for names in ["MD010", "MD999", "MD009,"] {
            let text = format!("<!-- markdownlint-disable {names} -->\na   \n");
            assert_eq!(lines(&text), [2], "{names}");
        }
    }

    #[test]
    fn one_line_or_the_file() {
        let text = "a <!-- markdownlint-disable-line -->   \nb   \n<!-- markdownlint-disable-next-line MD010 MD009 -->\nc   \nd   \n";
        assert_eq!(lines(text), [2, 5]);
        let text = "a   \n\n<!-- markdownlint-disable-file MD009 -->\n\nb   \n";
        assert_eq!(lines(text), []);
        let text =
            "<!-- markdownlint-disable-file -->\n\na   \n\n<!-- markdownlint-enable -->\n\nb   \n";
        assert_eq!(lines(text), [7]);
    }

    #[test]
    fn capture_and_restore() {
        let text = "<!-- markdownlint-disable MD009 -->\n<!-- markdownlint-capture -->\n<!-- markdownlint-enable MD009 -->\na   \n<!-- markdownlint-restore -->\nb   \n";
        assert_eq!(lines(text), [4]);
        // Nothing captured: as at the start.
        let text = "<!-- markdownlint-disable -->\na   \n\n<!-- markdownlint-restore -->\n\nb   \n";
        assert_eq!(lines(text), [6]);
    }

    #[test]
    fn only_real_comments() {
        let c = "<!-- markdownlint-disable -->";
        assert_eq!(lines(&format!("```md\n{c}\n```\n\n`{c}`\n\na   \n")), [7]);
        assert_eq!(lines("<!--\nmarkdownlint-disable\n-->\n\na   \n"), [5]);
        assert_eq!(lines("<!-- markdownlint-disabled -->\n\na   \n"), [3]);
    }

    /// `enable` turns on a rule the config has off, as in markdownlint.
    #[test]
    fn enables_what_the_config_disables() {
        let mut config = crate::Config::default();
        config.set("default", false);
        let text = "a   \n\n<!-- markdownlint-enable MD009 -->\n\nb   \n";
        let found = crate::lint(text, &config);
        assert_eq!(found.len(), 1);
        assert_eq!(&text[..found[0].range.start], text.trim_end());
    }
}
