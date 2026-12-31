//! Folder tree. Lists the project lazily: a folder is read from disk only when
//! it is expanded, and rows are virtualized so huge folders stay cheap.

mod files;
mod naming;

use std::{
    collections::HashSet,
    ops::Range,
    path::{Path, PathBuf},
    time::Duration,
};

use futures::StreamExt as _;
use gpui_kit::assets::IconName;
use gpui_kit::component::{ActiveTheme as _, menu::ContextMenuExt as _};
use gpui_kit::*;
use mdi_core::{FileMoved, FolderWatcher, OpenMatch, Panel};
use shared::{FileKind, menu, trash::ToTrash};

pub const PANEL_ID: &str = "file_tree";

/// Folders never shown in the tree.
const IGNORED: &[&str] = &[".git", "target", "node_modules"];

/// Many files may change at once (a build, another git branch).
const SETTLE: Duration = Duration::from_millis(200);

#[derive(PartialEq)]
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
    /// Tells of the folders shown.
    watcher: Option<(FolderWatcher, Task<()>)>,
    /// The name being typed.
    naming: Option<naming::Naming>,
    scroll: UniformListScrollHandle,
    /// Another in the tests.
    #[doc(hidden)]
    pub to_trash: ToTrash,
}

impl EventEmitter<OpenMatch> for FileTreePanel {}
impl EventEmitter<FileMoved> for FileTreePanel {}

impl FileTreePanel {
    pub fn new(root: PathBuf, cx: &mut Context<Self>) -> Self {
        let mut this = Self {
            root,
            expanded: HashSet::new(),
            rows: Vec::new(),
            watcher: None,
            naming: None,
            scroll: UniformListScrollHandle::new(),
            to_trash: shared::trash::to_trash,
        };
        this.rebuild_rows();
        this.follow_changes(cx);
        this
    }

    /// Lists again the folders shown when another program adds, deletes or
    /// renames something in them.
    fn follow_changes(&mut self, cx: &mut Context<Self>) {
        let Some((watcher, mut changes)) = FolderWatcher::new(cx) else {
            return;
        };
        let task = cx.spawn(async move |this, cx| {
            while let Some(change) = changes.next().await {
                if !change.names {
                    continue;
                }
                cx.background_executor().timer(SETTLE).await;
                while changes.try_recv().is_ok() {}
                if Self::list_again(&this, cx).await.is_err() {
                    return;
                }
            }
        });
        self.watcher = Some((watcher, task));
        self.watch(cx);
    }

    fn watch(&self, cx: &App) {
        if let Some((watcher, _)) = &self.watcher {
            let mut folders = self.expanded.clone();
            folders.insert(self.root.clone());
            watcher.watch(folders, cx);
        }
    }

    async fn list_again(this: &WeakEntity<Self>, cx: &mut AsyncApp) -> Result<()> {
        loop {
            let (root, expanded) =
                this.read_with(cx, |this, _| (this.root.clone(), this.expanded.clone()))?;
            let read = cx.background_spawn(async move {
                let mut rows = Vec::new();
                push_children(&root, 0, &expanded, &mut rows);
                (rows, expanded)
            });
            let (rows, expanded) = read.await;
            let done = this.update(cx, |this, cx| {
                // A folder was opened or closed meanwhile.
                if this.expanded != expanded {
                    return false;
                }
                if this.rows != rows {
                    this.rows = rows;
                    cx.notify();
                }
                // A folder may be back: watched again.
                this.watch(cx);
                true
            })?;
            if done {
                return Ok(());
            }
        }
    }

    fn rebuild_rows(&mut self) {
        let mut rows = Vec::new();
        push_children(&self.root, 0, &self.expanded, &mut rows);
        self.rows = rows;
    }

    /// The names listed, for the UI tests.
    #[doc(hidden)]
    pub fn names(&self) -> Vec<SharedString> {
        self.rows.iter().map(|row| row.name.clone()).collect()
    }

    fn click_row(&mut self, ix: usize, cx: &mut Context<Self>) {
        let Some(row) = self.rows.get(ix) else { return };
        if row.is_dir {
            let path = row.path.clone();
            if !self.expanded.remove(&path) {
                self.expanded.insert(path);
            }
            self.rebuild_rows();
            self.watch(cx);
            cx.notify();
        } else {
            cx.emit(OpenMatch {
                path: row.path.clone(),
                place: None,
            });
        }
    }

    fn render_rows(&mut self, range: Range<usize>, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let muted = cx.theme().muted_foreground;
        let naming = self.naming_at();
        let this = cx.weak_entity();
        range
            .filter_map(|ix| {
                let ix = match naming {
                    Some((at, _)) if at == ix => return self.render_naming(cx),
                    Some((at, true)) if at < ix => ix - 1,
                    _ => ix,
                };
                let row = self.rows.get(ix)?;
                let marker = match (row.is_dir, self.expanded.contains(&row.path)) {
                    (true, true) => "▾ ",
                    (true, false) => "▸ ",
                    (false, _) => "  ",
                };
                let color = if row.is_dir {
                    shared::ui::folder_color(cx)
                } else {
                    shared::ui::file_color(FileKind::from_path(&row.path), cx)
                };
                let (path, root, is_dir) = (row.path.clone(), self.root.clone(), row.is_dir);
                let this = this.clone();
                Some(
                    shared::ui::list_row(ix, cx)
                        .text_color(color)
                        .pl(px(8. + row.depth as f32 * 12.))
                        .child(div().text_color(muted).child(marker))
                        .child(row.name.clone())
                        .on_click(cx.listener(move |this, _, _, cx| this.click_row(ix, cx)))
                        .debug_selector(|| format!("tree-{}", row.name))
                        .context_menu(move |popup, _, _| {
                            let folder = match is_dir {
                                true => &path,
                                false => path.parent().unwrap_or(&root),
                            };
                            let popup = Self::new_items(&this, popup, folder).separator();
                            let popup = menu::copy_path(popup, &path, Some(&root)).separator();
                            let popup = popup.item(menu::reveal_item(&path));
                            let popup = match is_dir {
                                true => popup,
                                false => {
                                    let path = path.clone();
                                    popup.item(menu::item("Open in Default App", move |_, cx| {
                                        shared::process::open_with_system(&path, cx)
                                    }))
                                }
                            };
                            Self::change_items(&this, popup.separator(), &path)
                        })
                        .into_any_element(),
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
        let added = matches!(self.naming_at(), Some((_, true)));
        let count = self.rows.len() + usize::from(added);
        let content = match count {
            0 => shared::ui::placeholder("Empty folder", cx).into_any_element(),
            _ => uniform_list(
                "file-tree-rows",
                count,
                cx.processor(|this, range: Range<usize>, _window, cx| this.render_rows(range, cx)),
            )
            .track_scroll(&self.scroll)
            .size_full()
            .into_any_element(),
        };
        let (this, root) = (cx.weak_entity(), self.root.clone());
        // Below the rows, which have menus of their own.
        div()
            .id("file-tree")
            .size_full()
            .py_1()
            .child(content)
            .context_menu(move |popup, _, _| {
                let popup = Self::new_items(&this, popup, &root).separator();
                popup.item(menu::reveal_item(&root))
            })
    }
}
