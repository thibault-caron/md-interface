//! Lint: markdownlint-compatible rules (same IDs, aliases, tags, defaults
//! and fixes, so results match a CI running markdownlint) returning
//! [`Diagnostic`]s, each with an optional fix as a [`Transaction`].
//!
//! Rules read the shared parse ([`Parsed`]): blocks, list ranges and a
//! line index, no parse of their own.
//!
//! Pure and synchronous: the app runs [`lint_parsed`] off the UI thread. Reading
//! `.markdownlint.json` is the caller's job; it feeds the keys to
//! [`Config::set`]. See `docs/commands-and-lint.md`.

mod doc;
mod rules;

use std::ops::Range;

use mdi_markdown::Parsed;
use mdi_text::{Edit, Transaction};

use doc::Doc;

/// A lint rule, as markdownlint names it.
pub struct Rule {
    /// `MD009`.
    pub id: &'static str,
    /// `no-trailing-spaces`.
    pub alias: &'static str,
    /// markdownlint's tags (`whitespace`, `headings`...): a config key can
    /// turn all the rules of a tag on or off.
    pub tags: &'static [&'static str],
    pub description: &'static str,
    check: fn(&Doc, &mut Sink),
}

impl std::fmt::Debug for Rule {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.id)
    }
}

/// Every rule we have, in ID order.
pub fn rules() -> &'static [Rule] {
    &rules::RULES
}

/// One problem found.
#[derive(Clone, Debug)]
pub struct Diagnostic {
    pub rule: &'static Rule,
    /// Bytes of the text: what to underline.
    pub range: Range<usize>,
    /// The rule's description, plus details (`Expected: h2; Actual: h3`).
    pub message: String,
    /// `None` if the rule cannot fix it automatically.
    pub fix: Option<Transaction>,
}

/// Which rules run. Starts with every rule on, like markdownlint.
#[derive(Clone, Debug)]
pub struct Config {
    enabled: Vec<bool>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            enabled: vec![true; rules().len()],
        }
    }
}

impl Config {
    /// The config from a `.markdownlint.json`'s keys: `default` first, as
    /// markdownlint does, then the others in file order.
    pub fn from_keys<'a>(keys: impl IntoIterator<Item = (&'a str, bool)>) -> Self {
        let (default, rest): (Vec<_>, Vec<_>) = keys
            .into_iter()
            .partition(|(key, _)| key.eq_ignore_ascii_case("default"));
        let mut config = Self::default();
        for (key, on) in default.into_iter().chain(rest) {
            config.set(key, on);
        }
        config
    }

    /// Applies one key of a `.markdownlint.json`: `default`, a rule ID or
    /// alias, or a tag (case-insensitive). A rule's options
    /// object counts as `true`. Returns `false` for a key we don't know
    /// (a rule we don't have yet, or `extends`...).
    pub fn set(&mut self, key: &str, on: bool) -> bool {
        let all = key.eq_ignore_ascii_case("default");
        let mut known = all;
        for (rule, enabled) in rules().iter().zip(&mut self.enabled) {
            if all
                || key.eq_ignore_ascii_case(rule.id)
                || key.eq_ignore_ascii_case(rule.alias)
                || rule.tags.iter().any(|t| key.eq_ignore_ascii_case(t))
            {
                *enabled = on;
                known = true;
            }
        }
        known
    }

    pub fn is_enabled(&self, rule: &Rule) -> bool {
        rules()
            .iter()
            .position(|r| r.id == rule.id)
            .is_some_and(|i| self.enabled[i])
    }
}

/// Checks `text` (`\n` line breaks) with the enabled rules. Sorted by
/// position. Parses it first: with a parse at hand, use [`lint_parsed`].
pub fn lint(text: &str, config: &Config) -> Vec<Diagnostic> {
    lint_parsed(text, &mdi_markdown::parse(text), config)
}

/// [`lint`] reading `parsed`, the current parse of `text`.
pub fn lint_parsed(text: &str, parsed: &Parsed, config: &Config) -> Vec<Diagnostic> {
    let doc = Doc::new(text, parsed);
    let mut out = Vec::new();
    for (rule, &on) in rules().iter().zip(&config.enabled) {
        if on {
            (rule.check)(
                &doc,
                &mut Sink {
                    rule,
                    out: &mut out,
                },
            );
        }
    }
    out.sort_by_key(|d| (d.range.start, d.rule.id));
    out
}

/// "Fix all": one transaction (one undo step) with the fixes of
/// `diagnostics` that don't touch the same text as an earlier one. Fixes
/// left out are found again by the next lint run.
pub fn fix_all(diagnostics: &[Diagnostic]) -> Transaction {
    let mut fixes: Vec<&Transaction> = diagnostics.iter().filter_map(|d| d.fix.as_ref()).collect();
    // The widest fix first where two start together: deleting a line wins
    // over trimming its spaces.
    fixes.sort_by_key(|tx| tx.span().map(|s| (s.start, std::cmp::Reverse(s.end))));
    let mut edits: Vec<Edit> = Vec::new();
    for tx in fixes {
        let clash = tx
            .edits
            .iter()
            .any(|e| edits.iter().any(|taken| overlap(&e.range, &taken.range)));
        if !clash {
            edits.extend(tx.edits.iter().cloned());
        }
    }
    Transaction::new(edits)
}

/// Two edits can't both apply: their ranges overlap, or both insert at the
/// same place (e.g. two rules each adding the same blank line).
fn overlap(a: &Range<usize>, b: &Range<usize>) -> bool {
    match (a.is_empty(), b.is_empty()) {
        (true, true) => a.start == b.start,
        (true, false) => b.start < a.start && a.start < b.end,
        (false, true) => a.start < b.start && b.start < a.end,
        (false, false) => a.start < b.end && b.start < a.end,
    }
}

/// Where a rule reports its findings.
struct Sink<'a> {
    rule: &'static Rule,
    out: &'a mut Vec<Diagnostic>,
}

impl Sink<'_> {
    fn report(&mut self, range: Range<usize>, detail: Option<String>, fix: Option<Vec<Edit>>) {
        let message = match detail {
            Some(detail) => format!("{} [{detail}]", self.rule.description),
            None => self.rule.description.to_string(),
        };
        self.out.push(Diagnostic {
            rule: self.rule,
            range,
            message,
            fix: fix.map(Transaction::new),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `(rule id, 1-based line)` of each diagnostic.
    pub(super) fn found(text: &str) -> Vec<(&'static str, usize)> {
        lint(text, &Config::default())
            .iter()
            .map(|d| (d.rule.id, text[..d.range.start].matches('\n').count() + 1))
            .collect()
    }

    pub(super) fn fixed(text: &str) -> String {
        let tx = fix_all(&lint(text, &Config::default()));
        match tx.compose(text) {
            Some((span, new)) => format!("{}{new}{}", &text[..span.start], &text[span.end..]),
            None => text.to_string(),
        }
    }

    /// B13: front matter is neither linted nor fixed, and the first heading
    /// after it needs no blank line above.
    #[test]
    fn front_matter_is_skipped() {
        let text = "---\ntitle: A   \nb:\t1\n\n\n---\n# H\n\nx\n";
        assert_eq!(found(text), []);
        assert_eq!(fixed(text), text);
        // The body is still linted.
        assert_eq!(
            found("---\na: 1\n---\n# H\nx   \n"),
            [("MD022", 4), ("MD009", 5)]
        );
    }

    /// B14: CRLF lines (pasted text) are linted and fixed like LF ones.
    #[test]
    fn crlf_lines() {
        assert_eq!(found("a   \r\nb\r\n"), [("MD009", 1)]);
        assert_eq!(fixed("a   \r\nb\r\n"), "a\r\nb\r\n");
        assert_eq!(found("a  \r\nb\r\n"), []); // two spaces: a line break
        assert_eq!(fixed("a\r\n\r\n\r\nb\r\n"), "a\r\n\r\nb\r\n");
        assert_eq!(fixed("# H\r\ntext\r\n"), "# H\r\n\ntext\r\n");
    }

    #[test]
    fn clean_text_has_nothing() {
        let text = "# Title\n\nSome text.\n\n- a\n- b\n\n```rs\nx\n```\n";
        assert_eq!(found(text), []);
    }

    #[test]
    fn config_keys_like_markdownlint() {
        let mut config = Config::default();
        let md009 = &rules()[1];
        assert!(config.set("no-trailing-spaces", false));
        assert!(!config.is_enabled(md009));
        assert!(config.set("md009", true));
        assert!(config.is_enabled(md009));
        assert!(config.set("whitespace", false));
        assert!(!config.is_enabled(md009));
        assert!(config.set("default", true));
        assert!(rules().iter().all(|r| config.is_enabled(r)));
        assert!(!config.set("MD999", false));

        let text = "a  \t\n";
        config.set("default", false);
        assert!(lint(text, &config).is_empty());
        config.set("MD010", true);
        assert_eq!(lint(text, &config).len(), 1);
    }

    #[test]
    fn default_applies_first() {
        let config = Config::from_keys([("MD009", true), ("default", false)]);
        let on: Vec<_> = rules()
            .iter()
            .filter(|r| config.is_enabled(r))
            .map(|r| r.id)
            .collect();
        assert_eq!(on, ["MD009"]);
    }

    #[test]
    fn fix_all_is_one_transaction_without_clashes() {
        // MD022 and MD032 both want a blank line at the same place.
        assert_eq!(fixed("# Title\n- a\n"), "# Title\n\n- a\n");
        assert_eq!(fixed("#Title   \n\n\n\ntext"), "# Title\n\ntext\n");
        // MD012 + MD047 at the end of the text: the MD047 fix turns the
        // last line into a new blank line, so a second run finishes it.
        let once = fixed("a\n\n\n ");
        assert_eq!(once, "a\n\n\n");
        assert_eq!(fixed(&once), "a\n\n");
        assert!(lint("a\n\n", &Config::default()).is_empty());
        assert_eq!(fixed("a   "), "a\n");
    }
}

/// Keeps this crate portable: see `docs/portability.md`.
#[cfg(test)]
mod portability {
    #[test]
    fn only_ui_free_dependencies() {
        let manifest = include_str!("../Cargo.toml");
        let deps = manifest
            .split("[dependencies]")
            .nth(1)
            .and_then(|rest| rest.split("\n[").next())
            .unwrap_or("");
        for line in deps.lines().map(str::trim) {
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let name = line.split(['.', ' ', '=']).next().unwrap();
            assert!(
                ["mdi_text", "mdi_markdown"].contains(&name),
                "`{name}`: mdi_lint must stay free of UI crates (docs/portability.md)"
            );
        }
    }
}
