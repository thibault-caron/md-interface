//! Spelling in Source and Visual, with a dictionary of a few words.

use std::path::Path;

use super::menus::choose;
use super::session::{draw, keys, window};
use super::*;
use gpui_kit::{Modifiers, MouseButton, VisualTestContext};

/// Spelling on, in `a.md`'s folder: `dict/en_US`, `words.txt`.
fn spelled(cx: &mut TestAppContext, text: &str) -> (TempFile, WindowHandle<Root>) {
    let file = TempFile::named("a.md", text);
    let folder = file.0.parent().unwrap();
    let dict = folder.join("dict");
    std::fs::create_dir(&dict).unwrap();
    std::fs::write(dict.join("en_US.aff"), "SET UTF-8\nTRY helo\n").unwrap();
    std::fs::write(dict.join("en_US.dic"), "2\nhello\nworld\n").unwrap();
    let words = folder.join("words.txt");
    cx.update(|cx| cx.set_global(main_area::Spelling::new(vec![dict], words)));
    let window = window(cx, &file, true);
    set(window, cx, |s| s.spelling.enabled = true);
    keys(window, cx, "ctrl-2");
    draw(window, cx);
    (file, window)
}

fn set(window: WindowHandle<Root>, cx: &mut TestAppContext, change: fn(&mut Settings)) {
    cx.update(|cx| change(cx.global_mut::<Settings>()));
    cx.run_until_parked();
    draw(window, cx);
}

/// What the editor underlines, from the lint too.
fn told(window: WindowHandle<Root>, cx: &mut TestAppContext) -> Vec<String> {
    main_area(window, cx).read_with(cx, |m, cx| {
        let set = m.active_editor().unwrap().read(cx).diagnostics().unwrap();
        set.iter().map(|d| d.message.to_string()).collect()
    })
}

/// Right of the first line: the cursor goes to its end.
fn right_click_line(window: WindowHandle<Root>, cx: &mut TestAppContext) {
    right_click_at(window, cx, 12.)
}

/// In Visual the line is lower: `below` the tabs.
fn right_click_at(window: WindowHandle<Root>, cx: &mut TestAppContext, below: f32) {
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
fn underlines_unknown_words(cx: &mut TestAppContext) {
    let (_file, window) = spelled(cx, "# Hello wrld\n\n`cde` world\n");
    assert_eq!(told(window, cx), ["Unknown word: wrld"]);
    // Without the lint too; not its problem.
    set(window, cx, |s| s.lint.enabled = false);
    assert_eq!(told(window, cx), ["Unknown word: wrld"]);
    set(window, cx, |s| s.spelling.enabled = false);
    assert!(told(window, cx).is_empty());
}

#[gpui_kit::test]
fn follows_edits(cx: &mut TestAppContext) {
    let (_file, window) = spelled(cx, "# Hello wrld\n");
    keys(window, cx, "ctrl-home");
    keys(window, cx, "enter");
    assert_eq!(told(window, cx).last().unwrap(), "Unknown word: wrld");
    keys(window, cx, "ctrl-end");
    cx.simulate_input(window.into(), "wurld\n");
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
    let told = told(window, cx);
    assert!(told.contains(&"Unknown word: wurld".into()), "{told:?}");
}

/// A guess is never applied by itself.
#[gpui_kit::test]
fn fix_all_leaves_words(cx: &mut TestAppContext) {
    let (_file, window) = spelled(cx, "# Hello wrld\n\nhelo   \n");
    keys(window, cx, "alt-shift-l");
    draw(window, cx);
    assert_eq!(active_text(window, cx).unwrap(), "# Hello wrld\n\nhelo\n");
}

/// One it has no dictionary for: nothing is underlined, and it is told.
#[gpui_kit::test]
fn language_of_the_front_matter(cx: &mut TestAppContext) {
    let (_file, window) = spelled(cx, "---\nlang: xx\n---\n\n# Hello wrld\n");
    assert!(told(window, cx).is_empty());
}

#[gpui_kit::test]
#[cfg_attr(windows, ignore = "the system draws this menu: no simulated keys")]
fn corrects_from_the_menu(cx: &mut TestAppContext) {
    let (_file, window) = spelled(cx, "# world helo\n");
    right_click_line(window, cx);
    choose(window, cx, 1);
    assert_eq!(active_text(window, cx).unwrap(), "# world hello\n");
    cx.run_until_parked();
    assert!(told(window, cx).is_empty());
    keys(window, cx, "ctrl-z");
    assert_eq!(active_text(window, cx).unwrap(), "# world helo\n");
}

#[gpui_kit::test]
#[cfg_attr(windows, ignore = "the system draws this menu: no simulated keys")]
fn adds_to_the_dictionary(cx: &mut TestAppContext) {
    // No suggestion for it: the first item that can be chosen adds it.
    let (file, window) = spelled(cx, "# world zzyzx\n\nzzyzx\n");
    assert_eq!(told(window, cx).len(), 2);
    right_click_line(window, cx);
    choose(window, cx, 1);
    cx.run_until_parked();
    assert!(told(window, cx).is_empty());
    let words: &Path = &file.0.with_file_name("words.txt");
    assert_eq!(std::fs::read_to_string(words).unwrap(), "zzyzx\n");
}

/// The words Visual underlines.
fn underlined(window: WindowHandle<Root>, cx: &mut TestAppContext) -> Vec<String> {
    let text = active_text(window, cx).unwrap();
    main_area(window, cx).read_with(cx, |m, cx| {
        let ranges = m.shown_view().unwrap().read(cx).misspelled();
        ranges.into_iter().map(|r| text[r].to_string()).collect()
    })
}

#[gpui_kit::test]
fn visual_underlines_while_editing(cx: &mut TestAppContext) {
    let (_file, window) = spelled(cx, "Hello **wrld**\n\nwurld\n");
    keys(window, cx, "ctrl-3");
    assert_eq!(underlined(window, cx), ["wrld", "wurld"]);
    // They move with the text at once.
    cx.simulate_input(window.into(), "world ");
    draw(window, cx);
    assert_eq!(underlined(window, cx), ["wrld", "wurld"]);
    // Locked: to read.
    keys(window, cx, "ctrl-1");
    assert!(underlined(window, cx).is_empty());
    keys(window, cx, "ctrl-3");
    set(window, cx, |s| s.spelling.enabled = false);
    assert!(underlined(window, cx).is_empty());
}

/// Beside the word, alone on its line: the column is centered. On the first
/// right-click, before the editor's cursor has followed.
#[gpui_kit::test]
#[cfg_attr(windows, ignore = "the system draws this menu: no simulated keys")]
fn visual_corrects_from_the_menu(cx: &mut TestAppContext) {
    for text in ["helo\n\nx\n", "**helo**\n\nx\n"] {
        let (_file, window) = spelled(cx, text);
        keys(window, cx, "ctrl-3");
        keys(window, cx, "ctrl-end");
        right_click_at(window, cx, 40.);
        choose(window, cx, 1);
        let text = text.replace("helo", "hello");
        assert_eq!(active_text(window, cx).unwrap(), text);
        assert!(underlined(window, cx).is_empty());
    }
}

#[gpui_kit::test]
#[cfg_attr(windows, ignore = "the system draws this menu: no simulated keys")]
fn visual_adds_to_the_dictionary(cx: &mut TestAppContext) {
    let (file, window) = spelled(cx, "zzyzx\n\nzzyzx\n");
    keys(window, cx, "ctrl-3");
    right_click_at(window, cx, 40.);
    choose(window, cx, 1);
    assert!(underlined(window, cx).is_empty());
    let words = file.0.with_file_name("words.txt");
    assert_eq!(std::fs::read_to_string(words).unwrap(), "zzyzx\n");
}

/// The language is guessed; the front matter's goes first.
#[gpui_kit::test]
fn guesses_the_language(cx: &mut TestAppContext) {
    let french = "Ceci est un texte sur le temps, qui était plutôt beau hier. Nous avons marché \
        le long de la rivière avec nos amis, puis nous avons déjeuné dans un petit endroit.\n";
    // No dictionary for it, and nobody asked: not checked in English.
    let (_file, window) = spelled(cx, french);
    let unknown = |told: Vec<String>| told.iter().filter(|t| t.starts_with("Unknown")).count();
    assert_eq!(unknown(told(window, cx)), 0);
    let (_file, window) = spelled(cx, &format!("---\nlang: [en]\n---\n\n{french}"));
    assert!(unknown(told(window, cx)) > 10);
}

/// The menu stays open while another program changes the file.
#[gpui_kit::test]
#[cfg_attr(windows, ignore = "the system draws this menu: no simulated keys")]
fn a_correction_for_a_text_that_changed(cx: &mut TestAppContext) {
    let (_file, window) = spelled(cx, "# world helo\n");
    right_click_line(window, cx);
    // The word's end is inside a `€`.
    let new = "# world €€€\n".to_string();
    let editor = main_area(window, cx).read_with(cx, |m, _| m.active_editor().unwrap().clone());
    cx.update_window(window.into(), |_, window, cx| {
        editor.update(cx, |state, cx| state.set_value(new.clone(), window, cx))
    })
    .unwrap();
    choose(window, cx, 1);
    assert_eq!(active_text(window, cx).unwrap(), new);
}

/// Both are told, and again only after the setting changes.
#[gpui_kit::test]
fn errors_of_the_lint_and_of_the_spelling(cx: &mut TestAppContext) {
    let (file, window) = spelled(cx, "# Hello\n");
    std::fs::write(file.0.with_file_name(".markdownlint.json"), "{ nope").unwrap();
    set(window, cx, |s| s.spelling.languages = vec!["xx".into()]);
    let error = main_area(window, cx).read_with(cx, |m, _| m.error().unwrap().to_string());
    assert!(error.contains("Lint config: "), "{error}");
    assert!(error.contains("no dictionary for “xx”"), "{error}");
}

fn selected(window: WindowHandle<Root>, cx: &mut TestAppContext) -> String {
    let text = active_text(window, cx).unwrap();
    main_area(window, cx).read_with(cx, |m, cx| {
        text[m.active_editor().unwrap().read(cx).selected_range()].to_string()
    })
}

/// The first `F7` takes a word the cursor is right before.
#[gpui_kit::test]
fn from_right_before(cx: &mut TestAppContext) {
    let (_file, window) = spelled(cx, "helo wrld\n");
    keys(window, cx, "ctrl-2 ctrl-home");
    for word in ["helo", "wrld", "helo"] {
        keys(window, cx, "f7");
        draw(window, cx);
        assert_eq!(selected(window, cx), word);
    }
}

/// `F7`, `Ctrl+.`, `Enter`: one word after the other, in both modes.
#[gpui_kit::test]
fn by_the_keyboard(cx: &mut TestAppContext) {
    let wrong = "# world\n\nhelo **wrld** hello\n";
    for mode in ["ctrl-2", "ctrl-3"] {
        let (_file, window) = spelled(cx, wrong);
        keys(window, cx, mode);
        keys(window, cx, "ctrl-home");
        for word in ["helo", "wrld", "helo"] {
            keys(window, cx, "f7");
            draw(window, cx);
            assert_eq!(selected(window, cx), word, "{mode}");
        }
        for word in ["wrld", "helo"] {
            keys(window, cx, "shift-f7");
            draw(window, cx);
            assert_eq!(selected(window, cx), word, "{mode}");
        }
        if cfg!(not(target_os = "linux")) {
            continue;
        }
        keys(window, cx, "ctrl-.");
        draw(window, cx);
        draw(window, cx);
        // The first is chosen.
        keys(window, cx, "enter");
        draw(window, cx);
        let text = active_text(window, cx).unwrap();
        assert_eq!(text, wrong.replace("helo", "hello"), "{mode}");
        // What is typed goes after it, not in its place.
        keys(window, cx, "f7");
        draw(window, cx);
        assert_eq!(selected(window, cx), "wrld", "{mode}");
        keys(window, cx, "ctrl-.");
        draw(window, cx);
        draw(window, cx);
        keys(window, cx, "escape");
        draw(window, cx);
        assert_eq!(active_text(window, cx).unwrap(), text, "{mode}");
        keys(window, cx, "ctrl-z");
        assert_eq!(active_text(window, cx).unwrap(), wrong, "{mode}");
    }
}

/// Without suggestions, `Enter` adds nothing to the dictionary.
#[gpui_kit::test]
#[cfg_attr(not(target_os = "linux"), ignore = "the system draws this menu")]
fn no_word_added_by_mistake(cx: &mut TestAppContext) {
    let (file, window) = spelled(cx, "# world zzyzx\n");
    keys(window, cx, "ctrl-home f7 ctrl-.");
    draw(window, cx);
    draw(window, cx);
    keys(window, cx, "enter");
    draw(window, cx);
    assert!(!file.0.with_file_name("words.txt").exists());
    assert_eq!(active_text(window, cx).unwrap(), "# world zzyzx\n");
}

/// The problem at the cursor, then the word, then the line's problem.
#[gpui_kit::test]
#[cfg_attr(not(target_os = "linux"), ignore = "the system draws this menu")]
fn a_lint_fix_or_a_correction(cx: &mut TestAppContext) {
    let (_file, window) = spelled(cx, "# world\n\nhelo world   \n");
    keys(window, cx, "ctrl-home f7 ctrl-.");
    draw(window, cx);
    draw(window, cx);
    keys(window, cx, "enter");
    draw(window, cx);
    // The lint runs again after a pause.
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
    assert_eq!(
        active_text(window, cx).unwrap(),
        "# world\n\nhello world   \n"
    );
    keys(window, cx, "ctrl-.");
    draw(window, cx);
    assert_eq!(active_text(window, cx).unwrap(), "# world\n\nhello world\n");
}
