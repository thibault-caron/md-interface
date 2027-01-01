//! `settings.json` read again when it is saved, by mdi or another program,
//! and opened from the help palette.

use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    time::Duration,
};

use futures::StreamExt as _;
use gpui_kit::component::{WindowExt as _, notification::Notification};
use gpui_kit::*;
use mdi_core::{FolderWatcher, Settings};

use shared::ui::warn;

use crate::{theme, windows, workspace::Workspace};

/// A program may write a file in several times.
const SETTLE: Duration = Duration::from_millis(100);

/// What an empty file starts with.
const EMPTY: &str = "{\n}\n";

/// So that the warnings of a save replace those of the one before.
struct SettingsNote;

/// Where the dictionaries are: the user's, beside the settings file, then
/// those that come with the app, then the system's. The user's words too.
pub(crate) fn spelling() -> Option<main_area::Spelling> {
    const FOLDER: &str = "dictionaries";
    let settings = Settings::path()?;
    let mut folders = vec![settings.with_file_name(FOLDER)];
    if let Some(program) = std::env::current_exe()
        .ok()
        .as_deref()
        .and_then(Path::parent)
    {
        folders.push(program.join(FOLDER));
        #[cfg(unix)]
        folders.push(program.join("../share/md-interface").join(FOLDER));
    }
    #[cfg(debug_assertions)]
    folders.push(concat!(env!("CARGO_MANIFEST_DIR"), "/assets/dictionaries").into());
    #[cfg(unix)]
    folders.push("/usr/share/hunspell".into());
    Some(main_area::Spelling::new(
        folders,
        settings.with_file_name("dictionary.txt"),
    ))
}

/// Follows the settings file from now on.
pub(crate) fn follow(cx: &mut App) {
    let Some(path) = Settings::path() else { return };
    let Some((watcher, mut changes)) = FolderWatcher::new(cx) else {
        return;
    };
    // It may be a link, to a folder of dotfiles.
    let files = [shared::path::canonical(&path), path.clone()];
    let folders = files.iter().filter_map(|f| f.parent());
    let folders: HashSet<_> = folders.filter(|f| f.is_dir()).map(PathBuf::from).collect();
    watcher.watch(folders.clone(), cx);
    cx.spawn(async move |cx| {
        while let Some(change) = changes.next().await {
            // The app keeps its own files there too.
            let mut ours = change.path.is_none_or(|p| files.contains(&p));
            cx.background_executor().timer(SETTLE).await;
            while let Ok(more) = changes.try_recv() {
                ours |= more.path.is_none_or(|p| files.contains(&p));
            }
            if !ours {
                continue;
            }
            let from = path.clone();
            let read = cx
                .background_spawn(async move { Settings::read(&from) })
                .await;
            cx.update(|cx| {
                apply(read, cx);
                // One of the folders may have been made again.
                watcher.watch(folders.clone(), cx);
            });
        }
    })
    .detach();
}

/// Uses the settings just read. A file that can't be read (a comma missing)
/// changes nothing.
pub(crate) fn apply(read: Result<(Settings, Vec<String>), String>, cx: &mut App) {
    let (mut settings, mut warnings) = match read {
        Ok(read) => read,
        Err(err) => return tell(vec![format!("{err}; the settings stay as they were")], cx),
    };
    warnings.extend(theme::check_fonts(&mut settings, cx));
    let old = cx.global::<Settings>();
    settings.content_zoom = old.content_zoom;
    if settings.gpu_drivers != old.gpu_drivers {
        warnings.push("\"gpu_drivers\" is used at the next start".into());
    }
    if settings != *old {
        let theme = settings.theme;
        cx.set_global(settings);
        for window in windows::all(cx) {
            window
                .update(cx, |_, window, cx| theme::apply(theme, window, cx))
                .ok();
        }
    }
    tell(warnings, cx);
}

/// In the window used last, in place of what was told before.
pub(crate) fn tell(warnings: Vec<String>, cx: &mut App) {
    let Some(window) = windows::all(cx).pop() else {
        return;
    };
    let tell = window.update(cx, |_, window, cx| {
        if warnings.is_empty() {
            return window.remove_notification::<SettingsNote>(cx);
        }
        let note = Notification::warning(format!("Settings: {}", warnings.join("\n")));
        window.push_notification(note.id::<SettingsNote>().autohide(false), cx);
    });
    tell.ok();
}

impl Workspace {
    /// Opens the settings file in a tab, made first if there is none.
    pub(crate) fn open_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(path) = Settings::path() else {
            return warn("No config folder found", window, cx);
        };
        let file = path.clone();
        let made = cx.background_spawn(async move { make(&file) });
        cx.spawn_in(window, async move |this, cx| {
            let made = made.await;
            this.update_in(cx, |this, window, cx| match made {
                Ok(()) => this.main.update(cx, |main, cx| main.open(path, window, cx)),
                Err(err) => warn(format!("{}: {err}", path.display()), window, cx),
            })
            .ok();
        })
        .detach();
    }
}

fn make(path: &Path) -> std::io::Result<()> {
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    match std::fs::File::create_new(path) {
        Ok(mut file) => std::io::Write::write_all(&mut file, EMPTY.as_bytes()),
        Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => Ok(()),
        Err(err) => Err(err),
    }
}
