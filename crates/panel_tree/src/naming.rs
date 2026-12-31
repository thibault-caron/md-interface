//! The field in the tree that takes a name: of a new file or folder, or
//! another for one there. And what its menu does: rename, move to the trash.

use gpui_kit::component::{
    Sizable as _, WindowExt as _,
    input::{Escape, Input, InputEvent, InputState},
    notification::Notification,
};
use mdi_core::FileMoved;

use super::*;

/// The name a new file starts with, its first part selected.
const NEW_FILE: &str = "untitled.md";

#[derive(Clone, PartialEq)]
enum What {
    File,
    Folder,
    /// Another name for this one.
    Of(PathBuf),
}

pub(crate) struct Naming {
    what: What,
    /// Where it goes.
    folder: PathBuf,
    input: Entity<InputState>,
    /// What had the keyboard before.
    before: Option<FocusHandle>,
    /// The disk is at work: once is enough.
    busy: bool,
    _events: Subscription,
}

fn warn(message: String, window: &mut Window, cx: &mut App) {
    window.push_notification(Notification::warning(message), cx);
}

impl FileTreePanel {
    /// Asks for the name of a new file in `folder`, or in the root if it is
    /// elsewhere.
    pub fn new_file(&mut self, folder: &Path, window: &mut Window, cx: &mut Context<Self>) {
        self.ask_name(What::File, folder, window, cx);
    }

    fn ask_name(&mut self, what: What, folder: &Path, window: &mut Window, cx: &mut Context<Self>) {
        let folder = match folder.starts_with(&self.root) {
            true => folder.to_path_buf(),
            false => self.root.clone(),
        };
        // Its row must be there.
        let shown = folder.ancestors().take_while(|f| **f != self.root);
        self.expanded.extend(shown.map(Path::to_path_buf));
        self.watch(cx);

        let name = match &what {
            What::File => NEW_FILE.into(),
            What::Folder => String::new(),
            What::Of(path) => file_name(path),
        };
        // Not the extension, nor of `.gitignore`.
        let stem = match name.rfind('.') {
            Some(dot) if dot > 0 && !self.is_folder(&what) => dot,
            _ => name.len(),
        };
        let input = cx.new(|cx| InputState::new(window, cx).default_value(name));
        let before = match self.naming.take() {
            Some(other) => other.before,
            None => window.focused(cx),
        };
        input.update(cx, |input, cx| {
            input.focus(window, cx);
            input.set_selected_range(0..stem, cx);
        });
        let events = cx.subscribe_in(&input, window, |this, input, event, window, cx| {
            // Not one there was before.
            if this.naming.as_ref().is_none_or(|n| n.input != *input) {
                return;
            }
            match event {
                InputEvent::PressEnter { .. } => this.name_given(window, cx),
                InputEvent::Blur if window.is_window_active() => {
                    this.stop_naming(false, window, cx)
                }
                _ => {}
            }
        });
        self.naming = Some(Naming {
            what,
            folder,
            input,
            before,
            busy: false,
            _events: events,
        });
        self.rebuild_rows(cx);
        // A folder not listed (`target`), or gone: no row to be under.
        let is_new = |n: &&mut Naming| !matches!(n.what, What::Of(_));
        if self.new_name_at().is_none()
            && let Some(naming) = self.naming.as_mut().filter(is_new)
        {
            naming.folder = self.root.clone();
            self.rebuild_rows(cx);
        }
        let id = self.naming_id();
        self.state.update(cx, |state, _| {
            if let Some(at) = id.and_then(|id| state.index_of(&id)) {
                state.scroll_to_item(at, ScrollStrategy::Nearest);
            }
        });
    }

    fn is_folder(&self, what: &What) -> bool {
        let is = |path: &PathBuf| self.rows.iter().any(|r| r.is_dir && r.path == *path);
        matches!(what, What::Of(path) if is(path))
    }

    /// The id of the row that is the field.
    fn naming_id(&self) -> Option<SharedString> {
        Some(match &self.naming.as_ref()?.what {
            What::Of(path) => id_of(path),
            _ => NEW.into(),
        })
    }

    /// Where the row of a new name goes, and its depth: first in its folder.
    pub(crate) fn new_name_at(&self) -> Option<(usize, usize)> {
        let naming = self.naming.as_ref()?;
        if matches!(naming.what, What::Of(_)) {
            return None;
        }
        if naming.folder == self.root {
            return Some((0, 0));
        }
        let folder = (self.rows.iter()).position(|row| row.path == naming.folder)?;
        Some((folder + 1, self.rows[folder].depth + 1))
    }

    /// Another name for what is selected, if it is alone.
    pub(crate) fn rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.naming.is_some() {
            return;
        }
        if let [row] = self.selected(cx)[..] {
            let path = row.path.clone();
            let folder = path.parent().unwrap_or(&path).to_path_buf();
            self.ask_name(What::Of(path), &folder, window, cx);
        }
    }

    /// `refocus`: gives the keyboard back.
    fn stop_naming(&mut self, refocus: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.naming.as_ref().is_none_or(|n| n.busy && !refocus) {
            return;
        }
        let naming = self.naming.take();
        if refocus && let Some(before) = naming.and_then(|n| n.before) {
            window.focus(&before, cx);
        }
        self.show_rows(cx);
    }

    fn name_given(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(naming) = self.naming.as_mut().filter(|n| !n.busy) else {
            return;
        };
        let typed = naming.input.read(cx).value();
        let what = naming.what.clone();
        if matches!(&what, What::Of(path) if file_name(path) == typed.trim()) {
            return self.stop_naming(true, window, cx);
        }
        let to = match files::place(&naming.folder, &typed) {
            Ok(to) => to,
            Err(why) => return warn(why, window, cx),
        };
        naming.busy = true;
        let (did, path) = (what.clone(), to.clone());
        let done = cx.background_spawn(async move {
            match did {
                What::File => files::create(&path, false),
                What::Folder => files::create(&path, true),
                What::Of(from) => files::rename(&from, &path),
            }
        });
        cx.spawn_in(window, async move |this, cx| {
            let done = done.await;
            let done = this.update_in(cx, |this, window, cx| {
                if let Err(why) = done {
                    // To type another one.
                    if let Some(naming) = &mut this.naming {
                        naming.busy = false;
                        naming.input.update(cx, |input, cx| input.focus(window, cx));
                    }
                    warn(why, window, cx);
                    return false;
                }
                this.stop_naming(true, window, cx);
                this.wanted = Some(to.clone());
                match what {
                    What::File => cx.emit(OpenMatch {
                        path: to,
                        place: None,
                    }),
                    What::Folder => {}
                    What::Of(from) => this.renamed(from, to, cx),
                }
                true
            });
            if matches!(done, Ok(true)) {
                Self::list_again(&this, cx).await.ok();
            }
        })
        .detach();
    }

    fn renamed(&mut self, from: PathBuf, to: PathBuf, cx: &mut Context<Self>) {
        let expanded = std::mem::take(&mut self.expanded).into_iter();
        let expanded = expanded.map(|f| shared::path::moved(&f, &from, &to).unwrap_or(f));
        self.expanded = expanded.collect();
        cx.emit(FileMoved { from, to });
    }

    /// Asks first.
    pub(crate) fn trash(
        &mut self,
        mut paths: Vec<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if window.has_active_prompt() || self.naming.is_some() {
            return;
        }
        // What is in a folder goes with it.
        let all = paths.clone();
        paths.retain(|path| !path.ancestors().skip(1).any(|f| all.iter().any(|p| p == f)));
        let message = match &paths[..] {
            [] => return,
            [path] => format!("Move \"{}\" to the trash?", file_name(path)),
            _ => format!("Move {} items to the trash?", paths.len()),
        };
        let buttons = &["Move to Trash", "Cancel"];
        let answer = window.prompt(PromptLevel::Warning, &message, None, buttons, cx);
        let to_trash = self.to_trash;
        cx.spawn_in(window, async move |this, cx| {
            if answer.await != Ok(0) {
                return;
            }
            let going = paths.clone();
            let done = cx.background_spawn(async move {
                let kept = going.into_iter().filter_map(|path| {
                    let why = to_trash(&path).err()?;
                    let name = file_name(&path);
                    Some(format!(
                        "{name} can't go to the trash, so it is kept: {why}"
                    ))
                });
                kept.collect::<Vec<_>>()
            });
            let kept = done.await;
            this.update_in(cx, |this, window, cx| {
                if kept.is_empty() {
                    this.select_after(&paths, cx);
                }
                for why in kept {
                    warn(why, window, cx);
                }
            })
            .ok();
            Self::list_again(&this, cx).await.ok();
        })
        .detach();
    }

    /// Once `gone` is, the arrows go on from the row below it, or above, if
    /// it was selected.
    fn select_after(&mut self, gone: &[PathBuf], cx: &App) {
        let is_gone = |row: &&Row| gone.iter().any(|path| row.path.starts_with(path));
        if !self.selected(cx).iter().any(is_gone) {
            return;
        }
        let Some(first) = self.rows.iter().position(|row| is_gone(&row)) else {
            return;
        };
        let below = self.rows[first..].iter().find(|row| !is_gone(row));
        let next = below.or_else(|| self.rows[..first].last());
        self.wanted = next.map(|row| row.path.clone());
    }

    /// The field, if it is the row `id`.
    pub(crate) fn render_naming(
        &self,
        id: &SharedString,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let naming = self.naming.as_ref()?;
        if self.naming_id().as_ref() != Some(id) {
            return None;
        }
        let depth = naming.folder.strip_prefix(&self.root).ok()?;
        let depth = depth.components().count();
        let row = shared::ui::list_title("naming")
            .pl(px(indent(depth)))
            .pr_1()
            .on_action(cx.listener(|this, _: &Escape, window, cx| {
                this.stop_naming(true, window, cx);
            }))
            // Not one on the row.
            .on_click(|_, _, cx| cx.stop_propagation())
            .child(Input::new(&naming.input).xsmall());
        Some(row.into_any_element())
    }

    /// For several rows.
    pub(crate) fn many_items(
        this: &WeakEntity<Self>,
        menu: PopupMenu,
        paths: Vec<PathBuf>,
    ) -> PopupMenu {
        let text: Vec<_> = paths.iter().map(|p| p.display().to_string()).collect();
        let trash = format!("Move {} Items to Trash…", paths.len());
        let (tree, files) = (this.clone(), paths.clone());
        let open = menu::item("Open Files", move |window, cx| {
            tree.update(cx, |this, cx| this.open_files(files.clone(), window, cx))
                .ok();
        });
        let tree = this.clone();
        let trash = menu::item(trash, move |window, cx| {
            tree.update(cx, |this, cx| this.trash(paths.clone(), window, cx))
                .ok();
        });
        menu.item(open)
            .item(menu::copy_item("Copy Paths", text.join("\n")))
            .separator()
            .item(trash)
    }

    /// To make something in `folder`.
    pub(crate) fn new_items(this: &WeakEntity<Self>, menu: PopupMenu, folder: &Path) -> PopupMenu {
        let item = |label: &'static str, what: What| {
            let (this, folder) = (this.clone(), folder.to_path_buf());
            menu::item(label, move |window, cx| {
                let ask = |this: &mut Self, cx: &mut Context<Self>| {
                    this.ask_name(what.clone(), &folder, window, cx)
                };
                this.update(cx, ask).ok();
            })
        };
        menu.item(item("New File…", What::File))
            .item(item("New Folder…", What::Folder))
    }

    /// To change what `path` is.
    pub(crate) fn change_items(this: &WeakEntity<Self>, menu: PopupMenu, path: &Path) -> PopupMenu {
        let (tree, from) = (this.clone(), path.to_path_buf());
        let rename = menu::item("Rename…", move |window, cx| {
            let folder = from.parent().unwrap_or(&from);
            let what = What::Of(from.clone());
            tree.update(cx, |this, cx| this.ask_name(what, folder, window, cx))
                .ok();
        });
        let (tree, path) = (this.clone(), path.to_path_buf());
        let trash = menu::item("Move to Trash…", move |window, cx| {
            tree.update(cx, |this, cx| this.trash(vec![path.clone()], window, cx))
                .ok();
        });
        menu.item(rename).item(trash)
    }
}

fn file_name(path: &Path) -> String {
    let name = path.file_name().unwrap_or_default();
    name.to_string_lossy().into_owned()
}
