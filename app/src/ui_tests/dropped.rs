//! Images dropped on the text, and the address of one shown.

use gpui_kit::{
    ExternalPaths, FileDropEvent, Modifiers, MouseButton, Pixels, Point, VisualTestContext, point,
    px,
};

use super::menus::right_click;
use super::session::{draw, keys, window};
use super::*;

const SVG: &str = "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"300\" height=\"100\"></svg>";

/// Right of the start of the text, `below` the tabs.
fn at(window: WindowHandle<Root>, cx: &mut TestAppContext, below: f32) -> Point<Pixels> {
    let mut visual = VisualTestContext::from_window(window.into(), cx);
    let bar = visual.debug_bounds("close-a.md").unwrap();
    point(bar.left() + px(200.), bar.bottom() + px(below))
}

fn drop_files(
    window: WindowHandle<Root>,
    cx: &mut TestAppContext,
    position: Point<Pixels>,
    files: &[PathBuf],
) {
    let paths = ExternalPaths(files.iter().cloned().collect());
    let mut visual = VisualTestContext::from_window(window.into(), cx);
    visual.simulate_event(FileDropEvent::Entered { position, paths });
    draw(window, cx);
    let mut visual = VisualTestContext::from_window(window.into(), cx);
    visual.simulate_event(FileDropEvent::Pending { position });
    visual.simulate_event(FileDropEvent::Submit { position });
    draw(window, cx);
}

/// Its path only: nothing is copied. One undo step; the keyboard is there.
#[gpui_kit::test]
fn dropped_images(cx: &mut TestAppContext) {
    let file = TempFile::named("a.md", "one\n\ntwo\n");
    let folder = file.0.parent().unwrap().to_path_buf();
    std::fs::create_dir(folder.join("images")).unwrap();
    let image = folder.join("images/my cat.svg");
    std::fs::write(&image, SVG).unwrap();
    let above = folder.parent().unwrap().join("images/b.png");
    let window = window(cx, &file, true);
    let text = |cx: &mut TestAppContext| active_text(window, cx).unwrap();
    let cat = "![my cat](images/my%20cat.svg)";

    // Locked, or not an image: nothing.
    keys(window, cx, "ctrl-1");
    let first = at(window, cx, 40.);
    drop_files(window, cx, first, std::slice::from_ref(&image));
    keys(window, cx, "ctrl-3");
    drop_files(window, cx, first, &[folder.join("b.zip")]);
    assert_eq!(text(cx), "one\n\ntwo\n");

    // Dragged over, then out of the window; a click is no drop.
    let paths = ExternalPaths(std::iter::once(image.clone()).collect());
    let mut visual = VisualTestContext::from_window(window.into(), cx);
    let position = first;
    visual.simulate_event(FileDropEvent::Entered { position, paths });
    visual.simulate_event(FileDropEvent::Exited);
    visual.simulate_click(first, Modifiers::none());
    draw(window, cx);
    assert_eq!(text(cx), "one\n\ntwo\n");
    // The last input was a key: GPUI's own `on_drop` would do nothing.
    keys(window, cx, "ctrl-3");

    // Visual: a paragraph after the one there.
    drop_files(
        window,
        cx,
        first,
        &[image.clone(), folder.join("b.zip"), above],
    );
    let both = format!("one\n\n{cat}\n\n![b](../images/b.png)\n\ntwo\n");
    assert_eq!(text(cx), both);
    cx.simulate_input(window.into(), "x");
    draw(window, cx);
    assert_eq!(text(cx), both.replace("b.png)", "b.png)x"));
    keys(window, cx, "ctrl-z ctrl-z");
    assert_eq!(text(cx), "one\n\ntwo\n");

    // Source: where the mouse is, here after the end of the line.
    keys(window, cx, "ctrl-2");
    let line = at(window, cx, 12.);
    drop_files(window, cx, line, std::slice::from_ref(&image));
    assert_eq!(text(cx), format!("one{cat}\n\ntwo\n"));
    cx.simulate_input(window.into(), "x");
    assert_eq!(text(cx), format!("one{cat}x\n\ntwo\n"));
}

/// With the preference for `<>` (MDI004) on.
#[gpui_kit::test]
fn dropped_in_brackets(cx: &mut TestAppContext) {
    let file = TempFile::named("a.md", "one\n");
    let image = file.0.with_file_name("my b.png");
    let window = window(cx, &file, true);
    cx.update(|cx| {
        let rules = &mut cx.global_mut::<Settings>().lint.rules;
        rules.push(("mdi".into(), true.into()));
    });
    keys(window, cx, "ctrl-3");
    let first = at(window, cx, 40.);
    drop_files(window, cx, first, &[image]);
    let text = active_text(window, cx).unwrap();
    assert_eq!(text, "one\n\n![my b](<my b.png>)\n");
}

/// After the whole list, not in the middle of it.
#[gpui_kit::test]
fn dropped_on_a_list(cx: &mut TestAppContext) {
    let file = TempFile::named("a.md", "- one\n- two\n\nafter\n");
    let image = file.0.with_file_name("b.png");
    let window = window(cx, &file, true);
    keys(window, cx, "ctrl-3");
    let first = at(window, cx, 40.);
    drop_files(window, cx, first, &[image]);
    let text = active_text(window, cx).unwrap();
    assert_eq!(text, "- one\n- two\n\n![b](b.png)\n\nafter\n");
}

/// On an image or its caption, locked or not; not beside.
#[gpui_kit::test]
#[cfg_attr(windows, ignore = "the system draws this menu: no simulated keys")]
fn menu_of_an_image(cx: &mut TestAppContext) {
    let text = "![A](b%20c.svg)\n\n![B](b%20c.svg)\n![C](./b%20c.svg)\n\nafter\n";
    let file = TempFile::named("a.md", text);
    std::fs::write(file.0.with_file_name("b c.svg"), SVG).unwrap();
    cx.executor().allow_parking();
    let window = window(cx, &file, true);
    let shown = |cx: &mut TestAppContext, what| {
        for _ in 0..500 {
            draw(window, cx);
            let mut visual = VisualTestContext::from_window(window.into(), cx);
            if let Some(bounds) = visual.debug_bounds(what) {
                return bounds;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("{what} is not shown");
    };
    for mode in ["ctrl-1", "ctrl-3"] {
        keys(window, cx, mode);
        shown(cx, "image-0-0");
        shown(cx, "image-1-1");
        let copied = |cx: &mut TestAppContext, click: &dyn Fn(&mut TestAppContext)| {
            cx.update(|cx| cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string("-".into())));
            click(cx);
            // Around, from the first to the last.
            keys(window, cx, "up enter");
            let item = cx.read_from_clipboard();
            item.and_then(|item| item.text()).unwrap()
        };
        let second = copied(cx, &|cx| right_click(window, cx, "image-1-1"));
        assert_eq!(second, "./b%20c.svg", "{mode}");
        let caption = shown(cx, "image-0-0");
        let caption = point(caption.center().x, caption.bottom() + px(14.));
        let on_caption = copied(cx, &|cx| {
            let mut visual = VisualTestContext::from_window(window.into(), cx);
            visual.simulate_mouse_down(caption, MouseButton::Right, Modifiers::none());
            visual.simulate_mouse_up(caption, MouseButton::Right, Modifiers::none());
            draw(window, cx);
        });
        assert_eq!(on_caption, "b%20c.svg", "{mode}");
    }
}

/// Insert, Link… and Image…: with the text selected, to a file or to fill in.
#[gpui_kit::test]
fn inserted_links(cx: &mut TestAppContext) {
    use mdi_core::actions::{InsertImage, InsertLink};
    let file = TempFile::named("a.md", "one\n\ntwo\n");
    let picked = file.0.with_file_name("my b.png");
    let window = window(cx, &file, true);
    let text = |cx: &mut TestAppContext| active_text(window, cx).unwrap();
    let insert = |cx: &mut TestAppContext, image: bool, path: Option<PathBuf>| {
        match image {
            true => cx.dispatch_action(window.into(), InsertImage),
            false => cx.dispatch_action(window.into(), InsertLink),
        }
        draw(window, cx);
        cx.simulate_path_prompt_response(|options| {
            assert!(options.files && !options.directories);
            path.map(|path| vec![path])
        });
        draw(window, cx);
    };
    // Locked: nothing to insert in.
    keys(window, cx, "ctrl-1");
    cx.dispatch_action(window.into(), InsertLink);
    assert!(!cx.did_prompt_for_paths());

    for mode in ["ctrl-2", "ctrl-3"] {
        for (image, mark) in [(false, ""), (true, "!")] {
            for (select, label) in [("shift-end", "one"), ("home", "")] {
                let what = format!("{mode} {mark} {label:?}");
                let rest = if label.is_empty() { "one" } else { "" };
                keys(window, cx, mode);
                keys(window, cx, &format!("ctrl-home {select}"));
                insert(cx, image, None);
                let blank = format!("{mark}[{label}](){rest}\n\ntwo\n");
                assert_eq!(text(cx), blank, "{what}");
                // The cursor is where the address goes.
                for c in ["h", "t", "t", "p", ":", "/", "/", "a"] {
                    cx.simulate_input(window.into(), c);
                    draw(window, cx);
                }
                let filled = format!("{mark}[{label}](http://a){rest}\n\ntwo\n");
                assert_eq!(text(cx), filled, "{what}");
                keys(window, cx, "ctrl-z ctrl-z");
                assert_eq!(text(cx), "one\n\ntwo\n", "{what}");

                keys(window, cx, &format!("ctrl-home {select}"));
                insert(cx, image, Some(picked.clone()));
                let label = if label.is_empty() { "my b" } else { label };
                let linked = format!("{mark}[{label}](my%20b.png){rest}\n\ntwo\n");
                assert_eq!(text(cx), linked, "{what}");
                keys(window, cx, "ctrl-z");
                assert_eq!(text(cx), "one\n\ntwo\n", "{what}");
            }
        }
    }
}

/// They have no key: the help palette has them, and gives the keyboard back.
#[gpui_kit::test]
fn inserting_from_the_help_palette(cx: &mut TestAppContext) {
    let file = TempFile::named("a.md", "one\n");
    let window = window(cx, &file, true);
    for (mode, name, blank) in [
        ("ctrl-2", "insert image", "![one]()\n"),
        ("ctrl-3", "insert link", "[one]()\n"),
    ] {
        keys(window, cx, mode);
        keys(window, cx, "ctrl-home shift-end f1");
        cx.simulate_input(window.into(), name);
        draw(window, cx);
        keys(window, cx, "enter");
        cx.simulate_path_prompt_response(|_| None);
        draw(window, cx);
        assert_eq!(active_text(window, cx).as_deref(), Some(blank), "{mode}");
        keys(window, cx, "ctrl-z");
    }
}

/// In Visual, on an empty line: a paragraph of its own, to fill in too.
#[gpui_kit::test]
fn inserted_on_an_empty_line(cx: &mut TestAppContext) {
    use mdi_core::actions::InsertImage;
    let file = TempFile::named("a.md", "one\n\n\n\ntwo\n");
    let window = window(cx, &file, true);
    for name in [None, Some("b.png")] {
        keys(window, cx, "ctrl-3 ctrl-home down");
        cx.dispatch_action(window.into(), InsertImage);
        draw(window, cx);
        let path = name.map(|name| vec![file.0.with_file_name(name)]);
        cx.simulate_path_prompt_response(|_| path);
        draw(window, cx);
        if name.is_none() {
            cx.simulate_input(window.into(), "u");
            draw(window, cx);
        }
        let image = if name.is_none() {
            "![](u)"
        } else {
            "![b](b.png)"
        };
        let text = active_text(window, cx).unwrap();
        let blocks: Vec<_> = text.split("\n\n").map(str::trim).collect();
        let blocks: Vec<_> = blocks.into_iter().filter(|b| !b.is_empty()).collect();
        assert_eq!(blocks, ["one", image, "two"], "{text:?}");
        keys(window, cx, "ctrl-z ctrl-z");
        assert_eq!(active_text(window, cx).unwrap(), "one\n\n\n\ntwo\n");
    }
}

/// After the image it is dropped on, wherever on it; nothing under an image
/// open over the text, nor under the help palette.
#[gpui_kit::test]
fn dropped_on_an_image(cx: &mut TestAppContext) {
    let text = "one\n\n![A](c.svg)\n\ntwo\n";
    let file = TempFile::named("a.md", text);
    let tall = SVG.replace("height=\"100\"", "height=\"300\"");
    std::fs::write(file.0.with_file_name("c.svg"), tall).unwrap();
    let dropped = [file.0.with_file_name("b.png")];
    cx.executor().allow_parking();
    let window = window(cx, &file, true);
    keys(window, cx, "ctrl-3");
    let mut image = None;
    for _ in 0..500 {
        draw(window, cx);
        let mut visual = VisualTestContext::from_window(window.into(), cx);
        image = visual.debug_bounds("image-1-0");
        if image.is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let image = image.expect("the image is shown");
    for y in [image.top() + px(4.), image.bottom() - px(4.)] {
        drop_files(window, cx, point(image.center().x, y), &dropped);
        let after = "one\n\n![A](c.svg)\n\n![b](b.png)\n\ntwo\n";
        assert_eq!(active_text(window, cx).unwrap(), after);
        keys(window, cx, "ctrl-z");
    }
    // Under the help palette.
    keys(window, cx, "f1");
    let mut visual = VisualTestContext::from_window(window.into(), cx);
    let size = visual.update(|window, _| window.viewport_size());
    drop_files(window, cx, point(size.width / 2., px(150.)), &dropped);
    keys(window, cx, "escape");
    assert_eq!(active_text(window, cx).unwrap(), text);
    // Under the image opened.
    let mut visual = VisualTestContext::from_window(window.into(), cx);
    visual.simulate_click(image.center(), Modifiers::none());
    draw(window, cx);
    drop_files(window, cx, image.center(), &dropped);
    assert_eq!(active_text(window, cx).unwrap(), text);
}

/// Right-clicked, an empty line gets the cursor, and what the menu inserts;
/// one in the selection leaves it.
#[gpui_kit::test]
#[cfg_attr(windows, ignore = "the system draws this menu: no simulated keys")]
fn right_click_on_an_empty_line(cx: &mut TestAppContext) {
    use mdi_core::actions::InsertLink;
    let file = TempFile::named("a.md", "one\n\n\n\ntwo\n");
    let window = window(cx, &file, true);
    keys(window, cx, "ctrl-3 ctrl-home");
    let mut visual = VisualTestContext::from_window(window.into(), cx);
    let lines = ["empty-line-5", "empty-line-6"];
    let line = lines
        .into_iter()
        .find(|line| visual.debug_bounds(line).is_some());
    let line = line.expect("an empty line is drawn");
    right_click(window, cx, line);
    keys(window, cx, "escape");
    cx.dispatch_action(window.into(), InsertLink);
    draw(window, cx);
    cx.simulate_path_prompt_response(|_| None);
    draw(window, cx);
    let text = active_text(window, cx).unwrap();
    let blocks: Vec<_> = text.split_whitespace().collect();
    assert_eq!(blocks, ["one", "[]()", "two"], "{text:?}");
    assert!(text.contains("\n\n[]()\n\n"), "{text:?}");
    keys(window, cx, "ctrl-z");

    keys(window, cx, "ctrl-a");
    right_click(window, cx, line);
    keys(window, cx, "escape");
    cx.simulate_input(window.into(), "x");
    draw(window, cx);
    assert_eq!(active_text(window, cx).unwrap().trim(), "x");
}
