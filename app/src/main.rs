//! Entry point. Usage: `mdi [FOLDER | FILE]` (defaults to the current folder).

mod keymap;
mod theme;
mod workspace;

use std::path::PathBuf;

use gpui_kit::*;
use mdi_core::{Settings, actions::Quit};

fn main() -> anyhow::Result<()> {
    let arg = std::env::args_os().nth(1).map(PathBuf::from);
    let target = match arg {
        Some(p) => p.canonicalize()?,
        None => std::env::current_dir()?,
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
        .with_assets(gpui_kit::assets::Assets)
        .run(move |cx| {
            gpui_kit::init(cx);

            let (settings, warnings) = Settings::load();
            for warning in warnings {
                eprintln!("settings: {warning}");
            }
            cx.set_global(settings);

            keymap::bind(cx);
            cx.on_action(|_: &Quit, cx| cx.quit());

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
                ..Default::default()
            };
            gpui_kit::open_window(options, cx, move |window, cx| {
                cx.new(|cx| workspace::Workspace::new(root, file, window, cx))
            })
            .detach_and_log_err(cx);
        });
    Ok(())
}
