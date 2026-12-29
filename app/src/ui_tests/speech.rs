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
    main.read_with(cx, |m, cx| m.spoken(cx).unwrap().texts)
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
