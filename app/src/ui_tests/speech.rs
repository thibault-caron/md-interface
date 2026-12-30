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
    in_main(window, cx, |m, window, cx| m.reads(ix, false, window, cx));
    draw(window, cx);
    place(window, cx)
}

fn place(window: WindowHandle<Root>, cx: &mut TestAppContext) -> (String, usize) {
    main_area(window, cx).read_with(cx, |m, cx| {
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
    // The reading thread tells the app when it likes.
    cx.executor().allow_parking();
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
    // The reading thread tells the app when it likes.
    cx.executor().allow_parking();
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

/// Not what is never said, though selected.
#[gpui_kit::test]
fn a_selection_leaves_out_code(cx: &mut TestAppContext) {
    let (_file, window) = start(cx, "---\nlang: en\n---\n\none\n\n```\ncode\n```\n\ntwo\n");
    for mode in ["ctrl-1", "ctrl-2", "ctrl-3"] {
        keys(window, cx, mode);
        keys(window, cx, "ctrl-a");
        assert_eq!(texts(window, cx), ["one", "two"], "{mode}");
    }
}

/// Read on while another tab is shown: followed again when back.
#[gpui_kit::test]
fn followed_after_another_tab(cx: &mut TestAppContext) {
    let text: String = (0..300).map(|n| format!("para {n}\n\n")).collect();
    let other = TempFile::new("other\n");
    for mode in ["ctrl-1", "ctrl-2"] {
        let (_file, window) = start(cx, &text);
        keys(window, cx, mode);
        read(window, cx);
        reads(1, window, cx);
        open_file(window, cx, &other.0);
        draw(window, cx);
        let main = main_area(window, cx);
        cx.update_window(window.into(), |_, window, cx| {
            main.update(cx, |m, cx| {
                (2..150).for_each(|ix| m.reads(ix, false, window, cx))
            })
        })
        .unwrap();
        keys(window, cx, "ctrl-tab");
        draw(window, cx);
        assert_eq!(place(window, cx), ("para 149".into(), 0), "{mode}");
        let (marked, top) = reads(150, window, cx);
        assert_eq!(marked, "para 150");
        assert!(top > 200, "{mode}: {top}");
    }
}

/// In Source, long lines take several rows (of many heights, for some to end
/// just below the screen): each paragraph is all on screen
/// when it is read.
#[gpui_kit::test]
fn long_lines_are_shown_whole(cx: &mut TestAppContext) {
    let text: String = (0..40)
        .map(|n| format!("para {n} {}\n\n", "word ".repeat(100 + n * 37 % 150)))
        .collect();
    let (_file, window) = start(cx, &text);
    keys(window, cx, "ctrl-2 ctrl-home");
    read(window, cx);
    for ix in 0..30 {
        reads(ix, window, cx);
        let editor = main_area(window, cx).read_with(cx, |m, _| m.active_editor().unwrap().clone());
        editor.read_with(cx, |state, _| {
            let height = f64::from(state.line_height().unwrap().as_f32());
            let top = -state.scroll_y_f64() / height;
            let rows = f64::from(state.input_bounds().size.height.as_f32()) / height;
            let row = |line| state.display_map().buffer_line_to_display_row(line) as f64;
            let (start, end) = (row(2 * ix), row(2 * ix + 1));
            assert!(end - start > 1., "wraps");
            assert!(
                start + 0.1 >= top && end <= top + rows + 0.1,
                "{ix}: {start}..{end}, {top} + {rows}"
            );
        });
    }
}

#[cfg(all(unix, feature = "speech"))]
#[gpui_kit::test]
fn closing_the_tab_ends_it(cx: &mut TestAppContext) {
    // The reading thread tells the app when it likes.
    cx.executor().allow_parking();
    let (_file, window) = start(cx, "one\n\ntwo\n");
    cx.update(|cx| cx.global_mut::<Settings>().speech.tts = "exec sleep 60".into());
    let speech = workspace(window, cx).read_with(cx, |ws, _| ws.speech.clone());
    let other = TempFile::new("other\n");
    keys(window, cx, "ctrl-alt-r");
    open_file(window, cx, &other.0);
    keys(window, cx, "ctrl-w");
    assert!(speech.read_with(cx, |s, _| s.is_reading()), "another tab");
    keys(window, cx, "ctrl-w");
    assert!(!speech.read_with(cx, |s, _| s.is_reading()));
}

/// Dictates where `Ctrl+Alt+D` would, without the microphone.
#[cfg(feature = "speech")]
pub(super) fn pretend(window: WindowHandle<Root>, cx: &mut TestAppContext) {
    let workspace = workspace(window, cx);
    cx.update_window(window.into(), |_, window, cx| {
        let target = workspace.read(cx).dictation_target(window, cx).unwrap();
        let dictation = workspace.read(cx).dictation.clone();
        dictation.update(cx, |d, _| d.pretend(target));
    })
    .unwrap();
}

/// Each phrase at the cursor, corrected, undone at once; the end of what was
/// said goes to its file though another is shown.
#[cfg(feature = "speech")]
#[gpui_kit::test]
fn dictates_in_its_file(cx: &mut TestAppContext) {
    use crate::dictation::State;
    use mdi_speech::Dictated;
    let other = TempFile::new("other\n");
    for mode in ["ctrl-2", "ctrl-3"] {
        let (_file, window) = start(cx, "one\n\nend\n");
        let fixed = vec![("cloud code".to_string(), "Claude Code".to_string())];
        cx.update(|cx| cx.global_mut::<Settings>().speech.corrections = fixed);
        keys(window, cx, mode);
        keys(window, cx, "ctrl-home end");
        let dictation = workspace(window, cx).read_with(cx, |ws, _| ws.dictation.clone());
        let state = |cx: &mut TestAppContext| dictation.read_with(cx, |d, _| d.state());
        let told = |event: Dictated, cx: &mut TestAppContext| {
            cx.update_window(window.into(), |_, window, cx| {
                dictation.update(cx, |d, cx| d.told(event, window, cx))
            })
            .unwrap();
            draw(window, cx);
        };
        pretend(window, cx);
        told(Dictated::Text("With cloud code.".into()), cx);
        told(Dictated::Text("Two.".into()), cx);
        let text = |cx: &mut TestAppContext| active_text(window, cx).unwrap();
        assert_eq!(text(cx), "one With Claude Code. Two.\n\nend\n", "{mode}");
        keys(window, cx, "ctrl-z");
        assert_eq!(text(cx), "one With Claude Code.\n\nend\n", "{mode}");
        assert_eq!(state(cx), Some(State::Listening));
        open_file(window, cx, &other.0);
        draw(window, cx);
        assert_eq!(state(cx), Some(State::Writing), "off: another file");
        told(Dictated::Text("Late.".into()), cx);
        told(Dictated::Done, cx);
        assert_eq!((state(cx), text(cx)), (None, "other\n".into()));
        keys(window, cx, "ctrl-tab");
        assert_eq!(text(cx), "one With Claude Code. Late.\n\nend\n", "{mode}");
    }
}

/// Never the microphone where the text can't go, or with no command.
#[cfg(feature = "speech")]
#[gpui_kit::test]
fn does_not_dictate_when_it_cannot(cx: &mut TestAppContext) {
    let (_file, window) = start(cx, "one\n");
    let dictation = workspace(window, cx).read_with(cx, |ws, _| ws.dictation.clone());
    let off = |cx: &mut TestAppContext| dictation.read_with(cx, |d, _| d.state().is_none());
    keys(window, cx, "ctrl-2 ctrl-alt-d");
    assert!(off(cx), "no command set");
    cx.update(|cx| cx.global_mut::<Settings>().speech.stt = Some("cat".into()));
    keys(window, cx, "ctrl-1 ctrl-alt-d");
    assert!(off(cx), "locked");
}

/// In Visual, as what is typed: on an empty line it does not join the
/// paragraph below; over a selection it takes its place.
#[cfg(feature = "speech")]
#[gpui_kit::test]
fn dictates_a_paragraph_of_its_own(cx: &mut TestAppContext) {
    let say = |window, cx: &mut TestAppContext, said: &str| {
        let main = main_area(window, cx);
        let editor = main.read_with(cx, |m, _| m.takes_dictation().unwrap());
        in_main(window, cx, |m, window, cx| {
            m.insert_dictated(editor, said, window, cx)
        });
        draw(window, cx);
        active_text(window, cx).unwrap()
    };
    let (_file, window) = start(cx, "one\n\ntwo\n");
    keys(window, cx, "ctrl-3 ctrl-home end enter");
    let before = active_text(window, cx).unwrap();
    assert_eq!(say(window, cx, "Said."), "one\n\nSaid.\n\ntwo\n");
    assert_eq!(say(window, cx, "More."), "one\n\nSaid. More.\n\ntwo\n");
    keys(window, cx, "ctrl-z");
    assert_eq!(active_text(window, cx).unwrap(), "one\n\nSaid.\n\ntwo\n");
    keys(window, cx, "ctrl-z");
    assert_eq!(active_text(window, cx).unwrap(), before);
    keys(window, cx, "ctrl-home shift-end");
    assert!(say(window, cx, "First.").starts_with("First.\n\n"));
}

/// The command may never answer: the key again cancels.
#[cfg(feature = "speech")]
#[gpui_kit::test]
fn dictation_is_cancelled(cx: &mut TestAppContext) {
    use crate::dictation::State;
    let (_file, window) = start(cx, "one\n");
    keys(window, cx, "ctrl-2");
    pretend(window, cx);
    let dictation = workspace(window, cx).read_with(cx, |ws, _| ws.dictation.clone());
    let state = |cx: &mut TestAppContext| dictation.read_with(cx, |d, _| d.state());
    keys(window, cx, "ctrl-alt-d");
    assert_eq!(state(cx), Some(State::Writing));
    keys(window, cx, "ctrl-alt-d");
    assert_eq!(state(cx), None);
    // The button too.
    pretend(window, cx);
    for left in [Some(State::Writing), None] {
        draw(window, cx);
        let mut view = gpui_kit::VisualTestContext::from_window(window.into(), cx);
        let at = view.debug_bounds("dictate").unwrap().center();
        view.simulate_click(at, gpui_kit::Modifiers::none());
        assert_eq!(state(cx), left);
    }
}
