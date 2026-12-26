//! The rules on lists' places, links, tables, names; what is expected was
//! compared with markdownlint 0.42.

use super::style_tests::{check, only_reported, run, style};
use crate::{
    Config, OptionValue,
    OptionValue::{Bool, Int},
    lint,
};

fn list(items: &[&str]) -> OptionValue {
    OptionValue::List(items.iter().map(|s| s.to_string()).collect())
}

#[test]
fn md005_same_column() {
    only_reported("MD005", "- a\n - b\n- c\n", &[2]);
    check("MD005", "1. a\n 2. b\n", &[2], "1. a\n2. b\n");
    // What is in the item moves too.
    let fixed = "1. a\n2. b\n\n   c\n   - d\n3. e\n";
    check(
        "MD005",
        "1. a\n 2. b\n\n    c\n    - d\n3. e\n",
        &[2],
        fixed,
    );
    // Aligned on the end of the numbers.
    let text: String = (8..=11).map(|n| format!("{n:>2}. a\n")).collect();
    only_reported("MD005", &text, &[]);
}

#[test]
fn md007_bullet_indentation() {
    let fixed = "- a\n  - b\n    - c\n\n      d\n  - e\n- f\n";
    let text = "- a\n    - b\n        - c\n\n          d\n    - e\n- f\n";
    check("MD007", text, &[2, 3, 6], fixed);
    // Moved, the list would take the paragraph after it.
    only_reported("MD007", " * a\n\n   more\n\n  Text\n", &[1]);
    check(
        "MD007",
        "> - a\n>    - b\n>      c\n",
        &[2],
        "> - a\n>   - b\n>     c\n",
    );
    // Fixing one line fixes its list: alone, `c` would join `b`'s text.
    let config = Config::from_keys([("default", false), ("MD007", true)]);
    let one = lint(text, &config)[0].fix().unwrap();
    let (span, new) = one.compose(text).unwrap();
    assert_eq!(
        format!("{}{new}{}", &text[..span.start], &text[span.end..]),
        fixed
    );
    // The numbers decide; tabs count as one column (MD010 first).
    only_reported("MD007", "1. a\n   - b\n     - c\n", &[]);
    only_reported("MD007", "- a\n\t- b\n", &[2]);
    // `b` would leave its item, whose text is further right.
    only_reported("MD007", "-   a\n    - b\n", &[2]);
    // The paragraph would join the list.
    only_reported("MD007", " - a\n\n  b\n", &[1]);
    // In a footnote; a list after it.
    only_reported("MD007", "[^1]: n\n\n    - a\n\n- b\n", &[]);
    let options = [("indent", Int(4)), ("start_indented", Bool(true))];
    // (Four spaces would make it code.)
    assert_eq!(run("MD007", &options, "- a\n"), (vec![1], "- a\n".into()));
    let options = [("start_indented", Bool(true))];
    assert_eq!(run("MD007", &options, "- a\n").1, "  - a\n");
}

#[test]
fn md011_reversed_links() {
    let text = "(a)[b] `(a)[b]` (a)[b](c) \\(a)[b] (a)[^1]\n";
    check("MD011", text, &[1], &text.replacen("(a)[b]", "[a](b)", 1));
    // A link already.
    only_reported("MD011", "[x](a)[b]\n", &[1]);
    // Another `)[` in the url.
    check("MD011", "f(a)[g(b)[0]]\n", &[1], "f[a](g(b)[0)]\n");
}

#[test]
fn md014_commands() {
    let text = "```sh\n$ ls\n\n$ cd\n```\n\n    $ x\n";
    check("MD014", text, &[2, 4, 7], &text.replace("$ ", ""));
    only_reported("MD014", "```sh\n$ ls\na.txt\n```\n\n```\n```\n", &[]);
    check(
        "MD014",
        "> ```\n> $ q\n> ```\n",
        &[2],
        "> ```\n> q\n> ```\n",
    );
}

#[test]
fn md033_html() {
    let text = "a <br> <b>c</b> <!-- <i> --> `<i>`\n\n<p>\n<img>\n</p>\n\n| <i>a</i> |\n|---|\n";
    only_reported("MD033", text, &[1, 1, 3, 4, 7]);
    let options = [("allowed_elements", list(&["BR", "p", "img"]))];
    assert_eq!(run("MD033", &options, text).0, [1, 7]);
    let options = [("table_allowed_elements", list(&["i"]))];
    assert_eq!(run("MD033", &options, text).0, [1, 1, 3, 4]);
}

/// MD022 asks for more blank lines than MD012 lets: the fixes settle.
#[test]
fn md022_and_md012_settle() {
    let mut config = crate::Config::default();
    let two = OptionValue::Int(2);
    config.set_option("MD022", "lines_above", &two).unwrap();
    let fix = |text: &str, config: &crate::Config| {
        let tx = crate::fix_all(&crate::lint(text, config));
        match tx.compose(text) {
            Some((at, new)) => format!("{}{new}{}", &text[..at.start], &text[at.end..]),
            None => text.to_string(),
        }
    };
    let text = "# T\n\na\n\n## B\n";
    assert_eq!(fix(text, &config), text);
    assert_eq!(fix("# T\n\na\n## B\n", &config), text);
    config.set("MD012", false);
    assert_eq!(fix(text, &config), "# T\n\na\n\n\n## B\n");
}

/// Rules that look at the line of each mark: one pass, also on the last
/// line (nothing after it says where it ends).
#[test]
fn long_lines_are_linear() {
    let started = std::time::Instant::now();
    for unit in ["*a ", "$ *a ", "> ", "![](a) ", "[a](#b) ", "<b>x</b> "] {
        let line = unit.repeat(400_000 / unit.len());
        // (`> ` nested deep is slow to parse: much less of it.)
        let line = if unit == "> " { &line[..20_000] } else { &line };
        crate::lint(line, &crate::Config::default());
        crate::lint(&format!("{line}\n\nend\n"), &crate::Config::default());
    }
    assert!(started.elapsed().as_secs() < 10);
}

#[test]
fn md037_spaces_in_emphasis() {
    check(
        "MD037",
        "** a ** and *b * _ c_\n",
        &[1; 4],
        "**a** and *b* _c_\n",
    );
    // Reported by markdownlint too, but it may be a product.
    only_reported("MD037", "2 * 3 * 4\n", &[1, 1]);
    only_reported("MD037", "x ** 2 + y ** 2\n", &[1, 1]);
    check("MD037", "I ** mean ** it\n", &[1, 1], "I **mean** it\n");
    only_reported(
        "MD037",
        "* a\n* b\n\n`* a *` \\* a * $x * y * z$ a_b_ c\n",
        &[],
    );
    only_reported("MD037", "| * a | b * |\n|---|---|\n", &[]);
}

#[test]
fn md041_first_line() {
    for ok in [
        "# a\n",
        "a\n=\n",
        "<!-- c -->\n\n# a\n",
        "---\ntitle: x\n---\n\nb\n",
        "<h1 align=\"center\">a</h1>\n",
        "",
    ] {
        only_reported("MD041", ok, &[]);
    }
    only_reported("MD041", "\n## a\n", &[2]);
    only_reported("MD041", "a\n\n# b\n", &[1]);
    only_reported("MD041", "[a]: b\n\n# b\n", &[1]);
    only_reported("MD041", "- # a\n", &[1]);
    let options = [("allow_preamble", Bool(true)), ("level", Int(2))];
    assert_eq!(run("MD041", &options, "a\n\n## b\n").0, []);
    assert_eq!(run("MD041", &options, "a\n\n# b\n").0, [3]);
}

#[test]
fn md043_required_headings() {
    let text = "# T\n\n## a *b*\n\n## Usage ##\n\nEnd\n---\n";
    only_reported("MD043", text, &[]);
    let run = |wanted: &[&str]| run("MD043", &[("headings", list(wanted))], text).0;
    assert_eq!(run(&["# t", "## a *b*", "## Usage", "## End"]), []);
    assert_eq!(run(&["*", "## Usage", "+"]), []);
    assert_eq!(run(&["?", "+", "## End", "*"]), []);
    assert_eq!(run(&["# T", "## Usage"]), [3]);
    assert_eq!(run(&["# T", "*", "## More"]), [8]);
    let mut config = Config::default();
    let loops = list(&["^", "## a"]);
    assert!(config.set_option("MD043", "headings", &loops).is_err());
}

#[test]
fn md044_names() {
    let text = "github GITHUB GitHub githubs my_github_ [github](http://github.com/github) github.com\n\nhttps://github.com/x `github` <b title=\"github\">\n\n```github\ngithub\n```\n";
    let options = [("names", list(&["GitHub"]))];
    let (lines, fixed) = run("MD044", &options, text);
    assert_eq!(lines, [1, 1, 1, 1, 3, 3, 6]);
    assert!(fixed.starts_with(
        "GitHub GitHub GitHub githubs my_github_ [GitHub](http://github.com/github) GitHub.com\n"
    ));
    // Not in code nor HTML.
    assert!(fixed.ends_with(&text[text.find("https://").unwrap()..]));
    // The longest name first.
    let options = [("names", list(&["Rust", "rust-analyzer"]))];
    assert_eq!(run("MD044", &options, "rust-analyzer rust\n").0, [1]);
    only_reported("MD044", text, &[]);
}

#[test]
fn md052_md053_labels() {
    let text = "[a][b] [a][B] ![i][c] [d][] [e] [x][x] `[a][z]` [a][^1]\n\n[b]: u\n";
    only_reported("MD052", text, &[1, 1]);
    let options = [("shortcut_syntax", Bool(true))];
    assert_eq!(run("MD052", &options, text).0, [1, 1, 1]);
    // Inside a link that works.
    only_reported("MD052", "[![i][no]](u)\n", &[1]);

    check(
        "MD053",
        "[a] [t][b] ![c][]\n\n[a]: u\n[b]: u\n[c]: u\n[d]: u\n[A]: v\n\n[//]: # (x)\n",
        &[6, 7],
        "[a] [t][b] ![c][]\n\n[a]: u\n[b]: u\n[c]: u\n\n[//]: # (x)\n",
    );
    // A comment; what follows would become code; a footnote.
    only_reported("MD053", "[note]: # (x)\n", &[1]);
    only_reported("MD053", "[a]: u\n    b\n", &[1]);
    only_reported("MD053", "a[^1]\n\n[^1]: b\n\n[^2]: c\n", &[5]);
}

#[test]
fn md053_keeps_blocks_apart() {
    for text in [
        "- a\n\n[x]: u\n\n    code\n",
        "1. a\n\n[x]: u\n\n1. b\n",
        "1. a\n\n[x]: u\n[y]: v\n\n1. b\n",
        "[^1]\n\n[^1]: a\n\n[x]: u\n\n    code\n",
    ] {
        assert_eq!(run("MD053", &[], text).1, text);
    }
    check("MD053", "- a\n\n[x]: u\n\ntext\n", &[3], "- a\n\n\ntext\n");
}

#[test]
fn md054_md059_links() {
    let text = "<http://a.b> [t](u) [t][r] [r][] [r] ![r] [http://a.b](http://a.b)\n\n[r]: u\n";
    only_reported("MD054", text, &[]);
    for (option, found) in [
        ("autolink", 1),
        ("inline", 2),
        ("full", 1),
        ("collapsed", 1),
        ("shortcut", 2),
        ("url_inline", 1),
    ] {
        let lines = run("MD054", &[(option, Bool(false))], text).0;
        assert_eq!(lines.len(), found, "{option}");
    }
    let text = "[here](u) [**Click  here!**](u) [`here`](u) ![here](u) [here it is](u)\n";
    only_reported("MD059", text, &[1, 1]);
    let options = [("prohibited_texts", list(&["Here it is"]))];
    assert_eq!(run("MD059", &options, text).0, [1]);
}

#[test]
fn md055_md056_rows() {
    let text = "| a | b |\n|---|---|\n| c | d\ne | f |\n\n> a | b\n> --- | ---\n";
    only_reported("MD055", text, &[3, 4, 6, 6, 7, 7]);
    assert_eq!(run("MD055", &style("per_table"), text).0, [3, 4]);
    let text = "| a | b |\n|---|---|\n| c |\n| c | d | e |\n| c \\| d | e |\n";
    only_reported("MD056", text, &[3, 4]);
}

#[test]
fn md060_table_style() {
    // What "format table" writes is aligned.
    let text = "漢字|b\n-|-\nabcde|👍 é\n";
    let format = mdi_markdown::commands::format_table(text, 0..0).unwrap();
    let formatted = format.compose(text).unwrap().1 + "\n";
    assert_eq!(run("MD060", &style("aligned"), &formatted).0, []);
    // Any style, if it is the same all along; wide characters are 2 columns.
    only_reported("MD060", "| a  | b |\n|----|---|\n| 日 | b |\n", &[]);
    only_reported("MD060", "| a | b |\n| --- | --- |\n| long | b |\n", &[]);
    only_reported("MD060", "|a|b|\n|---|---|\n|long|b|\n", &[]);
    let text = "| a | b |\n| --- | --- |\n| long |  b |\n";
    check("MD060", text, &[3], &text.replace("  b", " b"));
    // Without its space, `\\ |` would be an escaped pipe.
    let escape = "|a|b|\n|---|---|\n|\\ |b |\n";
    let fixed = run("MD060", &style("tight"), escape).1;
    assert_eq!(fixed, escape.replace("b |", "b|"));
    let (lines, fixed) = run("MD060", &style("tight"), text);
    assert_eq!(lines.len(), 12);
    assert_eq!(fixed, "|a|b|\n|---|---|\n|long|b|\n");
    assert_eq!(run("MD060", &style("aligned"), text).0, [2, 2, 3, 3]);
    // Would become a list.
    let (_, fixed) = run("MD060", &style("compact"), "-|a|\n-|-|\n");
    assert!(fixed.starts_with("-| a"), "{fixed}");
}
