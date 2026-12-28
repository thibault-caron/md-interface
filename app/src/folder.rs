//! Opening another folder, in the window instead of its own or in another
//! one.

use std::path::PathBuf;

use gpui_kit::base::Root;
use gpui_kit::component::{WindowExt as _, notification::Notification};
use gpui_kit::*;
use mdi_core::UiState;

use crate::{palette::Palette, windows, workspace::Workspace};

impl Workspace {
    /// Asks for a folder with the system's own window, then opens it.
    pub(crate) fn open_folder(
        &mut self,
        new_window: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.picking {
            return;
        }
        self.picking = true;
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Open".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let chosen = chosen.await;
            this.update_in(cx, |this, window, cx| {
                this.picking = false;
                match chosen {
                    Ok(Ok(Some(paths))) => {
                        if let Some(path) = paths.into_iter().next() {
                            this.change_folder(path, new_window, window, cx);
                        }
                    }
                    Ok(Err(err)) => warn(format!("Can't ask for a folder: {err}"), window, cx),
                    // Cancelled.
                    Ok(Ok(None)) | Err(_) => {}
                }
            })
            .ok();
        })
        .detach();
    }

    /// Lists the folders opened before, but for this one.
    pub(crate) fn recent_folders(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut folders = UiState::recent_folders(cx);
        folders.retain(|folder| *folder != self.keeper.folder);
        self.toggle_palette(window, cx, |window, cx| {
            Palette::folders(folders, window, cx)
        });
    }

    /// Opens `path` as it was left, once the files here have nothing left to
    /// save, or in a new window. If a window has it already, shows that one.
    pub(crate) fn change_folder(
        &mut self,
        path: PathBuf,
        new_window: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.spawn_in(window, async move |this, cx| {
            // The drive may be slow, or gone.
            let (path, folder) = cx
                .background_spawn(async move {
                    let folder = path.is_dir().then(|| shared::path::canonical(&path));
                    (path, folder)
                })
                .await;
            this.update_in(cx, |this, window, cx| {
                let Some(folder) = folder else {
                    let forget = UiState::save_recent(&path, false, cx);
                    cx.background_spawn(async move { forget() }).detach();
                    return warn(format!("{}: no such folder", path.display()), window, cx);
                };
                if folder == this.keeper.folder || windows::show(&folder, cx) {
                    return;
                }
                if new_window {
                    let opened = windows::open(folder, None, cx);
                    return cx
                        .spawn_in(window, async move |_, cx| {
                            if let Err(err) = opened.await {
                                let message = format!("Can't open a window: {err}");
                                cx.update(|window, cx| warn(message, window, cx)).ok();
                            }
                        })
                        .detach();
                }
                let left = cx.weak_entity();
                this.main.update(cx, |main, cx| {
                    main.before_leaving(window, cx, move |_, window, cx| {
                        // Not while the main area, which goes, is in use.
                        window.defer(cx, move |window, cx| replace(left, folder, window, cx));
                    })
                });
            })
            .ok();
        })
        .detach();
    }
}

/// Puts a new workspace in the window. All of the old one goes with it.
fn replace(left: WeakEntity<Workspace>, folder: PathBuf, window: &mut Window, cx: &mut App) {
    left.update(cx, |ws, cx| ws.save_session(cx)).ok();
    window.replace_root(cx, |window, cx| {
        let new = cx.new(|cx| Workspace::new(folder, None, window, cx));
        Root::new(new, window, cx)
    });
}

fn warn(message: String, window: &mut Window, cx: &mut App) {
    window.push_notification(Notification::warning(message), cx);
}
