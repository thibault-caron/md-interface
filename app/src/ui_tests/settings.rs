//! `settings.json` read again.

use gpui_kit::component::ActiveTheme as _;

use super::session::{draw, keys, window};
use super::*;

/// The windows, the lint and the sizes follow; a file that can't be read
/// changes nothing.
#[gpui_kit::test]
fn settings_read_again(cx: &mut TestAppContext) {
    let file = TempFile::new("# A\n\ntwo   \n");
    let settings = file.0.with_file_name("settings.json");
    let window = window(cx, &file, true);
    let save = |cx: &mut TestAppContext, text: &str| {
        std::fs::write(&settings, text).unwrap();
        cx.update(|cx| crate::settings_file::apply(Settings::read(&settings), cx));
        // The lint waits for typing to stop.
        cx.executor()
            .advance_clock(std::time::Duration::from_secs(1));
        draw(window, cx);
        let problems = main_area(window, cx)
            .read_with(cx, |m, cx| m.problem_count().read(cx).count())
            .unwrap_or(0);
        cx.update(|cx| {
            let theme = cx.theme();
            (theme.is_dark(), f32::from(theme.font_size), problems)
        })
    };
    assert_eq!(save(cx, "{}"), (true, 16., 1));
    keys(window, cx, "ctrl-=");
    let all = r#"{ "theme": "light", "ui_font_size": 20, "lint": false }"#;
    assert_eq!(save(cx, all), (false, 20., 0));
    assert_eq!(save(cx, r#"{ "theme": "dark" "#), (false, 20., 0));
    let zoom = cx.update(|cx| cx.global::<Settings>().content_zoom);
    assert_eq!(zoom, 1., "kept");
    let rules = r#"{ "lint": { "rules": { "MD009": false } } }"#;
    assert_eq!(save(cx, rules), (true, 16., 0));
    assert_eq!(save(cx, "{}"), (true, 16., 1));
}

/// The rows of the panels grow with the text in them.
#[cfg(feature = "file-tree")]
#[gpui_kit::test]
fn rows_follow_the_text_size(cx: &mut TestAppContext) {
    let file = TempFile::named("a.md", "a\n");
    let window = window(cx, &file, true);
    for (size, height) in [(16., 22.), (32., 44.)] {
        let settings = Settings {
            ui_font_size: Some(size),
            ..Settings::default()
        };
        cx.update(|cx| crate::settings_file::apply(Ok((settings, Vec::new())), cx));
        draw(window, cx);
        let mut visual = gpui_kit::VisualTestContext::from_window(window.into(), cx);
        let row = visual.debug_bounds("tree-a.md").unwrap();
        assert_eq!(f32::from(row.size.height), height, "{size}");
    }
}

/// What is told at the start goes once the file is fixed, and is not told
/// twice before.
#[gpui_kit::test]
fn warnings_go_once_fixed(cx: &mut TestAppContext) {
    use gpui_kit::component::WindowExt as _;

    let file = TempFile::new("a\n");
    let settings = file.0.with_file_name("settings.json");
    let window = window(cx, &file, true);
    let notes = |cx: &mut TestAppContext, read: Option<&str>| {
        cx.update(|cx| match read {
            None => crate::settings_file::tell(vec!["at the start".into()], cx),
            Some(text) => {
                std::fs::write(&settings, text).unwrap();
                crate::settings_file::apply(Settings::read(&settings), cx)
            }
        });
        for _ in 0..3 {
            cx.executor()
                .advance_clock(std::time::Duration::from_secs(1));
            draw(window, cx);
        }
        cx.update_window(window.into(), |_, window, cx| {
            window.notifications(cx).len()
        })
        .unwrap()
    };
    assert_eq!(notes(cx, None), 1);
    assert_eq!(notes(cx, Some("{ oops")), 1);
    assert_eq!(notes(cx, Some("{}")), 0);
}

/// Beside the scrollbar: every problem, moved by edits, gone with the lint.
#[gpui_kit::test]
fn problems_marked_beside_the_scrollbar(cx: &mut TestAppContext) {
    let file = TempFile::new("# A\n\na   \n\nb\n\nc   \n");
    let window = open(cx, &file);
    let update = |keys: &str, typed: &str, cx: &mut TestAppContext| {
        cx.update_window(window.into(), |_, window, cx| {
            for key in keys.split_whitespace() {
                window.press(key, cx);
            }
            window.draw(cx).clear(cx);
            if !typed.is_empty() {
                window.input(typed, cx);
            }
            window.draw(cx).clear(cx);
        })
        .unwrap();
        cx.run_until_parked();
    };
    let starts = |cx: &mut TestAppContext| -> Vec<usize> {
        let marks = main_area(window, cx).read_with(cx, |m, cx| m.problem_marks(cx));
        marks.iter().map(|range| range.start).collect()
    };
    update("ctrl-2", "", cx);
    assert_eq!(starts(cx), [6, 15]);
    update("ctrl-home end", "bc", cx);
    assert_eq!(starts(cx), [8, 17], "before the next run");
    cx.update(|cx| cx.global_mut::<Settings>().lint.enabled = false);
    cx.run_until_parked();
    assert!(starts(cx).is_empty());
}
