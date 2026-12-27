use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, AtomicUsize, Ordering},
};

use crate::{MAX_FILES, MAX_LINES, Query, Results, search};

/// A temp folder with these files, removed on drop.
struct Folder(PathBuf);

impl Folder {
    fn new(files: &[(&str, &str)]) -> Self {
        static N: AtomicUsize = AtomicUsize::new(0);
        let n = N.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!("mdi-search-{}-{n}", std::process::id()));
        for (path, text) in files {
            let path = root.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        Self(root)
    }

    fn search(&self, query: &str) -> Results {
        self.search_with(query, &HashMap::new())
    }

    fn search_with(&self, query: &str, open: &HashMap<PathBuf, String>) -> Results {
        search(&self.0, &Query::parse(query), open, &AtomicBool::new(false))
    }

    /// The files found, best first.
    fn names(&self, query: &str) -> Vec<String> {
        let name = |path: &Path| {
            let path = path.strip_prefix(&self.0).unwrap();
            path.to_string_lossy().replace('\\', "/")
        };
        let results = self.search(query);
        results.files.iter().map(|f| name(&f.path)).collect()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn ranks_names_then_headings_then_text() {
    let folder = Folder::new(&[
        ("a.md", "some budget here\nbudget\nbudget"),
        ("b.mkd", "# The budget\n"),
        ("budget.md", "nothing"),
        ("c.txt", "# budget"),
    ]);
    assert_eq!(
        folder.names("budget"),
        ["budget.md", "b.mkd", "a.md", "c.txt"]
    );
}

#[test]
fn needs_every_word_in_the_text_or_the_path() {
    let folder = Folder::new(&[
        ("travel/rome.md", "the hotel"),
        ("x.md", "hotel in\nRome"),
        ("y.md", "hotel"),
        ("z.md", "a hotel in Rome, closed"),
    ]);
    // Rome in the name wins, then both words on one line.
    assert_eq!(
        folder.names("rome hotel"),
        ["travel/rome.md", "z.md", "x.md"]
    );
    assert_eq!(
        folder.names("rome hotel -closed"),
        ["travel/rome.md", "x.md"]
    );
    assert_eq!(folder.names("\"hotel in rome\""), ["z.md"]);
    assert_eq!(folder.names("hotel path:travel"), ["travel/rome.md"]);
    assert_eq!(folder.names("hotel -path:.md"), [""; 0]);
}

#[test]
fn shows_the_lines_with_the_most_words() {
    let folder = Folder::new(&[("a.md", "the cat\r\n\r\n  the dog and the cat\r\nthe end")]);
    let results = folder.search("the dog");
    let file = &results.files[0];
    assert_eq!((file.lines.len(), file.line_count), (1, 1));
    let line = &file.lines[0];
    assert_eq!((line.line, line.range.clone()), (2, 2..5));
    assert_eq!(line.excerpt, "the dog and the cat");
    assert_eq!(line.highlights, [0..3, 4..7, 12..15]);
}

#[test]
fn cuts_long_lines_around_the_match() {
    let text = format!("{}needle{}", "é ".repeat(500), " é".repeat(500));
    let folder = Folder::new(&[("a.md", &text)]);
    let line = folder.search("needle").files.remove(0).lines.remove(0);
    assert_eq!(line.range, 1500..1506);
    assert!(line.excerpt.starts_with('…') && line.excerpt.len() < 260);
    assert_eq!(&line.excerpt[line.highlights[0].clone()], "needle");
}

#[test]
fn overlapping_words_are_one_highlight() {
    let folder = Folder::new(&[("a.md", "a testing b")]);
    let line = folder.search("test sting").files.remove(0).lines.remove(0);
    assert_eq!(line.highlights, vec![2..9; 1]);
}

#[test]
fn skips_ignored_hidden_and_binary_files() {
    let folder = Folder::new(&[
        (".gitignore", "secret.md\n"),
        ("secret.md", "word"),
        (".hidden/a.md", "word"),
        ("node_modules/a.md", "word"),
        ("image.png", "word\0"),
        ("sub/ok.md", "word"),
    ]);
    assert_eq!(folder.names("word"), ["sub/ok.md"]);
}

/// `.gitignore` above the folder: only in the same repository.
#[test]
fn ignore_files_above_the_folder() {
    let home = Folder::new(&[(".gitignore", "*\n"), ("notes/a.md", "word")]);
    let found = || {
        let (query, none) = (Query::parse("word"), HashMap::new());
        search(
            &home.0.join("notes"),
            &query,
            &none,
            &AtomicBool::new(false),
        )
        .file_count
    };
    assert_eq!(found(), 1);
    std::fs::create_dir(home.0.join(".git")).unwrap();
    assert_eq!(found(), 0);
}

/// Past the matches read of a common word, a line with all the words.
#[test]
fn finds_the_best_line_in_a_long_file() {
    let text = "the x\n".repeat(10_001) + "the budget of the year\nthe end\n";
    let folder = Folder::new(&[("a.md", &text)]);
    for query in ["the budget", "budget the"] {
        let file = folder.search(query).files.remove(0);
        assert_eq!((file.line_count, file.lines[0].line), (1, 10_001));
        assert_eq!(file.lines[0].highlights, [0..3, 4..10, 14..17]);
    }
}

#[test]
fn open_text_replaces_the_file() {
    let folder = Folder::new(&[("a.md", "old"), ("b.md", "old")]);
    let open = HashMap::from([(folder.0.join("a.md"), "new".to_string())]);
    assert_eq!(folder.search_with("old", &open).file_count, 1);
    assert_eq!(folder.search_with("new", &open).file_count, 1);
}

#[test]
fn keeps_the_best_and_counts_the_rest() {
    let names: Vec<String> = (0..1000).map(|i| format!("{i}.md")).collect();
    let text = "word\n".repeat(50);
    let mut files: Vec<(&str, &str)> = names.iter().map(|n| (n.as_str(), text.as_str())).collect();
    files.push(("word.md", ""));
    let folder = Folder::new(&files);
    let results = folder.search("word");
    assert_eq!((results.files.len(), results.file_count), (MAX_FILES, 1001));
    assert!(results.files[0].path.ends_with("word.md"));
    let second = &results.files[1];
    assert_eq!((second.lines.len(), second.line_count), (MAX_LINES, 50));
}

#[test]
fn stops_when_cancelled() {
    let folder = Folder::new(&[("a.md", "word")]);
    let query = Query::parse("word");
    let results = search(&folder.0, &query, &HashMap::new(), &AtomicBool::new(true));
    assert_eq!(results.file_count, 0);
}

/// Usable without a window (docs/architecture.md).
#[test]
fn only_ui_free_dependencies() {
    let manifest = include_str!("../Cargo.toml");
    let deps = manifest
        .split("[dependencies]")
        .nth(1)
        .and_then(|rest| rest.split("\n[").next())
        .unwrap();
    for line in deps.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let name = line.split(['.', ' ', '=']).next().unwrap();
        assert!(
            ["ignore", "memchr", "regex"].contains(&name),
            "`{name}`: mdi_search must stay free of UI crates"
        );
    }
}
