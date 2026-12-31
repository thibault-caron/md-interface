//! Entry point. Usage: `mdi [FOLDER | FILE]`. With none, the folders
//! open at the last quit (the current one the first time). If the app runs
//! already, it opens them.

// Release builds on Windows: no console window next to the app. Anything
// printed to stderr is then lost, so user-facing messages go in the window.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod assets;
#[cfg(feature = "speech")]
mod dictation;
mod folder;
#[cfg(target_os = "linux")]
mod gpu;
mod instance;
mod keymap;
mod leaving;
#[cfg(all(target_os = "linux", target_env = "gnu"))]
mod memory;
mod palette;
mod session;
mod settings_file;
#[cfg(feature = "speech")]
mod speech;
mod templates;
mod theme;
mod web_images;
mod windows;
mod workspace;

#[cfg(test)]
mod ui_tests;

use std::path::{Path, PathBuf};

use futures::StreamExt as _;
use gpui_kit::component::{WindowExt as _, notification::Notification};
use gpui_kit::*;
use mdi_core::Settings;

use instance::{Instance, Target};

fn main() -> anyhow::Result<()> {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    memory::return_big_blocks();

    // Before anything else: the GPU choice sets environment variables,
    // which is only sound while the process has one thread.
    let (settings, mut warnings) = Settings::load();
    #[cfg(target_os = "linux")]
    if settings.gpu_drivers == mdi_core::GpuDrivers::Display {
        gpu::keep_display_driver_only();
    }

    let state = mdi_core::UiState::new();
    let arg = std::env::args_os().nth(1).map(PathBuf::from);
    let mut target = arg.as_deref().map(target).transpose()?.unwrap_or_default();
    let started = state.as_ref().map(|s| instance::start(s.dir(), &target));
    let requests = match started {
        Some(Ok(Instance::Handed)) => return Ok(()),
        Some(Ok(Instance::First(requests))) => Some(requests),
        Some(Err(error)) => {
            eprintln!("starting on its own: {error}");
            None
        }
        None => None,
    };
    let mut folders = Vec::from_iter(target.folder.take());
    if folders.is_empty() {
        folders.extend(state.iter().flat_map(|state| state.open_folders()));
    }
    if folders.is_empty() {
        folders.push(shared::path::canonical(&std::env::current_dir()?));
    }

    gpui_kit::application()
        .with_assets(assets::AppAssets)
        .run(move |cx| {
            gpui_kit::init(cx);

            cx.set_global(settings);
            warnings.extend(theme::load_fonts(cx));
            for warning in &warnings {
                eprintln!("settings: {warning}");
            }
            cx.set_global(mdi_core::InApp::default());
            if let Some(state) = state {
                cx.set_global(state);
            }

            keymap::bind(cx);
            settings_file::follow(cx);
            web_images::follow_settings(cx);
            #[cfg(all(target_os = "linux", target_env = "gnu"))]
            memory::trim_after_peaks(cx);

            // Settings warnings also show in the window (stays until closed):
            // the terminal may not be visible (no console on Windows).
            cx.spawn(async move |cx| {
                // One after the other: the last one, used last, ends in front.
                let mut last = None;
                for folder in folders {
                    let opened = cx.update(|cx| windows::open(folder, target.file.take(), cx));
                    match opened.await {
                        Ok((window, _)) => last = Some(window),
                        Err(error) => {
                            #[cfg(target_os = "linux")]
                            gpu::retry_with_all_drivers(&error);
                            return Err(error);
                        }
                    }
                }
                let Some(handle) = last else { return Ok(()) };
                if !warnings.is_empty() {
                    let shown = handle.update(cx, |_, window, cx| {
                        for warning in warnings {
                            let note = Notification::warning(format!("Settings: {warning}"))
                                .autohide(false);
                            window.push_notification(note, cx);
                        }
                    });
                    // Closed already.
                    shown.ok();
                }
                // From now on, what other `mdi`s are asked to open.
                if let Some(mut requests) = requests {
                    while let Some(request) = requests.next().await {
                        cx.update(|cx| windows::open_target(request.target, cx));
                        request.done.send(()).ok();
                    }
                }
                anyhow::Ok(())
            })
            .detach_and_log_err(cx);
        });
    Ok(())
}

fn target(path: &Path) -> anyhow::Result<Target> {
    anyhow::ensure!(path.exists(), "{}: no such file or folder", path.display());
    let path = shared::path::canonical(path);
    Ok(match path.is_file() {
        true => Target {
            folder: Some(path.parent().unwrap_or(&path).to_path_buf()),
            file: Some(path),
        },
        false => Target {
            folder: Some(path),
            file: None,
        },
    })
}
