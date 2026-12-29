//! Reading aloud: what is read, and the keys. Without sound: the sound card
//! is only opened once an engine has made some.

use super::session::{draw, keys};
use super::*;

fn start(cx: &mut TestAppContext, text: &str) -> (TempFile, WindowHandle<Root>) {
    let file = TempFile::new(text);
    let window = open(cx, &file);
    draw(window, cx);
    (file, window)
}

fn texts(window: WindowHandle<Root>, cx: &mut TestAppContext) -> Vec<String> {
    let main = main_area(window, cx);
    let spoken = main.read_with(cx, |m, cx| m.spoken(cx).unwrap());
    spoken.texts[spoken.first..].to_vec()
}

#[gpui_kit::test]
fn from_the_cursor_or_the_selection(cx: &mut TestAppContext) {
    let (_file, window) = start(cx, "# A\n\none **two**\n\nend\n");
    assert_eq!(
        texts(window, cx),
        ["A", "one two", "end"],
        "locked: the top"
    );
    keys(window, cx, "ctrl-a");
    assert_eq!(texts(window, cx), ["A", "one two", "end"]);
    keys(window, cx, "ctrl-2 ctrl-home down down");
    assert_eq!(texts(window, cx), ["one two", "end"]);
    keys(window, cx, "shift-end");
    assert_eq!(texts(window, cx), ["one two"]);
    keys(window, cx, "ctrl-3 ctrl-end");
    assert_eq!(texts(window, cx), ["end"]);
    keys(window, cx, "shift-home");
    assert_eq!(texts(window, cx), ["end"]);
}

/// Starts "reading" without an engine, at the first text.
fn read(window: WindowHandle<Root>, cx: &mut TestAppContext) {
    let main = main_area(window, cx);
    main.update(cx, |m, cx| {
        let spoken = m.spoken(cx).unwrap();
        m.set_reading(Some(spoken.places), cx);
    });
    reads(0, window, cx);
}

/// The reading comes to text `ix`. Then: what is marked, the row at the top.
fn reads(ix: usize, window: WindowHandle<Root>, cx: &mut TestAppContext) -> (String, usize) {
    let main = main_area(window, cx);
    cx.update_window(window.into(), |_, window, cx| {
        main.update(cx, |m, cx| m.reads(ix, false, window, cx))
    })
    .unwrap();
    draw(window, cx);
    main.read_with(cx, |m, cx| {
        let marked = m.marked_as_read(cx).unwrap();
        (marked.trim().to_string(), m.session(cx).0[0].top)
    })
}

/// It scrolls as the reading goes on, in each mode, but not once the user
/// has scrolled away.
#[gpui_kit::test]
fn the_block_read_is_followed(cx: &mut TestAppContext) {
    let text: String = (0..300).map(|n| format!("para {n}\n\n")).collect();
    for mode in ["ctrl-1", "ctrl-2", "ctrl-3"] {
        let (_file, window) = start(cx, &text);
        keys(window, cx, mode);
        read(window, cx);
        assert_eq!(reads(1, window, cx), ("para 1".into(), 0), "{mode}");
        // Row by row, as when reading.
        for ix in 2..100 {
            reads(ix, window, cx);
        }
        let (marked, top) = reads(100, window, cx);
        assert_eq!(marked, "para 100", "{mode}");
        assert!((150..=200).contains(&top), "{mode}: {top}");
        // Away from it: the view stays.
        keys(window, cx, "ctrl-home");
        if mode != "ctrl-1" {
            draw(window, cx);
        }
        let (marked, top) = reads(101, window, cx);
        assert_eq!((marked.as_str(), top), ("para 101", 0), "{mode}");
    }
}

/// Edits above move the mark with its text; the end takes it away.
#[gpui_kit::test]
fn the_mark_follows_the_edits(cx: &mut TestAppContext) {
    let (_file, window) = start(cx, "one\n\ntwo\n\nthree\n");
    keys(window, cx, "ctrl-2 ctrl-home");
    read(window, cx);
    assert_eq!(reads(1, window, cx).0, "two");
    cx.simulate_input(window.into(), "new ");
    keys(window, cx, "enter enter");
    assert_eq!(reads(1, window, cx).0, "two");
    assert_eq!(reads(2, window, cx).0, "three");
    let main = main_area(window, cx);
    main.update(cx, |m, cx| m.set_reading(None, cx));
    assert!(main.read_with(cx, |m, cx| m.marked_as_read(cx)).is_none());
}

#[cfg(all(unix, feature = "speech"))]
#[gpui_kit::test]
fn the_keys_start_and_stop_it(cx: &mut TestAppContext) {
    let (_file, window) = start(cx, "one\n");
    let speech = workspace(window, cx).read_with(cx, |ws, _| ws.speech.clone());
    let reads = |cx: &mut TestAppContext| speech.read_with(cx, |s, _| s.is_reading());
    let set = |tts: &str, cx: &mut TestAppContext| {
        cx.update(|cx| cx.global_mut::<Settings>().speech.tts = tts.into())
    };
    set("exec sleep 60", cx);
    keys(window, cx, "ctrl-alt-r");
    assert!(reads(cx));
    keys(window, cx, "ctrl-alt-r");
    assert!(reads(cx), "paused");
    keys(window, cx, "ctrl-alt-shift-r");
    assert!(!reads(cx));
    // One that fails ends it.
    set("exit 1", cx);
    cx.executor().allow_parking();
    keys(window, cx, "ctrl-alt-r");
    for _ in 0..200 {
        if !reads(cx) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
        draw(window, cx);
    }
    assert!(!reads(cx));
}

/// To the paragraphs before where it started too; shown at once.
#[cfg(all(unix, feature = "speech"))]
#[gpui_kit::test]
fn the_keys_go_from_one_to_the_next(cx: &mut TestAppContext) {
    let (_file, window) = start(cx, "one\n\ntwo\n\nthree\n");
    cx.update(|cx| cx.global_mut::<Settings>().speech.tts = "exec sleep 60".into());
    let speech = workspace(window, cx).read_with(cx, |ws, _| ws.speech.clone());
    let main = main_area(window, cx);
    keys(window, cx, "ctrl-alt-n");
    assert_eq!(speech.read_with(cx, |s, _| s.at()), None, "not reading");
    keys(window, cx, "ctrl-2 ctrl-home down down ctrl-alt-r");
    assert_eq!(speech.read_with(cx, |s, _| s.at()), Some(1));
    for (key, at, text) in [
        ("ctrl-alt-n", 2, "three"),
        ("ctrl-alt-n", 2, "three"),
        ("ctrl-alt-p", 1, "two"),
        ("ctrl-alt-p", 0, "one"),
        ("ctrl-alt-p", 0, "one"),
    ] {
        keys(window, cx, key);
        assert_eq!(speech.read_with(cx, |s, _| s.at()), Some(at), "{key}");
        let marked = main.read_with(cx, |m, cx| m.marked_as_read(cx)).unwrap();
        assert_eq!(marked.trim(), text);
    }
    keys(window, cx, "ctrl-alt-shift-r");
}
