//! Entry point. Usage: `mdi [FOLDER | FILE]`. With none, the folders
//! open at the last quit (the current one the first time).

// Release builds on Windows: no console window next to the app. Anything
// printed to stderr is then lost, so user-facing messages go in the window.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod assets;
mod folder;
#[cfg(target_os = "linux")]
mod gpu;
mod keymap;
#[cfg(all(target_os = "linux", target_env = "gnu"))]
mod memory;
mod palette;
mod session;
mod theme;
mod windows;
mod workspace;

#[cfg(test)]
mod ui_tests;

use std::path::PathBuf;

use gpui_kit::component::{WindowExt as _, notification::Notification};
use gpui_kit::*;
use mdi_core::Settings;

fn main() -> anyhow::Result<()> {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    memory::return_big_blocks();

    // Before anything else: the GPU choice sets environment variables,
    // which is only sound while the process has one thread.
    let (settings, warnings) = Settings::load();
    #[cfg(target_os = "linux")]
    if settings.gpu_drivers == mdi_core::GpuDrivers::Display {
        gpu::keep_display_driver_only();
    }

    let state = mdi_core::UiState::new();
    let arg = std::env::args_os().nth(1).map(PathBuf::from);
    let mut folders = Vec::new();
    let mut file = None;
    match arg {
        Some(p) => {
            anyhow::ensure!(p.exists(), "{}: no such file or folder", p.display());
            let target = shared::path::canonical(&p);
            if target.is_file() {
                folders.push(target.parent().unwrap_or(&target).to_path_buf());
                file = Some(target);
            } else {
                folders.push(target);
            }
        }
        None => folders.extend(state.iter().flat_map(|state| state.open_folders())),
    }
    if folders.is_empty() {
        folders.push(shared::path::canonical(&std::env::current_dir()?));
    }

    gpui_kit::application()
        .with_assets(assets::AppAssets)
        .run(move |cx| {
            gpui_kit::init(cx);

            for warning in &warnings {
                eprintln!("settings: {warning}");
            }
            cx.set_global(settings);
            if let Some(state) = state {
                cx.set_global(state);
            }

            keymap::bind(cx);
            #[cfg(all(target_os = "linux", target_env = "gnu"))]
            memory::trim_after_peaks(cx);

            // Settings warnings also show in the window (stays until closed):
            // the terminal may not be visible (no console on Windows).
            cx.spawn(async move |cx| {
                // One after the other: the last one, used last, ends in front.
                let mut last = None;
                for folder in folders {
                    let opened = cx.update(|cx| windows::open(folder, file.take(), cx));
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
                    handle.update(cx, |_, window, cx| {
                        for warning in warnings {
                            let note = Notification::warning(format!("Settings: {warning}"))
                                .autohide(false);
                            window.push_notification(note, cx);
                        }
                    })?;
                }
                anyhow::Ok(())
            })
            .detach_and_log_err(cx);
        });
    Ok(())
}
