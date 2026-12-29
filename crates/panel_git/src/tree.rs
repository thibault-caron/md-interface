//! The rows of a list of files shown as a tree.

use std::ops::Range;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Node {
    Folder {
        /// From the top, with a `/` at the end.
        path: String,
        /// `a/b` for a folder `a` with only `b` in it.
        name: String,
        depth: usize,
        open: bool,
    },
    /// By index in the list.
    File { ix: usize, depth: usize },
}

/// The tree of `paths`, which are sorted: folders first, then files.
pub fn tree(paths: &[&str], closed: impl Fn(&str) -> bool) -> Vec<Node> {
    let mut rows = Vec::new();
    push(paths, 0..paths.len(), 0, 0, &closed, &mut rows);
    rows
}

/// The rows of `range`, all in the folder that is the first `skip` bytes of
/// their paths.
fn push(
    paths: &[&str],
    range: Range<usize>,
    skip: usize,
    depth: usize,
    closed: &impl Fn(&str) -> bool,
    rows: &mut Vec<Node>,
) {
    let mut files = Vec::new();
    let mut ix = range.start;
    while ix < range.end {
        let path = paths[ix];
        let Some(mut end) = folder_end(path, skip) else {
            files.push(Node::File { ix, depth });
            ix += 1;
            continue;
        };
        // Sorted: what is in the folder is together.
        let inside = |path: &&&str| path.starts_with(&paths[ix][..end]);
        let count = paths[ix..range.end].iter().take_while(inside).count();
        let last = paths[ix + count - 1];
        while let Some(deeper) = folder_end(path, end)
            && last.starts_with(&path[..deeper])
        {
            end = deeper;
        }
        let folder = &path[..end];
        let open = !closed(folder);
        rows.push(Node::Folder {
            path: folder.into(),
            name: path[skip..end - 1].into(),
            depth,
            open,
        });
        if open {
            push(paths, ix..ix + count, end, depth + 1, closed, rows);
        }
        ix += count;
    }
    rows.append(&mut files);
}

/// Where the next folder of `path` ends, after its first `skip` bytes. Not
/// a path that is itself a folder (a repository inside this one).
fn folder_end(path: &str, skip: usize) -> Option<usize> {
    let end = skip + path[skip..].find('/')? + 1;
    (end < path.len()).then_some(end)
}

#[cfg(test)]
mod tests {
    use super::{Node, tree};

    fn show(paths: &[&str], closed: &str) -> Vec<String> {
        let rows = tree(paths, |folder| folder == closed).into_iter();
        rows.map(|row| match row {
            Node::Folder {
                name, depth, open, ..
            } => format!(
                "{}{}{name}",
                " ".repeat(depth),
                if open { "-" } else { "+" }
            ),
            Node::File { ix, depth } => format!("{}{}", " ".repeat(depth), paths[ix]),
        })
        .collect()
    }

    #[test]
    fn folders_first_and_chains_joined() {
        let paths = [
            "a.md",
            "b/c/d.md",
            "b/c/e/f.md",
            "g/h.md",
            "g/i/j.md",
            "other/",
        ];
        assert_eq!(
            show(&paths, "g/i/"),
            [
                "-b/c",
                " -e",
                "  b/c/e/f.md",
                " b/c/d.md",
                "-g",
                " +i",
                " g/h.md",
                "a.md",
                "other/"
            ]
        );
        assert_eq!(show(&["é/a", "é/b", "éa/c"], "é/"), ["+é", "-éa", " éa/c"]);
        assert!(show(&[], "").is_empty());
    }
}
