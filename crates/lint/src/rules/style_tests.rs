//! The rules on how things are written; what is expected was compared with
//! markdownlint 0.42.

use crate::{Config, OptionValue, fix_all, lint};

/// The lines `id` is reported on, and the text once its fixes are applied.
pub(super) fn run(id: &str, options: &[(&str, OptionValue)], text: &str) -> (Vec<usize>, String) {
    let mut config = Config::from_keys([("default", false), (id, true)]);
    for (name, value) in options {
        config.set_option(id, name, value).unwrap();
    }
    let found = lint(text, &config);
    let line = |at: usize| text[..at].matches('\n').count() + 1;
    let lines = found.iter().map(|d| line(d.range.start)).collect();
    let fixed = match fix_all(&found).compose(text) {
        Some((span, new)) => format!("{}{new}{}", &text[..span.start], &text[span.end..]),
        None => text.to_string(),
    };
    (lines, fixed)
}

pub(super) fn check(id: &str, text: &str, lines: &[usize], fixed: &str) {
    let got = run(id, &[], text);
    assert_eq!((&got.0[..], &*got.1), (lines, fixed), "{id}: {text}");
}

/// Reported, with no fix.
pub(super) fn only_reported(id: &str, text: &str, lines: &[usize]) {
    check(id, text, lines, text);
}

pub(super) fn style(name: &str) -> [(&'static str, OptionValue); 1] {
    [("style", OptionValue::Str(name.into()))]
}

#[test]
fn md003_heading_style() {
    only_reported("MD003", "# A #\n\n## B\n\nC\n---\n\n## D ##\n", &[3, 5]);
    only_reported("MD003", "# C#\n\n## B\n", &[]);
    let text = "# a\n\n## b ##\n\nc\n=\n\n### d\n\n### e ###\n";
    assert_eq!(run("MD003", &style("setext_with_atx"), text).0, [1, 3, 10]);
    assert_eq!(run("MD003", &style("atx"), text).0, [3, 5, 10]);
}

#[test]
fn md004_bullets() {
    let text = "* a\n  - b\n    * c\n- d\n\ntext\n\n+ e\n";
    check("MD004", text, &[2, 4, 8], &text.replace(['-', '+'], "*"));
    let (lines, fixed) = run("MD004", &style("dash"), "* a\n- b\n");
    assert_eq!((&lines[..], &*fixed), (&[1][..], "- a\n- b\n"));
    // Would be a horizontal rule.
    only_reported("MD004", "- a\n\nx\n\n+ --\n", &[5]);
    // A list right in an item.
    check("MD004", "- 2. a\n\n+ b\n", &[3], "- 2. a\n\n- b\n");
}

#[test]
fn md020_md021_closed_headings() {
    check(
        "MD020",
        "##B##\n\n##C ##\n",
        &[1, 3],
        "## B ##\n\n## C ##\n",
    );
    // The `#` is part of the text: a space would hide it.
    only_reported("MD020", "# About C#\n", &[1]);
    only_reported("MD020", "##Learn C#\n", &[1]);
    only_reported("MD020", "# A #\n\n# a #b\n\n# E\\#\n\n###\n", &[]);
    check("MD021", "##  D  ##\n\n#  x\n", &[1, 1], "## D ##\n\n#  x\n");
}

#[test]
fn md023_indented_headings() {
    let text = " ## F\n\n  Two\n===\n\n- # in a list\n";
    check(
        "MD023",
        text,
        &[1, 3],
        "## F\n\nTwo\n===\n\n- # in a list\n",
    );
}

#[test]
fn md026_punctuation() {
    let text = "# A.\n\n## B: ##\n\n## C?\n\nD。\n---\n";
    check(
        "MD026",
        text,
        &[1, 3, 7],
        "# A\n\n## B ##\n\n## C?\n\nD\n---\n",
    );
    only_reported("MD026", "# &copy;\n\n# :+1:\n\n# **D.**\n", &[]);
    check(
        "MD026",
        "# Wait...\n\n# &copy;.\n",
        &[1, 3],
        "# Wait\n\n# &copy;\n",
    );
    // Left: a `\\`, an empty line, a closing `#`.
    only_reported("MD026", "# x\\.\n\n# a #.\n", &[1, 3]);
    only_reported("MD026", "a\n.\n===\n", &[2]);
    let options = [("punctuation", OptionValue::Str("?".into()))];
    assert_eq!(run("MD026", &options, text).0, [5]);
}

#[test]
fn md027_md028_quotes() {
    check("MD027", ">  a\n>    b\n> c\n", &[1, 2], "> a\n> b\n> c\n");
    only_reported(
        "MD027",
        ">  - a\n>  - b\n>\n>   ```a\n>    x\n>   ```\n",
        &[1, 2, 4],
    );
    // Code, and text placed by its list.
    only_reported("MD027", ">      code\n\n> - a\n>   b\n>\n>   - c\n", &[]);
    only_reported("MD027", "> a\n>      - b\n", &[2]);
    let options = [("list_items", OptionValue::Bool(false))];
    assert_eq!(run("MD027", &options, ">  - a\n").0, []);

    only_reported("MD028", "> a\n\n> b\n\n- c\n\n> d\n>\n> > e\n", &[2]);
    only_reported("MD028", "> a\n\n<!-- -->\n\n> b\n", &[]);
}

#[test]
fn md029_numbers() {
    check("MD029", "1. a\n3. b\n3. c\n", &[2], "1. a\n2. b\n3. c\n");
    check("MD029", "0. a\n0. b\n", &[2], "0. a\n1. b\n");
    only_reported("MD029", "1. a\n1. b\n\nx\n\n0. a\n1. b\n2. c\n", &[]);
    // Another list each time: the sign, a quote, the depth.
    only_reported("MD029", "1. a\n1) b\n\n> 1. c\n\n> 1. d\n>    1. e\n", &[]);
    // An empty item in an item.
    only_reported("MD029", "1. a\n\n      2.\n   -\n2. b\n", &[3]);
    // What is shown would change: `1988.` to `1.`.
    only_reported("MD029", "1988. A great year\n1989. Next\n", &[1, 2]);
    // `10.` is wider: `b` would leave its item.
    let tens = "1. a\n".repeat(2).replacen('1', "8", 0);
    let list: String = (1..=9).map(|n| format!("{n}. a\n")).collect();
    only_reported(
        "MD029",
        &format!("{tens}\nx\n\n{list}9. a\n\n   b\n"),
        &[15],
    );
    check(
        "MD029",
        &format!("{list}9. a\n"),
        &[10],
        &format!("{list}10. a\n"),
    );
    let text = "1. a\n1. b\n";
    assert_eq!(run("MD029", &style("ordered"), text).1, "1. a\n2. b\n");
    assert_eq!(run("MD029", &style("one"), "1. a\n2. b\n").1, text);
    assert_eq!(
        run("MD029", &style("zero"), "0. a\n1. b\n").1,
        "0. a\n0. b\n"
    );
}

#[test]
fn md030_marker_spaces() {
    check(
        "MD030",
        "-  a\n-   b\n\nx\n\n1.  c\n",
        &[1, 2, 6],
        "- a\n- b\n\nx\n\n1. c\n",
    );
    // Other lines would have to move too, or would join the item.
    only_reported("MD030", "-   a\n    b\n", &[1]);
    only_reported("MD030", "-   a\n\n  b\n", &[1]);
    // Indented code; nothing.
    only_reported("MD030", "-      code\n-\n- x\n", &[]);
    let options = [("ul_single", 3), ("ul_multi", 2)].map(|(n, v)| (n, OptionValue::Int(v)));
    assert_eq!(
        run("MD030", &options, "- a\n\nx\n\n- a\n\n  b\n- c\n").0,
        [1, 5, 8]
    );
}

#[test]
fn one_style_of_rules_and_code() {
    only_reported("MD035", "- ***\n\nx\n\n* * *\n\n***\n", &[5]);
    assert_eq!(run("MD035", &style("---"), "a\n\n***\n\n---\n").0, [3]);
    let text = "```a\n```\n\n~~~a\n~~~\n\n    code\n\n- ```a\n  ```\n";
    only_reported("MD046", text, &[7]);
    only_reported("MD048", text, &[4]);
    assert_eq!(run("MD046", &style("indented"), text).0, [1, 4, 9]);
    assert_eq!(run("MD048", &style("tilde"), text).0, [1, 9]);
}

#[test]
fn md036_emphasis_as_heading() {
    let text = "**Bold**\n\n*It*\n\n*A sentence.*\n\n**a** b\n\n***both***\n\n- **c**\n\n> **q**\n\n<b>h</b>\n\n**two\nlines**\n\n**[a](b)**\n";
    only_reported("MD036", text, &[1, 3]);
}

#[test]
fn md038_md039_spaces_inside() {
    let text = "` a` `a ` ` a ` `  b  ` `` `a` `` ` `\n";
    check("MD038", text, &[1; 4], "`a` `a` ` a ` `b` `` `a` `` ` `\n");
    // The spaces keep the backticks apart.
    check("MD038", "``  `a  ``\n", &[1, 1], "`` `a ``\n");

    let text = "[ a](b) [a ](b) [ a ][r] ![ a](b) [ a] [a](b)\n\n[r]: b\n[a]: c\n";
    let fixed = "[a](b) [a](b) [a][r] ![ a](b) [a] [a](b)\n\n[r]: b\n[a]: c\n";
    check("MD039", text, &[1; 5], fixed);
    only_reported("MD039", "[a\\ ](b)\n", &[1]);
}

#[test]
fn md042_md045_empty_links_and_images() {
    let text = "[a]() [a](#) [a](<>) [![x](y)]() [](a.md) [a](b) ![x]()\n";
    only_reported("MD042", text, &[1; 4]);
    let text = "![](a.png) ![ ](b.png) ![a](b)\n\n<img src=\"x\">\n\nx <IMG alt=\"\"> <img aria-hidden=\"true\">\n<!-- <img> -->\n";
    only_reported("MD045", text, &[1, 3]);
}

#[test]
fn md049_md050_emphasis() {
    check("MD049", "*a* _b_ _**c**_\n", &[1, 1], "*a* *b* ***c***\n");
    check("MD049", "_a_ *b* c*d*e\n", &[1], "_a_ _b_ c*d*e\n");
    check("MD050", "**a** __b__\n", &[1], "**a** **b**\n");
    // At the end of a heading, before a tab.
    check("MD049", "## _b_ and *t*\t\n", &[1], "## _b_ and _t_\t\n");
    // The outer `*` would no longer close.
    only_reported("MD050", "__b__ and ***q***s\n", &[1]);
    // The `*` inside would close it.
    only_reported("MD049", "*a* _b*c_\n", &[1]);
    assert_eq!(run("MD049", &style("asterisk"), "_a_ *b*\n").1, "*a* *b*\n");
    assert_eq!(
        run("MD050", &style("underscore"), "**a** x**y**\n").1,
        "__a__ x**y**\n"
    );
}

/// A comment next to a heading, a list... is as good as a blank line.
#[test]
fn comments_are_blank() {
    let text = "a\n<!-- x -->\n# T\n<!-- y\nz -->\n- b\n<!-- c --> <!-- d -->\n";
    only_reported("MD022", text, &[]);
    only_reported("MD032", text, &[]);
    only_reported("MD036", "**a** <!-- x -->\n", &[1]);
    only_reported("MD036", "**a** <!-- x --> b\n", &[]);
}

/// Link definitions after a list are not in it; one given twice is no bare
/// URL.
#[test]
fn definitions() {
    let text = "- a\n\n[x]: https://x.io/a\n[x]: https://y.io/a\n";
    only_reported("MD032", text, &[]);
    only_reported("MD034", text, &[]);
    let note = "[^1]: https://x.io/a b\n";
    check("MD034", note, &[1], "[^1]: <https://x.io/a> b\n");
}

#[test]
fn md013_links() {
    let url = format!("https://x.io/{}", "a".repeat(90));
    let text = format!(
        "# T [a]({url}) b c\n\n- **[a b]({url})**\n\n[a]({url}) b c\n\n| a |\n|---|\n| b c [a]({url}) d |\n"
    );
    only_reported("MD013", &text, &[5]);
    // A space at the last place allowed is a place to cut.
    only_reported(
        "MD013",
        &format!("{} {}\n", "a".repeat(79), "b".repeat(9)),
        &[1],
    );
    only_reported(
        "MD013",
        &format!("{} {}\n", "a".repeat(78), "b".repeat(9)),
        &[],
    );
}

/// Nested deeper than the parser counts.
#[test]
fn very_deep_lists() {
    lint(&"- 1. ".repeat(400), &Config::default());
    let nested: String = (0..400)
        .map(|i| format!("{}-  a\n", "  ".repeat(i)))
        .collect();
    lint(&nested, &Config::default());
    lint(
        &format!("{} - a\n\n> - b\n", ">".repeat(400)),
        &Config::default(),
    );
}
