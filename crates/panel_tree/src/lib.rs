//! Folder tree. Lists the project lazily: a folder is read from disk only when
//! it is expanded. gpui-kit's `Tree` draws the rows, moves and selects.

mod files;
mod naming;

use std::{
    collections::HashSet,
    iter::Peekable,
    path::{Path, PathBuf},
    time::Duration,
};

use futures::StreamExt as _;
use gpui_kit::assets::IconName;
use gpui_kit::component::{
    ActiveTheme as _,
    list::ListItem,
    menu::{ContextMenuExt as _, PopupMenu},
    tree::{TreeEntry, TreeEvent, TreeItem, TreeState, tree},
};
use gpui_kit::*;
use mdi_core::{FileMoved, FolderWatcher, OpenMatch, Panel};
use shared::{FileKind, menu, trash::ToTrash};

pub const PANEL_ID: &str = "file_tree";

/// Where the panel's keys are bound: the list has the keyboard.
pub const KEY_CONTEXT: &str = "FileTree > Tree";

actions!(
    file_tree,
    [
        /// Opens the files selected, or opens and closes a folder.
        Open,
        Rename,
        Trash,
        /// Back to the text. Handled by the app.
        Dismiss,
    ]
);

/// More files than this are opened only after a question.
const MANY: usize = 10;

/// The id of the row for a new name.
const NEW: &str = "new";

/// Folders never shown in the tree.
const IGNORED: &[&str] = &[".git", "target", "node_modules"];

/// Many files may change at once (a build, another git branch).
const SETTLE: Duration = Duration::from_millis(200);

#[derive(PartialEq)]
struct Row {
    /// Its path as text, for the kit's tree.
    id: SharedString,
    path: PathBuf,
    name: SharedString,
    depth: usize,
    is_dir: bool,
}

pub struct FileTreePanel {
    root: PathBuf,
    expanded: HashSet<PathBuf>,
    /// The rows shown, as in `state`, but for the one of a new name.
    rows: Vec<Row>,
    /// The kit's side: the same rows, what is selected, the scroll.
    state: Entity<TreeState>,
    /// To be selected once listed.
    wanted: Option<PathBuf>,
    /// Tells of the folders shown.
    watcher: Option<(FolderWatcher, Task<()>)>,
    /// The name being typed.
    naming: Option<naming::Naming>,
    /// Another in the tests.
    #[doc(hidden)]
    pub to_trash: ToTrash,
}

impl EventEmitter<OpenMatch> for FileTreePanel {}
impl EventEmitter<FileMoved> for FileTreePanel {}

impl FileTreePanel {
    pub fn new(root: PathBuf, cx: &mut Context<Self>) -> Self {
        let state = cx.new(|cx| TreeState::new(cx).multiple(true));
        cx.subscribe(&state, |this, _, event, cx| this.folder_clicked(event, cx))
            .detach();
        let mut this = Self {
            root,
            expanded: HashSet::new(),
            rows: Vec::new(),
            state,
            wanted: None,
            watcher: None,
            naming: None,
            to_trash: shared::trash::to_trash,
        };
        this.rebuild_rows(cx);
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
                if this.rows != rows || this.wanted.is_some() {
                    this.rows = rows;
                    this.show_rows(cx);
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

    fn rebuild_rows(&mut self, cx: &mut Context<Self>) {
        let mut rows = Vec::new();
        push_children(&self.root, 0, &self.expanded, &mut rows);
        self.rows = rows;
        self.show_rows(cx);
    }

    /// Gives `rows` to the kit's tree, which forgets what was selected.
    fn show_rows(&mut self, cx: &mut Context<Self>) {
        let mut items: Vec<_> = (self.rows.iter())
            .map(|row| {
                let item = TreeItem::new(row.id.clone(), row.name.clone());
                let open = row.is_dir && self.expanded.contains(&row.path);
                (row.depth, item.folder(row.is_dir).expanded(open))
            })
            .collect();
        if let Some((at, depth)) = self.new_name_at() {
            // Disabled: no row to select or to click.
            items.insert(at, (depth, TreeItem::new(NEW, "").disabled(true)));
        }
        let items = nest(&mut items.into_iter().peekable(), 0);
        let wanted = self.wanted.take().map(|path| vec![id_of(&path)]);
        self.state.update(cx, |state, cx| {
            let selected = wanted.unwrap_or_else(|| selected_ids(state));
            state.set_items(items, cx);
            let places = selected.iter().filter_map(|id| state.index_of(id));
            let places: Vec<_> = places.collect();
            state.set_selected_indices(places, cx);
        });
        cx.notify();
    }

    /// A folder was opened or closed in the tree.
    fn folder_clicked(&mut self, event: &TreeEvent, cx: &mut Context<Self>) {
        let (TreeEvent::Expanded(id) | TreeEvent::Collapsed(id)) = event;
        let Some(path) = self.path(id) else { return };
        if matches!(event, TreeEvent::Expanded(_)) {
            self.expanded.insert(path);
            self.rebuild_rows(cx);
        } else {
            // Already so in the tree.
            self.expanded.remove(&path);
            (self.rows).retain(|row| row.path == path || !row.path.starts_with(&path));
        }
        self.watch(cx);
    }

    fn path(&self, id: &SharedString) -> Option<PathBuf> {
        let row = self.rows.iter().find(|row| row.id == *id)?;
        Some(row.path.clone())
    }

    /// The rows selected, in the order shown.
    fn selected(&self, cx: &App) -> Vec<&Row> {
        let state = self.state.read(cx);
        let ids: HashSet<_> = (state.selected_indices().into_iter())
            .filter_map(|ix| Some(&state.entry(ix)?.item().id))
            .collect();
        self.rows.iter().filter(|r| ids.contains(&r.id)).collect()
    }

    /// The names selected, for the UI tests.
    #[doc(hidden)]
    pub fn selected_names(&self, cx: &App) -> Vec<SharedString> {
        let rows = self.selected(cx).into_iter();
        rows.map(|row| row.name.clone()).collect()
    }

    /// What a menu on the row `id` is about: all that is selected if it is
    /// too, or only it.
    fn meant(&self, id: &SharedString, cx: &App) -> Vec<PathBuf> {
        let selected = self.selected(cx);
        match selected.iter().any(|row| row.id == *id) {
            true => selected.iter().map(|row| row.path.clone()).collect(),
            false => self.path(id).into_iter().collect(),
        }
    }

    /// The names listed, for the UI tests.
    #[doc(hidden)]
    pub fn names(&self) -> Vec<SharedString> {
        self.rows.iter().map(|row| row.name.clone()).collect()
    }

    /// `Enter`: a folder alone opens or closes, else the files open.
    fn open_selected(&mut self, _: &Open, window: &mut Window, cx: &mut Context<Self>) {
        if self.naming.is_some() {
            return;
        }
        match self.selected(cx)[..] {
            [row] if row.is_dir => {
                window.dispatch_action(Box::new(base::actions::Confirm { secondary: false }), cx)
            }
            ref rows => {
                let paths = rows.iter().map(|row| row.path.clone()).collect();
                self.open_files(paths, window, cx)
            }
        }
    }

    /// Whether `path` is a folder listed.
    fn is_dir(&self, path: &Path) -> bool {
        self.rows.iter().any(|r| r.is_dir && r.path == path)
    }

    /// Opens the files of `paths`: of several, those that can be.
    fn open_files(&mut self, paths: Vec<PathBuf>, window: &mut Window, cx: &mut Context<Self>) {
        let one = paths.len() == 1;
        let files: Vec<_> = (paths.into_iter())
            .filter(|path| !self.is_dir(path))
            .filter(|path| one || FileKind::from_path(path) != FileKind::Binary)
            .collect();
        let open = |files: Vec<PathBuf>, cx: &mut Context<Self>| {
            for path in files {
                cx.emit(OpenMatch { path, place: None });
            }
        };
        if files.len() <= MANY {
            return open(files, cx);
        }
        if window.has_active_prompt() {
            return;
        }
        let message = format!("Open {} files?", files.len());
        let answer = window.prompt(PromptLevel::Info, &message, None, &["Open", "Cancel"], cx);
        cx.spawn(async move |this, cx| {
            if answer.await == Ok(0) {
                this.update(cx, |_, cx| open(files, cx)).ok();
            }
        })
        .detach();
    }

    /// The content of a row. The kit's tree selects it, and opens a folder.
    fn render_row(this: &WeakEntity<Self>, ix: usize, entry: &TreeEntry, cx: &mut App) -> ListItem {
        let id = &entry.item().id;
        let row = ListItem::new(ix).h(rems(1.375)).p_0().text_sm();
        let field = this.update(cx, |this, cx| this.render_naming(id, cx));
        if let Ok(Some(field)) = field {
            return row.child(field);
        }
        let name = entry.item().label.clone();
        let (marker, color) = match (entry.is_folder(), entry.is_expanded()) {
            (true, true) => ("▾ ", shared::ui::folder_color(cx)),
            (true, false) => ("▸ ", shared::ui::folder_color(cx)),
            (false, _) => {
                let kind = FileKind::from_path(Path::new(name.as_ref()));
                ("  ", shared::ui::file_color(kind, cx))
            }
        };
        let content = div()
            .flex()
            .pl(px(indent(entry.depth())))
            .text_color(color)
            .child(div().text_color(cx.theme().muted_foreground).child(marker))
            .child(name.clone());
        let (this, id, is_file) = (this.clone(), id.clone(), !entry.is_folder());
        row.child(content)
            .cursor_pointer()
            .debug_selector(move || format!("tree-{name}"))
            .on_click(move |event, window, cx| {
                // With these, a click only selects.
                let keys = event.modifiers();
                if is_file && !keys.shift && !keys.secondary(cx) {
                    this.update(cx, |this, cx| {
                        let path = this.path(&id).into_iter().collect();
                        this.open_files(path, window, cx)
                    })
                    .ok();
                }
            })
    }

    fn row_menu(
        this: &WeakEntity<Self>,
        id: &SharedString,
        popup: PopupMenu,
        cx: &App,
    ) -> PopupMenu {
        let Some(tree) = this.upgrade() else {
            return popup;
        };
        let tree = tree.read(cx);
        let paths = tree.meant(id, cx);
        let [path] = &paths[..] else {
            return Self::many_items(this, popup, paths);
        };
        let is_dir = tree.is_dir(path);
        let folder = match is_dir {
            true => path,
            false => path.parent().unwrap_or(&tree.root),
        };
        let popup = Self::new_items(this, popup, folder).separator();
        let popup = menu::copy_path(popup, path, Some(&tree.root)).separator();
        let popup = popup.item(menu::reveal_item(path));
        let popup = match is_dir {
            true => popup,
            false => {
                let path = path.clone();
                popup.item(menu::item("Open in Default App", move |_, cx| {
                    shared::process::open_with_system(&path, cx)
                }))
            }
        };
        Self::change_items(this, popup.separator(), path)
    }
}

/// How far from the left a row of this depth starts.
fn indent(depth: usize) -> f32 {
    8. + depth as f32 * 12.
}

/// `path` as text. One that is no Unicode is escaped, so that two differ.
fn id_of(path: &Path) -> SharedString {
    match path.to_str() {
        Some(text) => text.to_owned().into(),
        None => format!("{path:?}").into(),
    }
}

/// What is selected, for [`TreeState::set_selected_indices`]: `Shift` goes on
/// from the first, the arrows from the last.
fn selected_ids(state: &TreeState) -> Vec<SharedString> {
    let mut places = state.selected_indices();
    if let Some(lead) = state.selected_index() {
        if places.first() == Some(&lead) {
            places.reverse();
        } else {
            places.retain(|ix| *ix != lead);
            places.push(lead);
        }
    }
    let entries = places.into_iter().filter_map(|ix| state.entry(ix));
    entries.map(|entry| entry.item().id.clone()).collect()
}

/// Puts each row (with its depth) in its folder.
fn nest(
    rows: &mut Peekable<impl Iterator<Item = (usize, TreeItem)>>,
    depth: usize,
) -> Vec<TreeItem> {
    let mut items = Vec::new();
    while let Some((_, item)) = rows.next_if(|(at, _)| *at == depth) {
        items.push(item.children(nest(rows, depth + 1)));
    }
    items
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
            id: id_of(&path),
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
    fn keyboard_focus(&self, cx: &App) -> Option<FocusHandle> {
        // An empty folder shows no list.
        (!self.rows.is_empty()).then(|| self.state.focus_handle(cx))
    }
    fn has_keyboard(&self, window: &Window, cx: &App) -> bool {
        self.state.focus_handle(cx).contains_focused(window, cx)
    }
}

impl Render for FileTreePanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.weak_entity();
        let content = match self.rows.is_empty() && self.naming.is_none() {
            true => shared::ui::placeholder("Empty folder", cx).into_any_element(),
            false => {
                let menu_of = this.clone();
                tree(&self.state, move |ix, entry, _, _, cx| {
                    Self::render_row(&this, ix, entry, cx)
                })
                .context_menu(move |_, entry, popup, _, cx| {
                    Self::row_menu(&menu_of, &entry.item().id, popup, cx)
                })
                .into_any_element()
            }
        };
        let (this, root) = (cx.weak_entity(), self.root.clone());
        // Below the rows, which have menus of their own.
        div()
            .id("file-tree")
            .key_context("FileTree")
            .size_full()
            .py_1()
            // A right click leaves the keyboard where it is.
            .capture_any_mouse_down(|event, window, _| {
                if event.button == MouseButton::Right {
                    window.prevent_default();
                }
            })
            .on_action(cx.listener(Self::open_selected))
            .on_action(cx.listener(|this, _: &Rename, window, cx| this.rename(window, cx)))
            .on_action(cx.listener(|this, _: &Trash, window, cx| {
                let paths = this.selected(cx).iter().map(|r| r.path.clone()).collect();
                this.trash(paths, window, cx)
            }))
            .child(content)
            .context_menu(move |popup, _, _| {
                let popup = Self::new_items(&this, popup, &root).separator();
                popup.item(menu::reveal_item(&root))
            })
    }
}
