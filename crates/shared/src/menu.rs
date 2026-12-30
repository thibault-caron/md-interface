//! Items the right-click menus of files and folders share.

use std::path::Path;

use gpui_kit::component::menu::{PopupMenu, PopupMenuItem};
use gpui_kit::*;

/// Runs `run` once the menu is closed and the keyboard back where it was: it
/// may move it, or ask something.
pub fn item(
    label: impl Into<SharedString>,
    run: impl Fn(&mut Window, &mut App) + Clone + 'static,
) -> PopupMenuItem {
    PopupMenuItem::new(label).on_click(move |_, window, cx| {
        let run = run.clone();
        window.defer(cx, move |window, cx| run(window, cx));
    })
}

/// Copies `text`.
pub fn copy_item(label: impl Into<SharedString>, text: String) -> PopupMenuItem {
    item(label, move |_, cx| {
        cx.write_to_clipboard(ClipboardItem::new_string(text.clone()))
    })
}

/// To copy the path, also from the folder `root` if it is in it.
pub fn copy_path(menu: PopupMenu, path: &Path, root: Option<&Path>) -> PopupMenu {
    let text = |path: &Path| path.display().to_string();
    let relative = root.and_then(|root| path.strip_prefix(root).ok());
    let relative = relative.filter(|path| !path.as_os_str().is_empty());
    let menu = menu.item(copy_item("Copy Path", text(path)));
    match relative {
        Some(relative) => menu.item(copy_item("Copy Relative Path", text(relative))),
        None => menu,
    }
}

/// Shows it in the system's file manager.
pub fn reveal_item(path: &Path) -> PopupMenuItem {
    let path = path.to_path_buf();
    item("Show in File Manager", move |_, cx| cx.reveal_path(&path))
}
