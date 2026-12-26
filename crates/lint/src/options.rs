//! Rule options, as in a `.markdownlint.json` (`"MD013": { "line_length":
//! 100 }`), with markdownlint's defaults. Values come in as [`OptionValue`]
//! (the caller reads the JSON), so this crate needs no JSON library.

/// One option's value.
#[derive(Clone, Debug, PartialEq)]
pub enum OptionValue {
    Bool(bool),
    Int(i64),
    Str(String),
    /// A list of strings (`["rust", "toml"]`).
    List(Vec<String>),
}

#[derive(Clone, Debug)]
pub(crate) struct Options {
    /// MD009 `br_spaces`: this many trailing spaces make a line break.
    pub br_spaces: u32,
    /// MD009 `strict`: report line-break spaces too.
    pub br_strict: bool,
    /// MD010 `code_blocks`: tabs in code blocks count.
    pub tabs_in_code: bool,
    /// MD010 `spaces_per_tab`: what the fix puts for a tab.
    pub spaces_per_tab: u32,
    /// MD012 `maximum`: blank lines allowed in a row.
    pub max_blanks: u32,
    /// MD022 `lines_above` / `lines_below` (`-1`: any number).
    pub heading_lines_above: i64,
    pub heading_lines_below: i64,
    /// MD024 `siblings_only`: only headings under the same parent clash.
    pub siblings_only: bool,
    /// MD025 `level`: the title's level.
    pub title_level: u8,
    /// MD025 `front_matter_title`: a front matter `title:` counts as the
    /// title. Only the default pattern or `""` (off): we have no regex.
    pub front_matter_title: bool,
    /// MD031 `list_items`: check fences in list items too.
    pub fence_list_items: bool,
    /// MD040 `allowed_languages`: empty = any.
    pub allowed_languages: Vec<String>,
    /// MD040 `language_only`: nothing after the language in the info string.
    pub language_only: bool,
    /// MD051 `ignore_case`.
    pub fragment_ignore_case: bool,
    /// MD003 `style`; empty: like the first one, here and below.
    pub heading_style: &'static str,
    /// MD004 `style`.
    pub bullet: &'static str,
    /// MD026 `punctuation`.
    pub heading_punctuation: String,
    /// MD027 `list_items`.
    pub quote_list_items: bool,
    /// MD029 `style`.
    pub numbering: &'static str,
    /// MD030.
    pub marker_spaces: MarkerSpaces,
    /// MD035 `style`: the line itself (`---`).
    pub rule_style: String,
    /// MD036 `punctuation`.
    pub emphasis_punctuation: String,
    /// MD046, MD048, MD049, MD050 `style`.
    pub code_style: &'static str,
    pub fence_style: &'static str,
    pub emphasis_style: &'static str,
    pub strong_style: &'static str,
    /// MD013.
    pub line_length: LineLength,
}

#[derive(Clone, Debug)]
pub(crate) struct LineLength {
    pub limit: u32,
    pub heading_limit: u32,
    pub code_limit: u32,
    pub code_blocks: bool,
    pub tables: bool,
    pub headings: bool,
    /// Report every long line; by default a line whose part past the limit
    /// has no space (a long URL) is fine.
    pub strict: bool,
}

/// Spaces after a list marker, in lists of one-line items and others.
#[derive(Clone, Debug)]
pub(crate) struct MarkerSpaces {
    pub ul_single: u32,
    pub ul_multi: u32,
    pub ol_single: u32,
    pub ol_multi: u32,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            br_spaces: 2,
            br_strict: false,
            tabs_in_code: true,
            spaces_per_tab: 1,
            max_blanks: 1,
            heading_lines_above: 1,
            heading_lines_below: 1,
            siblings_only: false,
            title_level: 1,
            front_matter_title: true,
            fence_list_items: true,
            allowed_languages: Vec::new(),
            language_only: false,
            fragment_ignore_case: false,
            heading_style: "",
            bullet: "",
            heading_punctuation: ".,;:!。，；：！".into(),
            quote_list_items: true,
            numbering: "one_or_ordered",
            marker_spaces: MarkerSpaces {
                ul_single: 1,
                ul_multi: 1,
                ol_single: 1,
                ol_multi: 1,
            },
            rule_style: String::new(),
            emphasis_punctuation: ".,;:!?。，；：！？".into(),
            code_style: "",
            fence_style: "",
            emphasis_style: "",
            strong_style: "",
            line_length: LineLength {
                limit: 80,
                heading_limit: 80,
                code_limit: 80,
                code_blocks: true,
                tables: true,
                headings: true,
                strict: false,
            },
        }
    }
}

impl Options {
    /// Option `name` of rule `id` (an ID, as in `RULES`).
    pub(crate) fn set(&mut self, id: &str, name: &str, value: &OptionValue) -> Result<(), String> {
        use OptionValue::*;
        let count = |max: i64| -> Result<u32, String> {
            match value {
                Int(n) if (0..=max).contains(n) => Ok(*n as u32),
                _ => Err(format!("expected a number from 0 to {max}")),
            }
        };
        let flag = || match value {
            Bool(b) => Ok(*b),
            _ => Err("expected true or false".to_string()),
        };
        let lines = || match value {
            Int(n) if (-1..=1000).contains(n) => Ok(*n),
            List(_) => Err("a list per heading level is not supported yet".to_string()),
            _ => Err("expected a number from 0 to 1000 (-1: any)".to_string()),
        };
        let text = || match value {
            Str(s) => Ok(s.clone()),
            _ => Err("expected a string".to_string()),
        };
        // `consistent`, or one of `names`.
        let style = |names: &[&'static str]| match value {
            Str(s) if s == "consistent" => Ok(""),
            Str(s) => names
                .iter()
                .find(|n| *n == s)
                .copied()
                .ok_or_else(|| format!("expected consistent, {}", names.join(", "))),
            _ => Err("expected a string".to_string()),
        };
        let ll = &mut self.line_length;
        let spaces = &mut self.marker_spaces;
        match (id, name) {
            ("MD003", "style") => {
                self.heading_style = style(&[
                    "atx",
                    "atx_closed",
                    "setext",
                    "setext_with_atx",
                    "setext_with_atx_closed",
                ])?
            }
            ("MD004", "style") => self.bullet = style(&["asterisk", "dash", "plus"])?,
            ("MD026", "punctuation") => self.heading_punctuation = text()?,
            ("MD027", "list_items") => self.quote_list_items = flag()?,
            ("MD029", "style") => {
                self.numbering = match value {
                    Str(s) if s == "consistent" => return Err("unknown style".into()),
                    _ => style(&["one", "ordered", "one_or_ordered", "zero"])?,
                }
            }
            ("MD030", "ul_single") => spaces.ul_single = count(4)?.max(1),
            ("MD030", "ul_multi") => spaces.ul_multi = count(4)?.max(1),
            ("MD030", "ol_single") => spaces.ol_single = count(4)?.max(1),
            ("MD030", "ol_multi") => spaces.ol_multi = count(4)?.max(1),
            ("MD035", "style") => {
                let style = text()?;
                self.rule_style = match style.as_str() {
                    "consistent" => String::new(),
                    _ => style,
                }
            }
            ("MD036", "punctuation") => self.emphasis_punctuation = text()?,
            ("MD046", "style") => self.code_style = style(&["fenced", "indented"])?,
            ("MD048", "style") => self.fence_style = style(&["backtick", "tilde"])?,
            ("MD049", "style") => self.emphasis_style = style(&["asterisk", "underscore"])?,
            ("MD050", "style") => self.strong_style = style(&["asterisk", "underscore"])?,
            ("MD009", "br_spaces") => self.br_spaces = count(100)?,
            ("MD009", "strict") => self.br_strict = flag()?,
            ("MD010", "code_blocks") => self.tabs_in_code = flag()?,
            ("MD010", "spaces_per_tab") => self.spaces_per_tab = count(16)?,
            ("MD012", "maximum") => self.max_blanks = count(1000)?.max(1),
            ("MD022", "lines_above") => self.heading_lines_above = lines()?,
            ("MD022", "lines_below") => self.heading_lines_below = lines()?,
            ("MD024", "siblings_only") => self.siblings_only = flag()?,
            ("MD025", "level") => self.title_level = count(6)?.max(1) as u8,
            ("MD025", "front_matter_title") => match value {
                Str(s) if s.is_empty() => self.front_matter_title = false,
                Str(_) => return Err("only \"\" (off) is supported, no patterns".into()),
                _ => return Err("expected a string".into()),
            },
            ("MD031", "list_items") => self.fence_list_items = flag()?,
            ("MD040", "allowed_languages") => match value {
                List(langs) => self.allowed_languages = langs.clone(),
                _ => return Err("expected a list of languages".into()),
            },
            ("MD040", "language_only") => self.language_only = flag()?,
            ("MD051", "ignore_case") => self.fragment_ignore_case = flag()?,
            ("MD013", "line_length") => ll.limit = count(100_000)?,
            ("MD013", "heading_line_length") => ll.heading_limit = count(100_000)?,
            ("MD013", "code_block_line_length") => ll.code_limit = count(100_000)?,
            ("MD013", "code_blocks") => ll.code_blocks = flag()?,
            ("MD013", "tables") => ll.tables = flag()?,
            ("MD013", "headings") => ll.headings = flag()?,
            ("MD013", "strict") => ll.strict = flag()?,
            _ => return Err("unknown or not supported yet".into()),
        }
        Ok(())
    }
}
