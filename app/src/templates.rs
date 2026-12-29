//! Templates: the `.md` files of one folder (`"template_folder"`), one of
//! them inserted in the active file.

use std::path::{Path, PathBuf};

use gpui_kit::*;
use mdi_core::{FileFormat, Settings};

use crate::{folder::warn, palette::Palette, workspace::Workspace};

/// Files and folders looked at, at most: the folder may be a wrong one.
const MOST: usize = 10_000;

impl Workspace {
    /// Lists the templates, to choose one.
    pub(crate) fn choose_template(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(folder) = cx.global::<Settings>().template_folder.clone() else {
            let how = "No template folder: add \"template_folder\": \"/a/folder\" to settings.json, then restart";
            return warn(how.into(), window, cx);
        };
        cx.spawn_in(window, async move |this, cx| {
            let from = folder.clone();
            let found = cx.background_spawn(async move { list(&from) }).await;
            this.update_in(cx, |this, window, cx| match found {
                Err(err) => warn(format!("{}: {err}", folder.display()), window, cx),
                Ok(found) if found.is_empty() => {
                    warn(format!("{}: no .md file", folder.display()), window, cx)
                }
                Ok(found) => {
                    if !this.has_palette() {
                        this.toggle_palette(window, cx, |window, cx| {
                            Palette::templates(&folder, found, window, cx)
                        });
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    pub(crate) fn insert_template(
        &mut self,
        path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let active = |this: &Self, cx: &App| this.main.read(cx).active_editor().cloned();
        let target = active(self, cx);
        cx.spawn_in(window, async move |this, cx| {
            let from = path.clone();
            let read = async move { FileFormat::decode(std::fs::read(from)?) };
            let read = cx.background_spawn(read).await;
            this.update_in(cx, |this, window, cx| {
                // Another tab since: not the file it was chosen for.
                if active(this, cx) != target {
                    return;
                }
                let now = jiff::ZonedDateTime::now();
                let [date, time] = ["%Y-%m-%d", "%H:%M"].map(|f| now.strftime(f).to_string());
                let done = match read {
                    Ok((text, _)) => this.main.update(cx, |main, cx| {
                        main.insert_template(&text, &date, &time, window, cx)
                    }),
                    Err(err) => return warn(format!("{}: {err}", path.display()), window, cx),
                };
                if let Err(why) = done {
                    warn(why.into(), window, cx);
                }
            })
            .ok();
        })
        .detach();
    }
}

/// The `.md` files of `folder` and its sub-folders, but for the hidden ones,
/// sorted.
fn list(folder: &Path) -> std::io::Result<Vec<PathBuf>> {
    let mut found = Vec::new();
    let mut folders = vec![folder.to_path_buf()];
    let mut seen = 0;
    while let Some(next) = folders.pop() {
        let entries = match std::fs::read_dir(&next) {
            Ok(entries) => entries,
            Err(err) if next == folder => return Err(err),
            Err(_) => continue,
        };
        for entry in entries.flatten() {
            seen += 1;
            if seen > MOST {
                break;
            }
            if entry.file_name().to_string_lossy().starts_with('.') {
                continue;
            }
            let path = entry.path();
            // Links to folders are not followed: they can go round.
            if entry.file_type().is_ok_and(|t| t.is_dir()) {
                folders.push(path);
            } else if path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("md"))
                && path.is_file()
            {
                found.push(path);
            }
        }
    }
    found.sort_by_cached_key(|path| path.to_string_lossy().to_lowercase());
    Ok(found)
}
