//! Folder tree. Lists the project lazily: a folder is read from disk only when
//! it is expanded, and rows are virtualized so huge folders stay cheap.

use std::{
    collections::HashSet,
    ops::Range,
    path::{Path, PathBuf},
};

use gpui_kit::assets::IconName;
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::*;
use mdi_core::{OpenFile, Panel};

pub const PANEL_ID: &str = "file_tree";

/// Folders never shown in the tree.
const IGNORED: &[&str] = &[".git", "target", "node_modules"];

struct Row {
    path: PathBuf,
    name: SharedString,
    depth: usize,
    is_dir: bool,
}

pub struct FileTreePanel {
    root: PathBuf,
    expanded: HashSet<PathBuf>,
    rows: Vec<Row>,
}

impl EventEmitter<OpenFile> for FileTreePanel {}

impl FileTreePanel {
    pub fn new(root: PathBuf) -> Self {
        let mut this = Self {
            root,
            expanded: HashSet::new(),
            rows: Vec::new(),
        };
        this.rebuild_rows();
        this
    }

    fn rebuild_rows(&mut self) {
        let mut rows = Vec::new();
        push_children(&self.root, 0, &self.expanded, &mut rows);
        self.rows = rows;
    }

    fn click_row(&mut self, ix: usize, cx: &mut Context<Self>) {
        let Some(row) = self.rows.get(ix) else { return };
        if row.is_dir {
            let path = row.path.clone();
            if !self.expanded.remove(&path) {
                self.expanded.insert(path);
            }
            self.rebuild_rows();
            cx.notify();
        } else {
            cx.emit(OpenFile(row.path.clone()));
        }
    }

    fn render_rows(&mut self, range: Range<usize>, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        let theme = cx.theme();
        let (hover, muted) = (theme.accent, theme.muted_foreground);
        range
            .filter_map(|ix| {
                let row = self.rows.get(ix)?;
                let marker = match (row.is_dir, self.expanded.contains(&row.path)) {
                    (true, true) => "▾ ",
                    (true, false) => "▸ ",
                    (false, _) => "  ",
                };
                Some(
                    div()
                        .id(ix)
                        .flex()
                        .w_full()
                        .h(px(22.))
                        .items_center()
                        .pl(px(8. + row.depth as f32 * 12.))
                        .text_sm()
                        .cursor_pointer()
                        .hover(move |s| s.bg(hover))
                        .child(div().text_color(muted).child(marker))
                        .child(row.name.clone())
                        .on_click(cx.listener(move |this, _, _, cx| this.click_row(ix, cx))),
                )
            })
            .collect()
    }
}

/// Appends `dir`'s children (dirs first, then files, alphabetically), and
/// recurses into expanded folders.
fn push_children(dir: &Path, depth: usize, expanded: &HashSet<PathBuf>, rows: &mut Vec<Row>) {
    let Ok(read) = std::fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<(bool, String, PathBuf)> = read
        .filter_map(Result::ok)
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let is_dir = e.file_type().ok()?.is_dir();
            (!(is_dir && IGNORED.contains(&name.as_str()))).then(|| (is_dir, name, e.path()))
        })
        .collect();
    entries.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then_with(|| a.1.to_lowercase().cmp(&b.1.to_lowercase()))
    });

    for (is_dir, name, path) in entries {
        let open = is_dir && expanded.contains(&path);
        rows.push(Row {
            path: path.clone(),
            name: name.into(),
            depth,
            is_dir,
        });
        if open {
            push_children(&path, depth + 1, expanded, rows);
        }
    }
}

impl Panel for FileTreePanel {
    fn panel_id(&self) -> &'static str {
        PANEL_ID
    }
    fn title(&self) -> SharedString {
        "Files".into()
    }
    fn icon(&self) -> IconName {
        IconName::FolderTree
    }
    fn toggle_action(&self) -> Box<dyn Action> {
        Box::new(mdi_core::actions::ToggleFileTree)
    }
}

impl Render for FileTreePanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.rows.is_empty() {
            return div()
                .size_full()
                .child(shared::ui::placeholder("Empty folder", cx));
        }
        div().size_full().py_1().child(
            uniform_list(
                "file-tree-rows",
                self.rows.len(),
                cx.processor(|this, range: Range<usize>, _window, cx| this.render_rows(range, cx)),
            )
            .size_full(),
        )
    }
}
