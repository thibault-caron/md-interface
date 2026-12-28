//! Entry point. Usage: `mdi [FOLDER | FILE]`. With none, the last folder
//! opened (the current one the first time).

// Release builds on Windows: no console window next to the app. Anything
// printed to stderr is then lost, so user-facing messages go in the window.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod assets;
#[cfg(target_os = "linux")]
mod gpu;
mod help;
mod keymap;
#[cfg(all(target_os = "linux", target_env = "gnu"))]
mod memory;
mod session;
mod theme;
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
    let target = match arg {
        Some(p) => {
            anyhow::ensure!(p.exists(), "{}: no such file or folder", p.display());
            shared::path::canonical(&p)
        }
        None => match state.as_ref().and_then(|state| state.last_folder()) {
            Some(folder) => folder,
            None => shared::path::canonical(&std::env::current_dir()?),
        },
    };
    let (root, file) = if target.is_file() {
        let root = target
            .parent()
            .map(PathBuf::from)
            .unwrap_or_else(|| target.clone());
        (root, Some(target))
    } else {
        (target, None)
    };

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

            let title = format!(
                "{} — md-interface",
                root.file_name()
                    .map(|n| n.to_string_lossy())
                    .unwrap_or_default()
            );
            let options = WindowOptions {
                titlebar: Some(TitlebarOptions {
                    title: Some(title.into()),
                    ..Default::default()
                }),
                // Wayland/X11 look up the icon through `md-interface.desktop`
                // (see app/assets/).
                app_id: Some("md-interface".into()),
                ..Default::default()
            };
            let opened = gpui_kit::open_window(options, cx, move |window, cx| {
                cx.new(|cx| workspace::Workspace::new(root, file, window, cx))
            });
            // Settings warnings also show in the window (stays until closed):
            // the terminal may not be visible (no console on Windows).
            cx.spawn(async move |cx| {
                let (handle, _) = match opened.await {
                    Ok(opened) => opened,
                    Err(error) => {
                        #[cfg(target_os = "linux")]
                        gpu::retry_with_all_drivers(&error);
                        return Err(error);
                    }
                };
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
