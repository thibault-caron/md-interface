//! A template inserted in a file.

use super::session::{draw, keys, window};
use super::*;

/// `text` in a file `My book.md`, with a folder of two templates.
fn start(cx: &mut TestAppContext, text: &str) -> (TempFile, WindowHandle<Root>) {
    let file = TempFile::named("My book.md", text);
    let folder = file.0.with_file_name("templates");
    std::fs::create_dir_all(folder.join("epub")).unwrap();
    std::fs::create_dir_all(folder.join(".hidden")).unwrap();
    let template = "---\r\ntitle: \"{{title}}\"\r\nlink: \"[{{title}}](<./{{title}}.md>)\"\r\n---\r\n\r\n# {{title}}\r\n";
    std::fs::write(folder.join("epub").join("Book.md"), template).unwrap();
    std::fs::write(folder.join("Day.md"), "{{date}} {{time}}").unwrap();
    std::fs::write(folder.join("not one.txt"), "x").unwrap();
    std::fs::write(folder.join(".hidden").join("Not one.md"), "x").unwrap();
    let window = window(cx, &file, true);
    cx.update(|cx| cx.global_mut::<Settings>().template_folder = Some(folder));
    (file, window)
}

fn choose(window: WindowHandle<Root>, cx: &mut TestAppContext, name: &str) {
    keys(window, cx, "alt-shift-i");
    let listed = workspace(window, cx).read_with(cx, |ws, _| ws.has_palette());
    assert!(listed, "the templates are listed");
    cx.simulate_input(window.into(), name);
    draw(window, cx);
    keys(window, cx, "enter");
}

#[gpui_kit::test]
fn completes_the_front_matter(cx: &mut TestAppContext) {
    let before = "---\ntitle: Mine\n---\n\ntext\n";
    let (_file, window) = start(cx, before);
    keys(window, cx, "ctrl-2 ctrl-end");
    choose(window, cx, "book");
    let link = "link: \"[My book](<./My book.md>)\"";
    let after = format!("---\ntitle: Mine\n{link}\n---\n\ntext\n# My book\n");
    assert_eq!(active_text(window, cx).unwrap(), after);
    // The keyboard is back in the text; one undo takes all of it away.
    keys(window, cx, "x");
    assert_eq!(active_text(window, cx).unwrap(), format!("{after}x"));
    keys(window, cx, "ctrl-z ctrl-z");
    assert_eq!(active_text(window, cx).unwrap(), before);
}

#[gpui_kit::test]
fn in_live_and_not_in_preview(cx: &mut TestAppContext) {
    let (_file, window) = start(cx, "a\n");
    keys(window, cx, "ctrl-1 alt-shift-i");
    let listed = workspace(window, cx).read_with(cx, |ws, _| ws.has_palette());
    assert!(!listed, "nothing to insert it in");
    keys(window, cx, "ctrl-3 ctrl-end");
    choose(window, cx, "day");
    let text = active_text(window, cx).unwrap();
    let date = text.trim().trim_start_matches('a').trim();
    let shape: String = date
        .chars()
        .map(|c| if c.is_ascii_digit() { '0' } else { c })
        .collect();
    assert_eq!(shape, "0000-00-00 00:00", "{text:?}");
}

/// No folder, or one that is not there: said, nothing listed.
#[gpui_kit::test]
fn no_templates(cx: &mut TestAppContext) {
    let (file, window) = start(cx, "a\n");
    keys(window, cx, "ctrl-2");
    for folder in [None, Some(file.0.with_file_name("gone"))] {
        cx.update(|cx| cx.global_mut::<Settings>().template_folder = folder);
        keys(window, cx, "alt-shift-i");
        let listed = workspace(window, cx).read_with(cx, |ws, _| ws.has_palette());
        assert!(!listed);
        assert_eq!(active_text(window, cx).unwrap(), "a\n");
    }
}
