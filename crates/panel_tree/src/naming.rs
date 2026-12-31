//! The field in the tree that takes a name: of a new file or folder, or
//! another for one there. And what its menu does: rename, move to the trash.

use gpui_kit::component::{
    Sizable as _, WindowExt as _,
    input::{Escape, Input, InputEvent, InputState},
    menu::PopupMenu,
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
        self.rebuild_rows();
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
        if let Some((at, _)) = self.naming_at() {
            self.scroll.scroll_to_item(at, ScrollStrategy::Nearest);
        }
        cx.notify();
    }

    fn is_folder(&self, what: &What) -> bool {
        let is = |path: &PathBuf| self.rows.iter().any(|r| r.is_dir && r.path == *path);
        matches!(what, What::Of(path) if is(path))
    }

    /// The row of the field, and whether it is one more: a new name goes
    /// first in its folder.
    pub(crate) fn naming_at(&self) -> Option<(usize, bool)> {
        let naming = self.naming.as_ref()?;
        let row = |path: &Path| self.rows.iter().position(|row| row.path == path);
        match &naming.what {
            What::Of(path) => Some((row(path)?, false)),
            _ if naming.folder == self.root => Some((0, true)),
            _ => Some((row(&naming.folder)? + 1, true)),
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
        cx.notify();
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
    fn trash(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        if window.has_active_prompt() {
            return;
        }
        let message = format!("Move \"{}\" to the trash?", file_name(&path));
        let buttons = &["Move to Trash", "Cancel"];
        let answer = window.prompt(PromptLevel::Warning, &message, None, buttons, cx);
        let to_trash = self.to_trash;
        cx.spawn_in(window, async move |this, cx| {
            if answer.await != Ok(0) {
                return;
            }
            let name = file_name(&path);
            let done = cx.background_spawn(async move { to_trash(&path) }).await;
            if let Err(why) = done {
                let why = format!("{name} can't go to the trash, so it is kept: {why}");
                cx.update(|window, cx| warn(why, window, cx)).ok();
            }
            Self::list_again(&this, cx).await.ok();
        })
        .detach();
    }

    pub(crate) fn render_naming(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let naming = self.naming.as_ref()?;
        let depth = naming.folder.strip_prefix(&self.root).ok()?;
        let depth = depth.components().count();
        let row = shared::ui::list_title("naming")
            .pl(px(8. + depth as f32 * 12.))
            .pr_1()
            .on_action(cx.listener(|this, _: &Escape, window, cx| {
                this.stop_naming(true, window, cx);
            }))
            .child(Input::new(&naming.input).xsmall());
        Some(row.into_any_element())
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
            tree.update(cx, |this, cx| this.trash(path.clone(), window, cx))
                .ok();
        });
        menu.item(rename).item(trash)
    }
}

fn file_name(path: &Path) -> String {
    let name = path.file_name().unwrap_or_default();
    name.to_string_lossy().into_owned()
}
