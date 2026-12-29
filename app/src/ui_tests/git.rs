//! The git panel, on a real repository.

use std::path::Path;
use std::time::Duration;

use gpui_kit::{Modifiers, VisualTestContext};

use super::session::{draw, keys, window};
use super::*;

fn git(folder: &Path, args: &[&str]) -> String {
    let mut command = std::process::Command::new("git");
    let output = command.current_dir(folder).args(args).output().unwrap();
    assert!(output.status.success(), "{output:?}");
    String::from_utf8(output.stdout).unwrap().trim().to_string()
}

/// A repository with `a.md`, not staged.
fn repository() -> TempFile {
    let file = TempFile::named("a.md", "# A\n");
    let folder = file.0.parent().unwrap();
    git(folder, &["init", "--quiet"]);
    for (key, value) in [
        ("user.name", "Test"),
        ("user.email", "test@example.com"),
        ("commit.gpgsign", "false"),
        ("core.hooksPath", ".git/hooks"),
    ] {
        git(folder, &["config", key, value]);
    }
    // Where the test app keeps its state.
    std::fs::write(folder.join(".git/info/exclude"), ".state\n").unwrap();
    file
}

fn files(window: WindowHandle<Root>, cx: &mut TestAppContext) -> [Vec<String>; 2] {
    let workspace = workspace(window, cx);
    workspace.read_with(cx, |ws, cx| ws.git.read(cx).files())
}

fn click(window: WindowHandle<Root>, cx: &mut TestAppContext, what: &'static str) {
    let mut visual = VisualTestContext::from_window(window.into(), cx);
    let at = visual.debug_bounds(what).unwrap().center();
    visual.simulate_click(at, Modifiers::none());
    draw(window, cx);
}

#[gpui_kit::test]
fn stage_and_commit(cx: &mut TestAppContext) {
    let file = repository();
    let folder = file.0.parent().unwrap();
    let window = window(cx, &file, true);
    assert!(
        files(window, cx).concat().is_empty(),
        "nothing while hidden"
    );
    keys(window, cx, "ctrl-shift-g");
    let a = || vec!["a.md".to_string()];
    assert_eq!(files(window, cx), [vec![], a()]);

    // A file from another program.
    std::fs::write(folder.join("b.md"), "b\n").unwrap();
    cx.executor().advance_clock(Duration::from_secs(60));
    draw(window, cx);
    assert_eq!(files(window, cx)[1], ["a.md", "b.md"]);

    click(window, cx, "changed-Some(0)");
    assert_eq!(files(window, cx), [a(), vec!["b.md".to_string()]]);
    click(window, cx, "staged-Some(0)");
    assert!(files(window, cx)[0].is_empty());
    click(window, cx, "changed-None");
    assert_eq!(files(window, cx)[0], ["a.md", "b.md"]);
    click(window, cx, "staged-Some(1)");

    // The panel's key gave the keyboard to the message.
    keys(window, cx, "ctrl-enter");
    assert_eq!(files(window, cx)[0], a(), "no message, no commit");
    cx.simulate_input(window.into(), "Add a");
    keys(window, cx, "ctrl-enter");
    assert_eq!(
        git(folder, &["log", "--format=%s", "--name-only"]),
        "Add a\n\na.md"
    );
    assert_eq!(files(window, cx), [vec![], vec!["b.md".to_string()]]);
    let ws = workspace(window, cx);
    ws.read_with(cx, |ws, cx| assert_eq!(ws.git.read(cx).message(cx), ""));

    // Escape hides the panel; the keyboard is back in the file.
    keys(window, cx, "escape");
    ws.read_with(cx, |ws, cx| assert!(!ws.right.read(cx).is_open()));
    keys(window, cx, "ctrl-2 ctrl-end");
    cx.simulate_input(window.into(), "more");
    assert_eq!(active_text(window, cx).unwrap(), "# A\nmore");
}
