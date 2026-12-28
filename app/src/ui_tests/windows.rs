//! Several windows, one folder each.

use gpui_kit::VisualTestContext;
use mdi_core::UiState;

use crate::instance::Target;

use super::session::{draw, folder, keys, open_folders, window};
use super::*;

fn windows(cx: &mut TestAppContext) -> Vec<WindowHandle<Root>> {
    let windows = cx.windows().into_iter();
    windows.map(|w| w.downcast().unwrap()).collect()
}

/// Clicks the window's close button.
fn close(window: WindowHandle<Root>, cx: &mut TestAppContext) {
    VisualTestContext::from_window(window.into(), cx).simulate_close();
    cx.run_until_parked();
}

fn settled(window: WindowHandle<Root>, cx: &mut TestAppContext) -> bool {
    main_area(window, cx).read_with(cx, |m, _| m.settled)
}

/// `a.txt` and `b.txt`, each in a folder and a window of its own.
fn two(cx: &mut TestAppContext) -> ([TempFile; 2], [WindowHandle<Root>; 2]) {
    let files = ["a.txt", "b.txt"].map(|name| TempFile::named(name, "abc\n"));
    let open = [window(cx, &files[0], true), window(cx, &files[1], true)];
    (files, open)
}

/// `Ctrl+Shift+N` and `Ctrl+Enter` in the recent folders open a window; a
/// folder already open is not opened twice. Closing one leaves the others.
#[gpui_kit::test]
fn open_and_close(cx: &mut TestAppContext) {
    let [a, b, c] = ["a.txt", "b.txt", "c.txt"].map(|name| TempFile::named(name, "abc\n"));
    let [in_a, in_b, in_c] = [&a, &b, &c].map(|f| f.0.parent().unwrap().to_path_buf());
    let first = window(cx, &a, true);
    for key in ["ctrl-shift-n", "ctrl-shift-n", "ctrl-o"] {
        keys(first, cx, key);
        cx.simulate_path_prompt_response(|_| Some(vec![in_b.clone()]));
        draw(first, cx);
        assert_eq!(windows(cx).len(), 2, "{key}");
    }
    assert_eq!(folder(first, cx), in_a);
    let second = windows(cx).into_iter().find(|w| *w != first).unwrap();
    assert_eq!(folder(second, cx), in_b);

    cx.update(|cx| UiState::save_recent(&in_c, true, cx)());
    keys(first, cx, "ctrl-r ctrl-enter");
    assert_eq!(windows(cx).len(), 3);
    let mut open = open_folders(cx);
    open.sort();
    let mut all = [in_a, in_b.clone(), in_c.clone()];
    all.sort();
    assert_eq!(open, all);

    keys(first, cx, "x");
    close(first, cx);
    assert!(cx.has_pending_prompt(), "a.txt is not saved");
    cx.simulate_prompt_answer("Don't Save");
    cx.run_until_parked();
    assert_eq!(windows(cx).len(), 2);
    assert!(!open_folders(cx).contains(&a.0.parent().unwrap().to_path_buf()));
    // Its session is saved, for the next time.
    let again = window(cx, &a, false);
    assert_eq!(active_text(again, cx).as_deref(), Some("abc\n"));
}

/// Quitting asks in each window. What is typed in one meanwhile, after its
/// answer, is asked about too.
#[gpui_kit::test]
fn quit_with_unsaved_files_in_two(cx: &mut TestAppContext) {
    let ([a, b], [first, second]) = two(cx);
    keys(first, cx, "x");
    keys(second, cx, "x");
    keys(second, cx, "ctrl-q");
    cx.simulate_prompt_answer("Save");
    cx.run_until_parked();
    let on_disk = |file: &TempFile| std::fs::read_to_string(&file.0).unwrap();
    assert_eq!(
        (on_disk(&a), on_disk(&b)),
        ("abc\n".into(), "xabc\n".into())
    );
    assert!(settled(second, cx) && !settled(first, cx));
    // The other window asks. Back to this one:
    keys(second, cx, "y");
    cx.simulate_prompt_answer("Don't Save");
    cx.run_until_parked();
    assert!(cx.has_pending_prompt(), "`y` is not saved");
    assert!(!settled(second, cx));
    cx.simulate_prompt_answer("Save");
    cx.run_until_parked();
    assert!(settled(first, cx) && settled(second, cx), "quits");
    assert_eq!(
        (on_disk(&a), on_disk(&b)),
        ("abc\n".into(), "xyabc\n".into())
    );
    assert_eq!(open_folders(cx).len(), 2);
}

/// "Cancel" in one window: none is closed, and quitting asks again.
#[gpui_kit::test]
fn cancel_quitting(cx: &mut TestAppContext) {
    let (_files, [first, second]) = two(cx);
    keys(first, cx, "x");
    keys(second, cx, "x");
    for _ in 0..2 {
        keys(second, cx, "ctrl-q");
        cx.simulate_prompt_answer("Don't Save");
        cx.run_until_parked();
        cx.simulate_prompt_answer("Cancel");
        cx.run_until_parked();
        assert!(!cx.has_pending_prompt());
        assert_eq!(windows(cx).len(), 2);
    }
}

/// `mdi` run again: a file opens in the window of the closest folder it is
/// in, a folder in its window or a new one.
#[gpui_kit::test]
fn asked_by_another_mdi(cx: &mut TestAppContext) {
    let (files, [first, second]) = two(cx);
    let in_a = files[0].0.parent().unwrap().to_path_buf();
    let sub = in_a.join("sub");
    std::fs::create_dir(&sub).unwrap();
    let note = sub.join("c.txt");
    std::fs::write(&note, "in sub").unwrap();
    let mut ask = |folder: Option<&PathBuf>, file: Option<&PathBuf>| {
        let (folder, file) = (folder.cloned(), file.cloned());
        cx.update(|cx| crate::windows::open_target(Target { folder, file }, cx));
        cx.run_until_parked();
        let texts = [first, second].map(|w| active_text(w, cx).unwrap());
        (windows(cx).len(), texts)
    };
    let [abc, in_sub] = ["abc\n", "in sub"].map(String::from);
    let unchanged = [abc.clone(), abc.clone()];
    assert_eq!(ask(None, None), (2, unchanged.clone()));
    assert_eq!(ask(Some(&in_a), None), (2, unchanged));
    let opened = [in_sub, abc];
    assert_eq!(ask(Some(&sub), Some(&note)), (2, opened.clone()));
    // Its own window, now closer to the file.
    assert_eq!(ask(Some(&sub), None), (3, opened.clone()));
    let other = sub.join("d.txt");
    std::fs::write(&other, "d").unwrap();
    assert_eq!(ask(Some(&sub), Some(&other)), (3, opened));
}
