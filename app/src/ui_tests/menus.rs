//! The right-click menus. An item is chosen with the keys, by its place.

use gpui_kit::{Modifiers, MouseButton, VisualTestContext};

use super::session::{draw, keys, window};
use super::*;

pub(super) fn right_click(window: WindowHandle<Root>, cx: &mut TestAppContext, what: &'static str) {
    let mut visual = VisualTestContext::from_window(window.into(), cx);
    let at = visual.debug_bounds(what).expect(what).center();
    visual.simulate_mouse_move(at, None, Modifiers::none());
    visual.simulate_mouse_down(at, MouseButton::Right, Modifiers::none());
    visual.simulate_mouse_up(at, MouseButton::Right, Modifiers::none());
    draw(window, cx);
}

/// The `nth` item that can be chosen, from 1.
pub(super) fn choose(window: WindowHandle<Root>, cx: &mut TestAppContext, nth: usize) {
    keys(window, cx, &format!("{}enter", "down ".repeat(nth)));
    draw(window, cx);
}

fn names(window: WindowHandle<Root>, cx: &mut TestAppContext) -> Vec<String> {
    main_area(window, cx).read_with(cx, |m, cx| {
        let tabs = m.session(cx).0;
        let name = |tab: &mdi_core::TabState| tab.path.file_name().unwrap().to_owned();
        tabs.iter()
            .map(|tab| name(tab).into_string().unwrap())
            .collect()
    })
}

fn clipboard(cx: &mut TestAppContext) -> String {
    let item = cx.read_from_clipboard();
    item.and_then(|item| item.text()).unwrap_or_default()
}

#[gpui_kit::test]
fn menu_of_a_tab(cx: &mut TestAppContext) {
    let files = ["a", "b", "c", "d"].map(|t| TempFile::named(&format!("{t}.txt"), t));
    let window = window(cx, &files[0], true);
    for file in &files[1..] {
        open_file(window, cx, &file.0);
        draw(window, cx);
    }
    // To the right: the tab shown is one of them.
    right_click(window, cx, "close-c.txt");
    choose(window, cx, 3);
    assert_eq!(names(window, cx), ["a.txt", "b.txt", "c.txt"]);
    assert_eq!(active_text(window, cx).as_deref(), Some("c"));
    // The keyboard is in the tab now shown.
    cx.simulate_input(window.into(), "x");
    assert_eq!(active_text(window, cx).as_deref(), Some("xc"));

    // The saved ones.
    right_click(window, cx, "close-a.txt");
    choose(window, cx, 4);
    assert_eq!(names(window, cx), ["c.txt"]);

    // Escape closes only the menu.
    right_click(window, cx, "close-c.txt");
    keys(window, cx, "escape");
    cx.simulate_input(window.into(), "y");
    assert_eq!(active_text(window, cx).as_deref(), Some("xyc"));
}

/// One question for all; "Cancel" closes none.
#[gpui_kit::test]
fn closing_modified_tabs_with_the_menu(cx: &mut TestAppContext) {
    let [a, b, c] = ["a", "b", "c"].map(|t| TempFile::named(&format!("{t}.txt"), t));
    let window = window(cx, &a, true);
    cx.simulate_input(window.into(), "x");
    for file in [&b, &c] {
        open_file(window, cx, &file.0);
        draw(window, cx);
    }
    cx.simulate_input(window.into(), "x");
    for answer in ["Cancel", "Save All"] {
        assert_eq!(names(window, cx).len(), 3);
        right_click(window, cx, "close-b.txt");
        choose(window, cx, 2);
        assert!(cx.has_pending_prompt());
        cx.simulate_prompt_answer(answer);
        draw(window, cx);
    }
    assert_eq!(names(window, cx), ["b.txt"]);
    assert_eq!(std::fs::read_to_string(&a.0).unwrap(), "xa");
    assert_eq!(std::fs::read_to_string(&c.0).unwrap(), "xc");
    cx.simulate_input(window.into(), "y");
    assert_eq!(active_text(window, cx).as_deref(), Some("yb"));
}

/// On the first line, which is lower in Visual.
/// (On Windows this menu is the system's, `NativeMenu`: its tests are ignored.)
fn right_click_text(window: WindowHandle<Root>, cx: &mut TestAppContext, below: f32) {
    let mut visual = VisualTestContext::from_window(window.into(), cx);
    let bar = visual.debug_bounds("close-a.md").unwrap();
    let at = gpui_kit::point(
        bar.left() + gpui_kit::px(200.),
        bar.bottom() + gpui_kit::px(below),
    );
    visual.simulate_mouse_down(at, MouseButton::Right, Modifiers::none());
    visual.simulate_mouse_up(at, MouseButton::Right, Modifiers::none());
    draw(window, cx);
}

#[gpui_kit::test]
#[cfg_attr(windows, ignore = "the system draws this menu: no simulated keys")]
fn menu_of_the_text(cx: &mut TestAppContext) {
    for (mode, below) in [("ctrl-2", 12.), ("ctrl-3", 40.)] {
        let file = TempFile::named("a.md", "abc\n");
        let window = window(cx, &file, true);
        keys(window, cx, mode);
        // On the text selected, which stays so.
        keys(window, cx, "ctrl-a");
        right_click_text(window, cx, below);
        choose(window, cx, 2);
        assert_eq!(clipboard(cx).trim(), "abc", "{mode}");
        right_click_text(window, cx, below);
        choose(window, cx, 1);
        assert_eq!(active_text(window, cx).unwrap().trim(), "", "{mode}");
        // Nothing to cut or copy: the first is "Paste".
        right_click_text(window, cx, below);
        choose(window, cx, 1);
        assert_eq!(active_text(window, cx).unwrap().trim(), "abc", "{mode}");
        // Format, Bold.
        keys(window, cx, "ctrl-a");
        right_click_text(window, cx, below);
        keys(window, cx, "down down down down down down down right enter");
        draw(window, cx);
        assert_eq!(active_text(window, cx).unwrap().trim(), "**abc**", "{mode}");
    }
}

/// Locked: only to copy.
#[gpui_kit::test]
#[cfg_attr(windows, ignore = "the system draws this menu: no simulated keys")]
fn menu_of_the_text_locked(cx: &mut TestAppContext) {
    let file = TempFile::named("a.md", "abc\n");
    let window = window(cx, &file, true);
    keys(window, cx, "ctrl-1");
    right_click_text(window, cx, 40.);
    choose(window, cx, 1);
    right_click_text(window, cx, 40.);
    choose(window, cx, 1);
    assert_eq!(clipboard(cx).trim(), "abc");
}

/// Its address, the last item, only on a link.
#[gpui_kit::test]
#[cfg_attr(windows, ignore = "the system draws this menu: no simulated keys")]
fn menu_of_a_link(cx: &mut TestAppContext) {
    for (mode, below) in [("ctrl-1", 40.), ("ctrl-2", 12.), ("ctrl-3", 40.)] {
        let long = "word ".repeat(12);
        let file = TempFile::named("a.md", &format!("[{long}](u.md)\n\n{long}\n"));
        let window = window(cx, &file, true);
        cx.update(|cx| cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string("none".into())));
        keys(window, cx, mode);
        right_click_text(window, cx, below);
        // Around, from the first to the last.
        keys(window, cx, "up enter");
        assert_eq!(clipboard(cx), "u.md", "{mode}");
    }
}

#[cfg(feature = "file-tree")]
#[gpui_kit::test]
fn menu_of_the_file_tree(cx: &mut TestAppContext) {
    let file = TempFile::named("a.md", "abc\n");
    let window = window(cx, &file, true);
    right_click(window, cx, "tree-a.md");
    choose(window, cx, 3);
    assert_eq!(clipboard(cx), file.0.display().to_string());
    right_click(window, cx, "tree-a.md");
    choose(window, cx, 4);
    assert_eq!(clipboard(cx), "a.md");
    // The keyboard is still in the text.
    keys(window, cx, "ctrl-2");
    right_click(window, cx, "tree-a.md");
    keys(window, cx, "escape");
    cx.simulate_input(window.into(), "x");
    assert_eq!(active_text(window, cx).as_deref(), Some("xabc\n"));
}

/// From the block under the mouse, or the selection if it is there; what
/// was read stops.
#[cfg(all(unix, feature = "speech"))]
#[gpui_kit::test]
fn reading_from_the_menu(cx: &mut TestAppContext) {
    // The reading thread tells the app when it likes.
    cx.executor().allow_parking();
    let file = TempFile::named("a.md", "one\n\ntwo\n\nthree\n");
    let window = window(cx, &file, true);
    cx.update(|cx| cx.global_mut::<Settings>().speech.tts = "exec sleep 60".into());
    let speech = workspace(window, cx).read_with(cx, |ws, _| ws.speech.clone());
    let at = |cx: &mut TestAppContext| speech.read_with(cx, |s, _| s.at());
    keys(window, cx, "ctrl-1");
    // Nothing selected: after "Select All" and "Find…".
    right_click_text(window, cx, 75.);
    choose(window, cx, 3);
    assert_eq!(at(cx), Some(1), "locked");
    right_click_text(window, cx, 40.);
    choose(window, cx, 3);
    assert_eq!(at(cx), Some(0), "again, from another place");
    // The last item.
    for (mode, below) in [("ctrl-3", 75.), ("ctrl-2", 52.)] {
        keys(window, cx, mode);
        right_click_text(window, cx, below);
        keys(window, cx, "up enter");
        draw(window, cx);
        assert_eq!(at(cx), Some(1), "{mode}");
        keys(window, cx, "ctrl-alt-shift-r");
    }
    // The selection: said from its start.
    keys(window, cx, "ctrl-a");
    right_click_text(window, cx, 52.);
    keys(window, cx, "up enter");
    draw(window, cx);
    assert_eq!(at(cx), Some(0));
}

/// Of the place clicked, not of where the cursor was: on the first
/// right-click, "Table" is there, above "Fix All Lint Problems", the last.
#[gpui_kit::test]
#[cfg_attr(windows, ignore = "the system draws this menu: no simulated keys")]
fn menu_of_a_table_in_visual(cx: &mut TestAppContext) {
    let file = TempFile::named("a.md", "| a |\n|---|\n| b |\n\nend\n");
    let window = window(cx, &file, true);
    keys(window, cx, "ctrl-3");
    keys(window, cx, "ctrl-end");
    right_click_text(window, cx, 40.);
    // Insert Row Below.
    keys(window, cx, "up up right down enter");
    draw(window, cx);
    let text = active_text(window, cx).unwrap();
    assert_eq!(text.matches('\n').count(), 6, "{text}");
}
