//! Lint: markdownlint-compatible rules (same IDs, aliases, tags, defaults
//! and fixes, so results match a CI running markdownlint) returning
//! [`Diagnostic`]s, each with an optional fix as a [`Transaction`].
//!
//! Rules read the shared parse ([`Parsed`]): blocks, list ranges and a
//! line index, no parse of their own (but for MD005 and MD007's fix, which
//! parses its list again to check it).
//!
//! Pure and synchronous: the app runs [`lint_parsed`] off the UI thread. Reading
//! `.markdownlint.json` is the caller's job; it feeds the keys to
//! [`Config::set`]. See `docs/commands-and-lint.md`.

mod comments;
mod doc;
mod options;
mod rules;

use std::{ops::Range, sync::Arc};

use mdi_markdown::Parsed;
use mdi_text::{Edit, Transaction};

use doc::Doc;
pub use options::OptionValue;
pub(crate) use options::Options;

/// The tag of the rules that are not markdownlint's but the user's
/// preferences: off unless the config names them.
pub const PREFERENCES: &str = "mdi";

/// A lint rule, as markdownlint names it.
pub struct Rule {
    /// `MD009`.
    pub id: &'static str,
    /// `no-trailing-spaces`. The first one is shown.
    pub aliases: &'static [&'static str],
    /// markdownlint's tags (`whitespace`, `headings`...): a config key can
    /// turn all the rules of a tag on or off.
    pub tags: &'static [&'static str],
    pub description: &'static str,
    check: fn(&Doc, &mut Sink),
}

impl Rule {
    /// Whether `key` is the rule's ID or one of its aliases (any case).
    pub(crate) fn is_named(&self, key: &str) -> bool {
        std::iter::once(&self.id)
            .chain(self.aliases)
            .any(|name| key.eq_ignore_ascii_case(name))
    }

    /// Not one of markdownlint's.
    pub fn is_ours(&self) -> bool {
        self.id.starts_with("MDI")
    }

    /// One of the user's preferences ([`PREFERENCES`]), not markdownlint's.
    pub fn is_preference(&self) -> bool {
        self.tags.contains(&PREFERENCES)
    }

    pub(crate) fn has_tag(&self, key: &str) -> bool {
        self.tags.iter().any(|t| key.eq_ignore_ascii_case(t))
    }
}

/// The rule with this ID or alias (any case).
pub fn rule(key: &str) -> Option<&'static Rule> {
    rules().iter().find(|r| r.is_named(key))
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

/// One problem found. Small and with no heap data of its own (a big file
/// can have 100k of them; the few rules that need a text share it): its
/// message and fix are built when asked for.
#[derive(Clone, Debug)]
pub struct Diagnostic {
    pub rule: &'static Rule,
    /// Bytes of the text: what to underline.
    pub range: Range<usize>,
    detail: Detail,
    /// `None` if the rule cannot fix it automatically.
    fix: Option<Fix>,
}

/// The numbers behind a message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Detail {
    None,
    /// MD001: `Expected: h2; Actual: h3`.
    Level {
        expected: u8,
        actual: u8,
    },
    /// `Expected: 1; Actual: 3`, then `; Above` or `; Below` if `side`.
    Count {
        expected: u32,
        actual: u32,
        side: Option<&'static str>,
    },
    /// `Expected: dash; Actual: plus`.
    Style {
        expected: &'static str,
        actual: &'static str,
    },
    /// What is wrong, where a rule has several cases.
    Note(&'static str),
    /// `Expected: GitHub`.
    Expected(Arc<str>),
    /// As `Note`, with a text made at run time: the YAML parser's message.
    #[cfg_attr(not(feature = "yaml"), allow(dead_code))]
    Text(Arc<str>),
    /// MD026: `Punctuation: '.'`.
    Char(char),
    /// MD010: `Column: 5`.
    Column(u32),
    /// MD009: `Expected: 0 or 2; Actual: 3` (just `0` if `br` < 2).
    BrSpaces {
        br: u32,
        actual: u32,
    },
}

/// A fix: replace the range by `insert` (or change its two ends).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Fix {
    start: usize,
    end: usize,
    insert: Insert,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Insert {
    Nothing,
    /// This many line breaks.
    Newlines(u32),
    /// This many spaces.
    Spaces(u32),
    /// This number, in digits.
    Number(u32),
    /// This ASCII character (a list marker).
    Char(u8),
    /// One ASCII character before the range and one after it (MD034: a bare
    /// URL becomes an autolink, `<url>`).
    Around(u8, u8),
    /// The first and last `n` bytes become this ASCII character (`_a_` to
    /// `*a*`).
    Delimiters(u8, u8),
    Text(Arc<str>),
    /// MD011: `(text)[url]` to `[text](url)`; the `)` is this far in.
    Reversed(u32),
    /// MD005, MD007: each of these ranges (of the text) becomes that many
    /// spaces: a whole list, whose lines only move right together.
    Indent(Arc<[(Range<usize>, u32)]>),
}

impl Fix {
    pub(crate) fn new(range: Range<usize>, insert: Insert) -> Self {
        Self {
            start: range.start,
            end: range.end,
            insert,
        }
    }

    /// One edit, or two where both ends change.
    fn push_edits(&self, edits: &mut Vec<Edit>) {
        let text = match &self.insert {
            Insert::Nothing => String::new(),
            Insert::Newlines(n) => "\n".repeat(*n as usize),
            Insert::Spaces(n) => " ".repeat(*n as usize),
            Insert::Number(n) => n.to_string(),
            Insert::Char(c) => char::from(*c).to_string(),
            Insert::Text(s) => s.to_string(),
            Insert::Around(before, after) => {
                edits.push(Edit::new(
                    self.start..self.start,
                    char::from(*before).to_string(),
                ));
                edits.push(Edit::new(
                    self.end..self.end,
                    char::from(*after).to_string(),
                ));
                return;
            }
            Insert::Delimiters(c, n) => {
                let n = usize::from(*n);
                let text = char::from(*c).to_string().repeat(n);
                edits.push(Edit::new(self.start..self.start + n, text.clone()));
                edits.push(Edit::new(self.end - n..self.end, text));
                return;
            }
            Insert::Reversed(close) => {
                let close = self.start + *close as usize;
                edits.push(Edit::new(self.start..self.start + 1, "["));
                edits.push(Edit::new(close..close + 2, "]("));
                edits.push(Edit::new(self.end - 1..self.end, ")"));
                return;
            }
            Insert::Indent(lines) => {
                let lines = lines.iter();
                edits.extend(lines.map(|(r, n)| Edit::new(r.clone(), " ".repeat(*n as usize))));
                return;
            }
        };
        edits.push(Edit::new(self.start..self.end, text));
    }
}

impl Diagnostic {
    /// The rule's description, plus details (`Expected: h2; Actual: h3`).
    pub fn message(&self) -> String {
        let description = self.rule.description;
        match &self.detail {
            Detail::None => description.to_string(),
            Detail::Level { expected, actual } => {
                format!("{description} [Expected: h{expected}; Actual: h{actual}]")
            }
            Detail::Count {
                expected,
                actual,
                side,
            } => {
                let side = side.map(|s| format!("; {s}")).unwrap_or_default();
                format!("{description} [Expected: {expected}; Actual: {actual}{side}]")
            }
            Detail::Style { expected, actual } => {
                format!("{description} [Expected: {expected}; Actual: {actual}]")
            }
            Detail::Note(note) => format!("{description} [{note}]"),
            Detail::Text(text) => format!("{description} [{text}]"),
            Detail::Expected(text) => format!("{description} [Expected: {text}]"),
            Detail::Char(c) => format!("{description} [Punctuation: '{c}']"),
            Detail::Column(c) => format!("{description} [Column: {c}]"),
            Detail::BrSpaces { br, actual } => {
                let expected = match br {
                    0 | 1 => "0".to_string(),
                    br => format!("0 or {br}"),
                };
                format!("{description} [Expected: {expected}; Actual: {actual}]")
            }
        }
    }

    /// The rule can fix this one.
    pub fn is_fixable(&self) -> bool {
        self.fix.is_some()
    }

    /// The fix, as one transaction; `None` if the rule has none.
    pub fn fix(&self) -> Option<Transaction> {
        let mut edits = Vec::new();
        self.fix.as_ref()?.push_edits(&mut edits);
        Some(Transaction::new(edits))
    }
}

/// Which rules run, and their options. Starts with every rule of markdownlint
/// on, and its default options.
#[derive(Clone, Debug)]
pub struct Config {
    enabled: Vec<bool>,
    options: Options,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            enabled: rules().iter().map(|r| !r.is_preference()).collect(),
            options: Options::default(),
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
            // `"default": true` is for markdownlint's rules.
            if all && !(on && rule.is_preference()) || rule.is_named(key) || rule.has_tag(key) {
                *enabled = on;
                known = true;
            }
        }
        known
    }

    /// Sets option `name` of rule `key` (ID or alias, any case), as in
    /// `"MD013": { "line_length": 100 }`. `Err` says why it was not used:
    /// an unknown rule or option, a value of the wrong kind, or an option
    /// we don't support yet (it is then ignored, the default stays).
    pub fn set_option(&mut self, key: &str, name: &str, value: &OptionValue) -> Result<(), String> {
        let rule = rule(key).ok_or_else(|| format!("{key}: no such rule (yet)"))?;
        self.options
            .set(rule.id, name, value)
            .map_err(|e| format!("{key}.{name}: {e}"))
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

/// [`lint`] reading `parsed`, the current parse of `text`. Comments in the
/// text (`<!-- markdownlint-disable -->`) turn rules on and off too.
pub fn lint_parsed(text: &str, parsed: &Parsed, config: &Config) -> Vec<Diagnostic> {
    let mut doc = Doc::new(text, parsed, &config.options);
    let blanks = rule("MD012").is_some_and(|r| config.is_enabled(r));
    doc.max_blanks = blanks.then_some(config.options.max_blanks);
    let on = |id| rule(id).is_some_and(|r| config.is_enabled(r));
    doc.prefers = doc::Prefers {
        tags: on("MDI001"),
        quotes: on("MDI003"),
        brackets: on("MDI004"),
    };
    let on = config.enabled.iter().enumerate();
    let on = on.fold(0, |set, (i, &on)| set | comments::Set::from(on) << i);
    let lines = comments::Lines::new(&doc, on);
    let mut out = Vec::new();
    for (i, rule) in rules().iter().enumerate() {
        if lines.any() >> i & 1 == 0 {
            continue;
        }
        let from = out.len();
        let mut sink = Sink {
            rule,
            out: &mut out,
        };
        (rule.check)(&doc, &mut sink);
        if !lines.is_uniform() {
            let kept = out.split_off(from).into_iter();
            out.extend(kept.filter(|d| lines.is_on(i, doc.line_of(d.range.start))));
        }
    }
    out.sort_by_key(|d| (d.range.start, d.rule.id));
    out
}

/// "Fix all": one transaction (one undo step) with the fixes of
/// `diagnostics` that don't touch the same text as an earlier one. Fixes
/// left out are found again by the next lint run.
pub fn fix_all(diagnostics: &[Diagnostic]) -> Transaction {
    let mut fixes: Vec<Fix> = diagnostics.iter().filter_map(|d| d.fix.clone()).collect();
    // The widest fix first where two start together: deleting a line wins
    // over trimming its spaces. But insertions before all: a new line goes
    // before the `<` of `Around`, not after it.
    fixes.sort_by_key(|f| (f.start, f.start != f.end, std::cmp::Reverse(f.end)));
    // Linear: a fix clashes with a taken one starting before it only if it
    // starts before the furthest end of those (`reach`); the taken ones
    // starting at the same byte (`group`) are compared one by one.
    let mut reach = 0;
    let mut group: Vec<Range<usize>> = Vec::new();
    let mut edits: Vec<Edit> = Vec::new();
    for fix in fixes {
        let range = fix.start..fix.end;
        if group.first().is_some_and(|g| g.start < range.start) {
            reach = group.drain(..).map(|g| g.end).fold(reach, usize::max);
        }
        let clash = range.start < reach || group.iter().any(|t| overlap(&range, t));
        if !clash {
            group.push(range);
            fix.push_edits(&mut edits);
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
    fn report(&mut self, range: Range<usize>, detail: Detail, fix: Option<Fix>) {
        self.out.push(Diagnostic {
            rule: self.rule,
            range,
            detail,
            fix,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every rule but those a piece of a document can't follow: a title
    /// first (MD041), definitions that are used (MD053).
    fn config() -> Config {
        Config::from_keys([("MD041", false), ("MD053", false)])
    }

    /// `(rule id, 1-based line)` of each diagnostic.
    pub(super) fn found(text: &str) -> Vec<(&'static str, usize)> {
        lint(text, &config())
            .iter()
            .map(|d| (d.rule.id, text[..d.range.start].matches('\n').count() + 1))
            .collect()
    }

    pub(super) fn fixed(text: &str) -> String {
        let tx = fix_all(&lint(text, &config()));
        match tx.compose(text) {
            Some((span, new)) => format!("{}{new}{}", &text[..span.start], &text[span.end..]),
            None => text.to_string(),
        }
    }

    /// B13: front matter is neither linted nor fixed, and the first heading
    /// after it needs no blank line above.
    #[test]
    fn front_matter_is_skipped() {
        let text = "---\nname: A   \nb:\t1\n\n\n---\n# H\n\nx\n";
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
        let md009 = rule("MD009").unwrap();
        assert!(config.set("no-trailing-spaces", false));
        assert!(!config.is_enabled(md009));
        assert!(config.set("md009", true));
        assert!(config.is_enabled(md009));
        assert!(config.set("whitespace", false));
        assert!(!config.is_enabled(md009));
        assert!(config.set("default", true));
        assert!(
            rules()
                .iter()
                .all(|r| config.is_enabled(r) != r.is_preference())
        );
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

    /// `fix_all` against the plain rule: a fix is taken unless it overlaps
    /// one taken before it (in start order, widest first).
    #[test]
    fn fix_all_skips_exactly_the_clashes() {
        let fix = |s: usize, e: usize| Diagnostic {
            rule: &rules()[0],
            range: s..e,
            detail: Detail::None,
            fix: Some(Fix::new(s..e, Insert::Nothing)),
        };
        let mut seed = 7u64;
        for _ in 0..300 {
            let diags: Vec<Diagnostic> = (0..12)
                .map(|_| {
                    seed = seed
                        .wrapping_mul(6364136223846793005)
                        .wrapping_add(1442695040888963407);
                    let s = (seed >> 33) as usize % 20;
                    let len = (seed >> 50) as usize % 4;
                    fix(s, s + len)
                })
                .collect();
            let mut want: Vec<Range<usize>> = diags.iter().map(|d| d.range.clone()).collect();
            want.sort_by_key(|r| (r.start, !r.is_empty(), std::cmp::Reverse(r.end)));
            let mut taken: Vec<Range<usize>> = Vec::new();
            for r in want {
                if !taken.iter().any(|t| overlap(&r, t)) {
                    taken.push(r);
                }
            }
            let got: Vec<Range<usize>> = fix_all(&diags)
                .edits
                .iter()
                .map(|e| e.range.clone())
                .collect();
            assert_eq!(got, taken);
        }
    }

    #[test]
    fn fix_all_is_one_transaction_without_clashes() {
        // MD022 and MD032 both want a blank line at the same place.
        assert_eq!(fixed("# Title\n- a\n"), "# Title\n\n- a\n");
        assert_eq!(fixed("#Title   \n\n\n\ntext"), "# Title\n\ntext\n");
        // A blank line and the `<` of MD034 at the same place.
        assert_eq!(fixed("# T\nhttp://a.io\n"), "# T\n\n<http://a.io>\n");
        assert_eq!(fixed("# T\na@b.co\n"), "# T\n\n<a@b.co>\n");
        let code = "# T\n\n```sh\nx\n```\n";
        assert_eq!(
            fixed(&format!("{code}http://a.io\n")),
            format!("{code}\n<http://a.io>\n")
        );
        // MD012 + MD047 at the end of the text: the MD047 fix turns the
        // last line into a new blank line, so a second run finishes it.
        let once = fixed("a\n\n\n ");
        assert_eq!(once, "a\n\n\n");
        assert_eq!(fixed(&once), "a\n");
        assert_eq!(fixed("a\n\n"), "a\n");
        assert_eq!(fixed("a\n\n\n\n"), "a\n");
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
                ["mdi_text", "mdi_markdown", "memchr", "saphyr-parser"].contains(&name),
                "`{name}`: mdi_lint must stay free of UI crates (docs/portability.md)"
            );
        }
    }
}
