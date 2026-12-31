//! The app's windows, one folder each: opening, closing, quitting. `mdi`
//! alone opens again those open at the last quit.

use std::path::{Path, PathBuf};

use gpui_kit::*;
use mdi_core::UiState;

use crate::{instance::Target, leaving::before_ending, workspace::Workspace};

/// The windows open, the one used last at the end.
#[derive(Default)]
struct Windows(Vec<Open>);

impl Global for Windows {}

struct Open {
    window: AnyWindowHandle,
    folder: PathBuf,
    workspace: WeakEntity<Workspace>,
}

pub(crate) fn title(folder: &Path) -> String {
    let name = folder.file_name().unwrap_or(folder.as_os_str());
    format!("{} — md-interface", name.to_string_lossy())
}

/// Opens a window on `folder`, with `file` if any.
pub(crate) fn open(
    folder: PathBuf,
    file: Option<PathBuf>,
    cx: &mut App,
) -> Task<Result<(AnyWindowHandle, Entity<Workspace>)>> {
    let options = WindowOptions {
        titlebar: Some(TitlebarOptions {
            title: Some(title(&folder).into()),
            ..Default::default()
        }),
        // Wayland/X11 look up the icon through `md-interface.desktop`
        // (see app/assets/).
        app_id: Some("md-interface".into()),
        ..Default::default()
    };
    gpui_kit::open_window(options, cx, move |window, cx| {
        cx.new(|cx| Workspace::new(folder, file, window, cx))
    })
}

/// `window` now shows `folder`: a new one, or one that changed folder.
pub(crate) fn opened(
    window: &Window,
    folder: &Path,
    workspace: WeakEntity<Workspace>,
    cx: &mut App,
) {
    let window = window.window_handle();
    let open = &mut cx.default_global::<Windows>().0;
    open.retain(|o| o.window != window);
    open.push(Open {
        window,
        folder: folder.to_path_buf(),
        workspace,
    });
    let save = save(cx);
    cx.background_spawn(async move { save() }).detach();
}

/// `window` is the one used.
pub(crate) fn used(window: &Window, cx: &mut App) {
    let window = window.window_handle();
    let open = &mut cx.default_global::<Windows>().0;
    if let Some(ix) = open.iter().position(|o| o.window == window) {
        let used = open.remove(ix);
        open.push(used);
    }
}

/// Shows the window open on `folder`; false if there is none.
pub(crate) fn show(folder: &Path, cx: &mut App) -> bool {
    let open = cx.default_global::<Windows>().0.iter();
    let Some(window) = open.rev().find(|o| o.folder == folder).map(|o| o.window) else {
        return false;
    };
    // Later: it may be the one in use.
    cx.defer(move |cx| {
        window
            .update(cx, |_, window, _| window.activate_window())
            .ok();
    });
    true
}

/// What another `mdi` was asked to open: a file in the window of a folder it
/// is in, if there is one; a folder in its window; else in a new one. Nothing:
/// shows the window used last.
pub(crate) fn open_target(target: Target, cx: &mut App) {
    let open = workspaces(cx);
    if let Some(file) = &target.file {
        let folder = |ws: &Entity<Workspace>| ws.read(cx).keeper.folder.clone();
        // The closest folder; of two windows on it, the one used last.
        let closest = (open.iter())
            .filter(|(_, ws)| file.starts_with(folder(ws)))
            .max_by_key(|(_, ws)| folder(ws).components().count());
        if let Some((window, ws)) = closest {
            let main = ws.read(cx).main.clone();
            let shown = window.update(cx, |_, window, cx| {
                window.activate_window();
                main.update(cx, |main, cx| main.open(file.clone(), window, cx));
            });
            if shown.is_ok() {
                return;
            }
        }
    }
    let Some(folder) = target.folder else {
        if let Some((window, _)) = open.last() {
            window
                .update(cx, |_, window, _| window.activate_window())
                .ok();
        }
        return;
    };
    if target.file.is_none() && show(&folder, cx) {
        return;
    }
    let opened = self::open(folder, target.file, cx);
    cx.spawn(async move |_| opened.await.map(drop))
        .detach_and_log_err(cx);
}

/// What remembers the folders open.
fn save(cx: &mut App) -> impl FnOnce() + Send + use<> {
    let open = cx.default_global::<Windows>().0.iter();
    let folders = open.map(|o| o.folder.clone()).collect();
    UiState::save_open_folders(folders, cx)
}

/// Closes this window, its files having nothing left to save. The last one:
/// quits.
pub(crate) fn close(workspace: &WeakEntity<Workspace>, window: &mut Window, cx: &mut App) {
    let handle = window.window_handle();
    let open = &mut cx.default_global::<Windows>().0;
    if open.iter().all(|o| o.window == handle) {
        return finish(cx);
    }
    open.retain(|o| o.window != handle);
    save(cx)();
    workspace.update(cx, |ws, cx| ws.save_session(cx)).ok();
    window.remove_window();
}

/// Quits, after asking about the programs running, once for all, then about
/// the unsaved files of each window. "Cancel" in any of them doesn't quit, and
/// closes none.
pub(crate) fn quit(cx: &mut App) {
    let open = workspaces(cx);
    let running = open.iter().flat_map(|(_, ws)| ws.read(cx).running(cx));
    let running: Vec<_> = running.collect();
    let Some((window, main)) = (open.last()).map(|(w, ws)| (*w, ws.read(cx).main.clone())) else {
        return finish(cx);
    };
    let asked = window.update(cx, |_, window, cx| {
        before_ending(&main, running, window, cx, |_, cx| cx.defer(settle_all));
    });
    if asked.is_err() {
        settle_all(cx);
    }
}

fn settle_all(cx: &mut App) {
    for open in workspaces(cx) {
        let main = open.1.read(cx).main.clone();
        main.update(cx, |main, _| main.settled = false);
    }
    settle_next(cx);
}

/// Settles one window after the other. Typing in one already settled, while
/// another asks, makes it one to settle again.
fn settle_next(cx: &mut App) {
    let open = workspaces(cx).into_iter().rev();
    let mains = open.map(|(window, ws)| (window, ws.read(cx).main.clone()));
    let mut mains = mains.collect::<Vec<_>>().into_iter();
    let Some((window, main)) = mains.find(|(_, main)| !main.read(cx).settled) else {
        return finish(cx);
    };
    let asked = window.update(cx, |_, window, cx| {
        main.update(cx, |main, cx| {
            if main.has_unsaved() {
                window.activate_window();
            }
            main.before_leaving(window, cx, |main, _, cx| {
                main.settled = true;
                cx.defer(settle_next);
            });
        })
    });
    if asked.is_err() {
        // The window is gone.
        cx.default_global::<Windows>()
            .0
            .retain(|o| o.window != window);
        settle_next(cx);
    }
}

fn finish(cx: &mut App) {
    save(cx)();
    cx.quit();
}

/// The windows open, the one used last at the end.
pub(crate) fn all(cx: &mut App) -> Vec<AnyWindowHandle> {
    workspaces(cx).into_iter().map(|(w, _)| w).collect()
}

fn workspaces(cx: &mut App) -> Vec<(AnyWindowHandle, Entity<Workspace>)> {
    let open = &mut cx.default_global::<Windows>().0;
    open.retain(|o| o.workspace.upgrade().is_some());
    let open = open.iter();
    open.filter_map(|o| Some((o.window, o.workspace.upgrade()?)))
        .collect()
}
