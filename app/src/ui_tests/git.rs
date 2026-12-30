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
        // On by default on Windows: `\r\n` in the files it writes.
        ("core.autocrlf", "false"),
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

// The outline is in front of the panel until its key.
#[cfg(feature = "outline")]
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

    click(window, cx, "changed-a.md");
    assert_eq!(files(window, cx), [a(), vec!["b.md".to_string()]]);
    click(window, cx, "staged-a.md");
    assert!(files(window, cx)[0].is_empty());
    click(window, cx, "changed-all");
    assert_eq!(files(window, cx)[0], ["a.md", "b.md"]);
    click(window, cx, "staged-b.md");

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

/// A click on a file shows its changes, over the tabs, until a tab is shown.
#[gpui_kit::test]
fn a_diff(cx: &mut TestAppContext) {
    let file = repository();
    let folder = file.0.parent().unwrap();
    git(folder, &["add", "a.md"]);
    git(folder, &["commit", "--quiet", "-m", "First"]);
    std::fs::write(&file.0, "# A\nmore\n").unwrap();
    std::fs::create_dir_all(folder.join("notes/deep")).unwrap();
    std::fs::write(folder.join("notes/deep/b.md"), "b\n").unwrap();
    let window = window(cx, &file, true);
    keys(window, cx, "ctrl-shift-g");
    let ws = workspace(window, cx);
    let diff = |cx: &mut TestAppContext| ws.read_with(cx, |ws, cx| ws.git.read(cx).diff(cx));
    let guest = |cx: &mut TestAppContext| ws.read_with(cx, |ws, cx| ws.main.read(cx).guest_title());
    click(window, cx, "open-a.md");
    assert_eq!(diff(cx).unwrap(), " # A\n+more\n");
    assert_eq!(guest(cx).unwrap(), "a.md (diff)");

    // It follows the file.
    std::fs::write(&file.0, "# B\n").unwrap();
    cx.executor().advance_clock(Duration::from_secs(60));
    draw(window, cx);
    assert_eq!(diff(cx).unwrap(), "-# A\n+# B\n");

    // `Ctrl+W` closes the diff, not the tab.
    keys(window, cx, "ctrl-w");
    assert_eq!((guest(cx), diff(cx)), (None, None));
    assert!(active_text(window, cx).is_some());

    // `Escape` too, and the keyboard goes back to the tab.
    click(window, cx, "open-notes/deep/b.md");
    assert_eq!(diff(cx).unwrap(), "+b\n");
    keys(window, cx, "pagedown escape");
    assert_eq!(guest(cx), None);
    keys(window, cx, "ctrl-2 ctrl-end");
    cx.simulate_input(window.into(), "typed");
    assert!(active_text(window, cx).unwrap().ends_with("typed"));

    // A whole folder.
    keys(window, cx, "ctrl-shift-g");
    click(window, cx, "changed-notes/deep/");
    assert_eq!(files(window, cx)[0], ["notes/deep/b.md"]);
}

/// The commit button's tooltip can be drawn: a key context GPUI can't read
/// made the app crash.
#[gpui_kit::test]
fn commit_tooltip(cx: &mut TestAppContext) {
    let file = repository();
    let window = window(cx, &file, true);
    keys(window, cx, "ctrl-shift-g");
    click(window, cx, "changed-all");
    cx.simulate_input(window.into(), "Message");
    draw(window, cx);
    let mut visual = VisualTestContext::from_window(window.into(), cx);
    let at = visual.debug_bounds("git-commit").unwrap().center();
    visual.simulate_mouse_move(at, None, Modifiers::none());
    cx.executor().advance_clock(Duration::from_secs(2));
    draw(window, cx);
}

/// A file staged elsewhere since the list was read is not committed unseen;
/// a repository inside this one is not staged with the rest.
#[gpui_kit::test]
fn only_what_is_shown(cx: &mut TestAppContext) {
    let file = repository();
    let folder = file.0.parent().unwrap();
    std::fs::create_dir_all(folder.join("inner")).unwrap();
    git(&folder.join("inner"), &["init", "--quiet"]);
    std::fs::write(folder.join("inner/x.md"), "x\n").unwrap();
    let window = window(cx, &file, true);
    keys(window, cx, "ctrl-shift-g");
    click(window, cx, "changed-all");
    let [a, inner] = ["a.md", "inner/"].map(|name| vec![name.to_string()]);
    assert_eq!(files(window, cx), [a, inner]);

    std::fs::write(folder.join("secret.md"), "s\n").unwrap();
    git(folder, &["add", "secret.md"]);
    keys(window, cx, "ctrl-shift-g ctrl-shift-g");
    let message = |cx: &mut TestAppContext| {
        let ws = workspace(window, cx);
        ws.read_with(cx, |ws, cx| ws.git.read(cx).message(cx))
    };
    std::fs::write(folder.join("secret.md"), "s2\n").unwrap();
    git(folder, &["add", "secret.md"]);
    cx.simulate_input(window.into(), "Message");
    keys(window, cx, "ctrl-enter");
    assert_eq!(message(cx), "Message", "refused");
    // Now shown: the same again commits.
    assert_eq!(files(window, cx)[0], ["a.md", "secret.md"]);
    keys(window, cx, "ctrl-enter");
    assert_eq!(message(cx), "");
    assert_eq!(git(folder, &["show", "HEAD:secret.md"]), "s2");
}

/// A click on the diff's own tab leaves the keyboard in the diff.
#[gpui_kit::test]
fn the_tab_of_a_diff(cx: &mut TestAppContext) {
    let file = repository();
    let window = window(cx, &file, true);
    keys(window, cx, "ctrl-2 ctrl-end ctrl-shift-g");
    let ws = workspace(window, cx);
    let guest = |cx: &mut TestAppContext| ws.read_with(cx, |ws, cx| ws.main.read(cx).guest_title());
    let typed = |cx: &mut TestAppContext, text: &str| {
        cx.simulate_input(window.into(), text);
        active_text(window, cx).unwrap().ends_with(text)
    };
    for close in ["ctrl-w", "escape"] {
        click(window, cx, "open-a.md");
        click(window, cx, "guest-tab");
        assert!(guest(cx).is_some());
        keys(window, cx, close);
        assert_eq!(guest(cx), None, "{close}");
        assert!(typed(cx, close), "the keyboard is in the file");
    }

    // Its `×`.
    click(window, cx, "open-a.md");
    let title = guest(cx).unwrap();
    click(window, cx, format!("close-{title}").leak());
    assert_eq!(guest(cx), None);
    assert!(typed(cx, "cross"), "the keyboard is in the file");

    // The button pressed on the tab, released elsewhere: not a click.
    click(window, cx, "open-a.md");
    let mut visual = VisualTestContext::from_window(window.into(), cx);
    let at = visual.debug_bounds("guest-tab").unwrap().center();
    let left = gpui_kit::MouseButton::Left;
    visual.simulate_mouse_down(at, left, Modifiers::none());
    let below = at + gpui_kit::point(gpui_kit::px(0.), gpui_kit::px(200.));
    visual.simulate_mouse_up(below, left, Modifiers::none());
    draw(window, cx);
    keys(window, cx, "ctrl-w");
    assert_eq!(guest(cx), None);
    assert!(typed(cx, "last"));
}

/// The repository goes away while a message is typed: the keys still work.
#[gpui_kit::test]
fn no_repository_any_more(cx: &mut TestAppContext) {
    let file = repository();
    let window = window(cx, &file, true);
    let ws = workspace(window, cx);
    let shown = |cx: &mut TestAppContext| ws.read_with(cx, |ws, cx| ws.right.read(cx).is_open());
    keys(window, cx, "ctrl-2 ctrl-end");
    for close in ["ctrl-shift-g", "escape"] {
        let folder = file.0.parent().unwrap();
        git(folder, &["init", "--quiet"]);
        keys(window, cx, "ctrl-shift-g");
        cx.simulate_input(window.into(), "Message");
        std::fs::remove_dir_all(folder.join(".git")).unwrap();
        cx.executor().advance_clock(Duration::from_secs(60));
        draw(window, cx);
        assert!(shown(cx));
        keys(window, cx, close);
        assert!(!shown(cx), "{close}");
        cx.simulate_input(window.into(), close);
        assert!(active_text(window, cx).unwrap().ends_with(close));
    }
}

/// The tab under a diff is not locked, nor unlocked, unseen.
#[gpui_kit::test]
fn the_lock_under_a_diff(cx: &mut TestAppContext) {
    let file = repository();
    let window = window(cx, &file, true);
    keys(window, cx, "ctrl-3 ctrl-shift-l ctrl-shift-g");
    click(window, cx, "open-a.md");
    keys(window, cx, "ctrl-shift-l escape");
    cx.simulate_input(window.into(), "x");
    assert_eq!(active_text(window, cx).unwrap(), "# A\n");
    keys(window, cx, "ctrl-shift-l");
    cx.simulate_input(window.into(), "x");
    assert_ne!(active_text(window, cx).unwrap(), "# A\n");
}

/// Solved with our own text: no change, but a merge to commit.
#[gpui_kit::test]
fn a_merge_without_changes(cx: &mut TestAppContext) {
    let file = repository();
    let folder = file.0.parent().unwrap();
    let commit = |text: &str| {
        std::fs::write(&file.0, text).unwrap();
        git(folder, &["add", "a.md"]);
        git(folder, &["commit", "--quiet", "--message", text]);
    };
    commit("one\n");
    git(folder, &["checkout", "--quiet", "-b", "ours"]);
    git(folder, &["checkout", "--quiet", "-b", "theirs"]);
    commit("two\n");
    git(folder, &["checkout", "--quiet", "ours"]);
    commit("three\n");
    let mut merge = std::process::Command::new("git");
    merge.current_dir(folder).args(["merge", "theirs"]);
    assert!(!merge.output().unwrap().status.success());
    let window = window(cx, &file, true);
    keys(window, cx, "ctrl-shift-g");
    cx.simulate_input(window.into(), "Merge");
    let parents = || {
        git(folder, &["log", "-1", "--format=%P"])
            .split(' ')
            .count()
    };
    keys(window, cx, "ctrl-enter");
    assert_eq!(parents(), 1, "not with a conflict");
    std::fs::write(&file.0, "three\n").unwrap();
    click(window, cx, "changed-a.md");
    assert!(files(window, cx).concat().is_empty());
    keys(window, cx, "ctrl-enter");
    assert_eq!(parents(), 2);
}

/// The History tab: the commits, one shown in the main area, the keyboard.
#[gpui_kit::test]
fn history(cx: &mut TestAppContext) {
    let file = repository();
    let folder = file.0.parent().unwrap();
    let window = window(cx, &file, true);
    keys(window, cx, "ctrl-2 ctrl-end ctrl-shift-g");
    let ws = workspace(window, cx);
    let commits = |cx: &mut TestAppContext| ws.read_with(cx, |ws, cx| ws.git.read(cx).commits());
    let shown = |cx: &mut TestAppContext| {
        ws.read_with(cx, |ws, cx| {
            let guest = ws.main.read(cx).guest_title();
            guest.and_then(|_| ws.git.read(cx).commit_shown(cx))
        })
    };
    click(window, cx, "History");
    assert!(commits(cx).is_empty(), "none yet");

    // Made while it is shown, as from the terminal.
    git(folder, &["add", "a.md"]);
    git(folder, &["commit", "--quiet", "-m", "First\n\nWhy."]);
    std::fs::write(folder.join("b.md"), "b\n").unwrap();
    std::fs::write(&file.0, "# B\n").unwrap();
    git(folder, &["add", "a.md", "b.md"]);
    git(folder, &["commit", "--quiet", "-m", "Second"]);
    cx.executor().advance_clock(Duration::from_secs(60));
    draw(window, cx);
    assert_eq!(commits(cx), ["Second", "First"]);

    click(window, cx, "commit-0");
    let second = "Second\n\n== a.md\n-# A\n+# B\n== b.md\n+b\n";
    assert_eq!(shown(cx).as_deref(), Some(second));
    // `Escape` goes back to the file; the tab stays for the next time.
    keys(window, cx, "pagedown escape");
    assert_eq!(shown(cx), None);
    keys(window, cx, "ctrl-shift-g down enter");
    let first = "First\nWhy.\n== a.md\n+# A\n";
    assert_eq!(shown(cx).as_deref(), Some(first));
    // Its message: the first line, all of it, the first line.
    for open in [true, false] {
        click(window, cx, "commit-message");
        let shown = ws.read_with(cx, |ws, cx| ws.git.read(cx).message_open(cx));
        assert_eq!(shown, open);
    }
    keys(window, cx, "ctrl-w");

    // Hidden with its key or `Escape`: the file has the keyboard.
    for close in ["ctrl-shift-g", "escape"] {
        keys(window, cx, "ctrl-shift-g");
        keys(window, cx, close);
        cx.simulate_input(window.into(), close);
        assert!(active_text(window, cx).unwrap().ends_with(close));
    }

    // The message begun is still there in the other tab.
    keys(window, cx, "ctrl-shift-g");
    click(window, cx, "Changes");
    cx.simulate_input(window.into(), "Mess");
    click(window, cx, "History");
    click(window, cx, "Changes");
    cx.simulate_input(window.into(), "age");
    let message = ws.read_with(cx, |ws, cx| ws.git.read(cx).message(cx));
    assert_eq!(message, "Message");

    // The repository goes away: the keys still work.
    click(window, cx, "History");
    std::fs::remove_dir_all(folder.join(".git")).unwrap();
    cx.executor().advance_clock(Duration::from_secs(60));
    draw(window, cx);
    keys(window, cx, "escape");
    cx.simulate_input(window.into(), "typed");
    assert!(active_text(window, cx).unwrap().ends_with("typed"));
}

/// More commits are read as the list is scrolled.
#[gpui_kit::test]
fn a_long_history(cx: &mut TestAppContext) {
    let file = repository();
    let folder = file.0.parent().unwrap();
    let mut import = String::new();
    for n in 1..=450 {
        import += &format!(
            "commit refs/heads/long\ncommitter T <t@example.com> {} +0000\ndata <<E\nc{n}\nE\n",
            1_700_000_000 + n
        );
    }
    let path = folder.join(".git/import");
    std::fs::write(&path, import).unwrap();
    let mut command = std::process::Command::new("git");
    command.current_dir(folder).args(["fast-import", "--quiet"]);
    command.stdin(std::fs::File::open(path).unwrap());
    assert!(command.status().unwrap().success());
    git(folder, &["checkout", "--quiet", "long"]);

    let window = window(cx, &file, true);
    keys(window, cx, "ctrl-shift-g");
    click(window, cx, "History");
    let ws = workspace(window, cx);
    let commits = |cx: &mut TestAppContext| ws.read_with(cx, |ws, cx| ws.git.read(cx).commits());
    assert_eq!(commits(cx).len(), 200);
    for _ in 0..449 {
        cx.simulate_keystrokes(window.into(), "down");
    }
    draw(window, cx);
    for _ in 0..449 {
        cx.simulate_keystrokes(window.into(), "down");
    }
    draw(window, cx);
    let all = commits(cx);
    assert_eq!((all.len(), &*all[0], &*all[449]), (450, "c450", "c1"));
}

/// Publish, push, fetch and pull, from the panel's buttons.
#[gpui_kit::test]
fn push_and_pull(cx: &mut TestAppContext) {
    let file = repository();
    let folder = file.0.parent().unwrap();
    let commit = |folder: &Path, text: &str| {
        std::fs::write(folder.join("a.md"), text).unwrap();
        git(folder, &["add", "a.md"]);
        git(folder, &["commit", "--quiet", "--message", text]);
    };
    commit(folder, "one\n");
    let elsewhere = TempFile::named("x", "");
    let elsewhere = elsewhere.0.parent().unwrap();
    git(elsewhere, &["init", "--quiet", "--bare", "up"]);
    let up = elsewhere.join("up").display().to_string();
    let window = window(cx, &file, true);
    keys(window, cx, "ctrl-shift-g");
    let ws = workspace(window, cx);
    let said = |cx: &mut TestAppContext| {
        let said = ws.read_with(cx, |ws, cx| ws.git.read(cx).said());
        said.map(|said| said.to_string()).unwrap_or_default()
    };
    click(window, cx, "git-push");
    assert!(said(cx).contains("git remote add"), "{}", said(cx));

    git(folder, &["remote", "add", "origin", &up]);
    cx.executor().advance_clock(Duration::from_secs(60));
    draw(window, cx);
    let branch = git(folder, &["branch", "--show-current"]);
    let refs = |cx: &mut TestAppContext| ws.read_with(cx, |ws, cx| ws.git.read(cx).last_refs());
    click(window, cx, "History");
    assert_eq!(refs(cx), [&*branch]);
    click(window, cx, "git-push");
    assert_eq!(said(cx), "Pushed");
    assert_eq!(refs(cx), [&*branch, &format!("origin/{branch}")]);
    // Made elsewhere: seen when the tab is shown again.
    git(folder, &["tag", "v1"]);
    click(window, cx, "Changes");
    click(window, cx, "History");
    assert!(refs(cx).contains(&"v1".to_string()));
    click(window, cx, "Changes");
    // One going on: the window knows it, to ask before it closes.
    commit(folder, "one more\n");
    cx.executor().advance_clock(Duration::from_secs(60));
    draw(window, cx);
    cx.update(|cx| {
        let git = ws.read(cx).git.clone();
        git.update(cx, |git, cx| git.push(cx));
        assert_eq!(ws.read(cx).running(cx), ["git push"]);
        git.read(cx).stop();
    });
    draw(window, cx);
    assert_eq!(said(cx), "Stopped");
    assert!(ws.read_with(cx, |ws, cx| ws.running(cx).is_empty()));
    click(window, cx, "git-push");
    assert_eq!(said(cx), "Pushed");
    // Nothing to push: not enabled.
    click(window, cx, "git-fetch");
    click(window, cx, "git-push");
    assert_eq!(said(cx), "Fetched: nothing new to pull");

    // Someone else, then us; also from the other tab.
    let branch = git(folder, &["branch", "--show-current"]);
    git(
        elsewhere,
        &["clone", "--quiet", "--branch", &branch, &up, "b"],
    );
    let other = elsewhere.join("b");
    for (key, value) in [("user.name", "B"), ("user.email", "b@example.com")] {
        git(&other, &["config", key, value]);
    }
    git(&other, &["config", "commit.gpgsign", "false"]);
    commit(&other, "two\n");
    git(&other, &["push", "--quiet"]);
    click(window, cx, "History");
    click(window, cx, "git-fetch");
    assert_eq!(said(cx), "Fetched: 1 commit to pull");
    click(window, cx, "git-pull");
    assert_eq!(said(cx), "Pulled");
    let commits = ws.read_with(cx, |ws, cx| ws.git.read(cx).commits());
    assert_eq!(commits, ["two", "one more", "one"]);
    assert_eq!(std::fs::read_to_string(&file.0).unwrap(), "two\n");
}

/// Discarding asks, then the open file shows what was put back.
#[gpui_kit::test]
fn discarding(cx: &mut TestAppContext) {
    let file = repository();
    let folder = file.0.parent().unwrap();
    git(folder, &["add", "a.md"]);
    git(folder, &["commit", "--quiet", "--message", "one"]);
    std::fs::write(&file.0, "# Changed\n").unwrap();
    std::fs::create_dir(folder.join("n")).unwrap();
    std::fs::write(folder.join("n/new.md"), "new\n").unwrap();
    let window = window(cx, &file, true);
    keys(window, cx, "ctrl-2 ctrl-shift-g");
    let ws = workspace(window, cx);
    ws.update(cx, |ws, cx| {
        ws.git.update(cx, |git, _| {
            // Into `.git`, where they are not listed.
            git.to_trash = |path| {
                let mut folder = path.parent().unwrap();
                while !folder.join(".git").exists() {
                    folder = folder.parent().unwrap();
                }
                let to = folder.join(".git").join(path.file_name().unwrap());
                std::fs::rename(path, to).map_err(|err| err.to_string())
            }
        })
    });
    // Told to the main area, so that leaving waits.
    let writes = std::rc::Rc::new(std::cell::Cell::new(0));
    let count = writes.clone();
    cx.update(|cx| {
        let git = ws.read(cx).git.clone();
        let count =
            move |_, _: &mdi_core::Writing, _: &mut gpui_kit::App| count.set(count.get() + 1);
        cx.subscribe(&git, count).detach();
    });
    // The button shows with the mouse on its row.
    let ask = |cx: &mut TestAppContext, what: &'static str| {
        let mut visual = VisualTestContext::from_window(window.into(), cx);
        let at = visual.debug_bounds(what).unwrap().center();
        visual.simulate_mouse_move(at, None, Modifiers::none());
        draw(window, cx);
        click(window, cx, what);
        cx.pending_prompt().unwrap()
    };
    let read = |name: &str| std::fs::read_to_string(folder.join(name)).ok();

    let (question, detail) = ask(cx, "discard-a.md");
    assert_eq!(question, "Discard the changes to “a.md”?");
    assert!(detail.contains("goes to the trash"), "{detail}");
    cx.simulate_prompt_answer("Cancel");
    draw(window, cx);
    assert_eq!(read("a.md").as_deref(), Some("# Changed\n"));
    assert!(ws.read_with(cx, |ws, cx| ws.main.read(cx).guest_title().is_none()));

    ask(cx, "discard-a.md");
    cx.simulate_prompt_answer("Discard");
    draw(window, cx);
    assert_eq!(read("a.md").as_deref(), Some("# A\n"));
    assert_eq!(read(".git/a.md").as_deref(), Some("# Changed\n"));
    let said = ws.read_with(cx, |ws, cx| ws.git.read(cx).said());
    assert!(said.unwrap().contains("in the trash"));
    assert_eq!(writes.get(), 1);

    let (question, _) = ask(cx, "discard-n/");
    assert_eq!(question, "Delete the new file “new.md”?");
    cx.simulate_prompt_answer("Discard");
    draw(window, cx);
    assert_eq!(read("n/new.md"), None);
    assert_eq!(files(window, cx), [Vec::<String>::new(), Vec::new()]);
}

/// The panel's question stays when the window is closed over it: it would go,
/// and the keyboard with it.
#[gpui_kit::test]
fn one_question_at_a_time(cx: &mut TestAppContext) {
    use std::{cell::RefCell, rc::Rc};
    let file = repository();
    let folder = file.0.parent().unwrap();
    git(folder, &["add", "a.md"]);
    git(folder, &["commit", "--quiet", "--message", "one"]);
    std::fs::remove_file(&file.0).unwrap();
    std::fs::write(folder.join("b.md"), "b\n").unwrap();
    let other = TempFile(folder.join("b.md"));
    let window = window(cx, &other, true);
    keys(window, cx, "ctrl-2 x ctrl-shift-g");
    // In the window, as on Wayland; not the platform's.
    let asked = Rc::new(RefCell::new(Vec::new()));
    let ask = asked.clone();
    cx.update(|cx| {
        cx.set_prompt_builder(move |level, message, detail, buttons, handle, window, cx| {
            ask.borrow_mut().push(message.to_string());
            gpui_kit::fallback_prompt_renderer(level, message, detail, buttons, handle, window, cx)
        })
    });
    let mut visual = VisualTestContext::from_window(window.into(), cx);
    let at = visual.debug_bounds("discard-a.md").unwrap().center();
    visual.simulate_mouse_move(at, None, Modifiers::none());
    draw(window, cx);
    click(window, cx, "discard-a.md");
    let question = "Discard the changes to “a.md”?";
    assert_eq!(*asked.borrow(), [question]);
    VisualTestContext::from_window(window.into(), cx).simulate_close();
    draw(window, cx);
    assert_eq!(*asked.borrow(), [question], "not another one");
    assert_eq!(cx.windows().len(), 1);
    assert!(!file.0.exists());
    let open = cx.update_window(window.into(), |_, window, _| window.has_active_prompt());
    assert!(open.unwrap());
}

/// A commit going on: leaving asks, and stopping it keeps the message.
#[gpui_kit::test]
fn stopping_a_commit(cx: &mut TestAppContext) {
    let file = repository();
    let folder = file.0.parent().unwrap();
    git(folder, &["add", "a.md"]);
    let window = window(cx, &file, true);
    keys(window, cx, "ctrl-shift-g");
    cx.simulate_input(window.into(), "Message");
    draw(window, cx);
    let ws = workspace(window, cx);
    // Before it begins: the tests have only one thread.
    cx.update_window(window.into(), |_, window, cx| {
        let git = ws.read(cx).git.clone();
        git.update(cx, |git, cx| git.commit(window, cx));
        assert_eq!(ws.read(cx).running(cx), ["git commit"]);
        git.read(cx).stop();
    })
    .unwrap();
    draw(window, cx);
    let after = |cx: &mut TestAppContext| {
        ws.read_with(cx, |ws, cx| {
            let git = ws.git.read(cx);
            let said = git.said().map(|said| said.to_string());
            (said, git.message(cx).to_string(), ws.running(cx).len())
        })
    };
    assert_eq!(after(cx), (Some("Stopped".into()), "Message".into(), 0));
    assert_eq!(files(window, cx)[0], ["a.md"], "still staged");
    keys(window, cx, "ctrl-enter");
    assert_eq!(after(cx), (None, String::new(), 0));
    assert_eq!(git(folder, &["log", "--format=%s"]), "Message");
}

/// Nothing is read again and again while another window is used, not even
/// after a commit that ends then.
#[gpui_kit::test]
fn not_read_while_not_used(cx: &mut TestAppContext) {
    let file = repository();
    let folder = file.0.parent().unwrap();
    git(folder, &["add", "a.md"]);
    let window = window(cx, &file, true);
    keys(window, cx, "ctrl-shift-g");
    cx.simulate_input(window.into(), "Message");
    // Else there is nothing to leave.
    cx.update_window(window.into(), |_, window, _| window.activate_window())
        .unwrap();
    cx.run_until_parked();
    VisualTestContext::from_window(window.into(), cx).deactivate_window();
    let active = cx.update_window(window.into(), |_, window, _| window.is_window_active());
    assert!(!active.unwrap());
    let ws = workspace(window, cx);
    cx.update_window(window.into(), |_, window, cx| {
        let git = ws.read(cx).git.clone();
        git.update(cx, |git, cx| git.commit(window, cx));
    })
    .unwrap();
    draw(window, cx);
    assert_eq!(files(window, cx), [Vec::<String>::new(), Vec::new()]);
    std::fs::write(folder.join("b.md"), "b\n").unwrap();
    cx.executor().advance_clock(Duration::from_secs(60));
    draw(window, cx);
    assert_eq!(files(window, cx)[1], Vec::<String>::new());
    cx.update_window(window.into(), |_, window, _| window.activate_window())
        .unwrap();
    draw(window, cx);
    assert_eq!(files(window, cx)[1], ["b.md"]);
}

/// The menu of a file: "Stage", then "Unstage".
#[cfg(feature = "outline")]
#[gpui_kit::test]
fn stage_with_the_menu(cx: &mut TestAppContext) {
    let file = repository();
    let window = window(cx, &file, true);
    keys(window, cx, "ctrl-shift-g");
    let none = Vec::<String>::new();
    for staged in [true, false] {
        super::menus::right_click(window, cx, "open-a.md");
        super::menus::choose(window, cx, 1);
        let one = vec!["a.md".to_string()];
        let after = files(window, cx);
        let (with, without) = if staged { (0, 1) } else { (1, 0) };
        assert_eq!((&after[with], &after[without]), (&one, &none));
    }
}

/// The kit's diff: copied, its place kept as the file changes, a line opened
/// by a double click.
#[gpui_kit::test]
fn in_a_diff(cx: &mut TestAppContext) {
    let file = repository();
    let folder = file.0.parent().unwrap();
    let old: Vec<_> = (1..=400).map(|n| format!("line {n}\n")).collect();
    std::fs::write(&file.0, old.concat()).unwrap();
    git(folder, &["add", "a.md"]);
    git(folder, &["commit", "--quiet", "-m", "First"]);
    let mut new = old.clone();
    for line in new.iter_mut().step_by(10) {
        *line = line.replace("line", "\tnew");
    }
    std::fs::write(&file.0, new.concat()).unwrap();
    let window = window(cx, &file, true);
    keys(window, cx, "ctrl-shift-g");
    click(window, cx, "open-a.md");
    let ws = workspace(window, cx);
    let top = |cx: &mut TestAppContext| ws.read_with(cx, |ws, cx| ws.git.read(cx).diff_top(cx));
    draw(window, cx);
    assert_eq!(top(cx), Some(1));
    for _ in 0..3 {
        keys(window, cx, "pagedown");
    }
    let before = top(cx).unwrap();
    assert!(before > 50, "{before}");

    new[399] = "the end\n".into();
    std::fs::write(&file.0, new.concat()).unwrap();
    cx.executor().advance_clock(Duration::from_secs(60));
    draw(window, cx);
    draw(window, cx);
    assert_eq!(top(cx), Some(before));

    // Side by side: at the same place, also for the next diff.
    let split = |cx: &mut TestAppContext| {
        ws.read_with(cx, |ws, cx| ws.git.read(cx).is_diff_side_by_side(cx))
    };
    assert!(!split(cx));
    click(window, cx, "side-by-side");
    draw(window, cx);
    assert!(split(cx));
    let after = top(cx).unwrap();
    assert!(after.abs_diff(before) <= 3, "{before}, then {after}");
    keys(window, cx, "escape");
    click(window, cx, "open-a.md");
    assert!(split(cx));

    keys(window, cx, "ctrl-a ctrl-c");
    let copied = cx.read_from_clipboard().and_then(|c| c.text()).unwrap();
    assert!(copied.contains("\tnew 11\nline 12\n"), "{copied}");

    let mut cx = VisualTestContext::from_window(window.into(), cx);
    // Some row there is a line of the file as it is now.
    for y in (200..500).step_by(30) {
        for click_count in [1, 2] {
            let position = gpui_kit::point(gpui_kit::px(700.), gpui_kit::px(y as f32));
            let (button, modifiers) = (gpui_kit::MouseButton::Left, Modifiers::none());
            cx.simulate_event(gpui_kit::MouseDownEvent {
                position,
                modifiers,
                button,
                click_count,
                first_mouse: false,
            });
            cx.simulate_event(gpui_kit::MouseUpEvent {
                position,
                modifiers,
                button,
                click_count,
            });
        }
        cx.run_until_parked();
        if ws.read_with(&cx, |ws, cx| ws.main.read(cx).guest_title().is_none()) {
            return;
        }
    }
    panic!("no line opened the file");
}

/// The diff of a new file, left open while it is committed then changed.
#[gpui_kit::test]
fn a_new_file_committed_under_its_diff(cx: &mut TestAppContext) {
    let file = repository();
    let folder = file.0.parent().unwrap();
    let window = window(cx, &file, true);
    keys(window, cx, "ctrl-shift-g");
    click(window, cx, "open-a.md");
    draw(window, cx);
    git(folder, &["add", "a.md"]);
    git(folder, &["commit", "--quiet", "-m", "First"]);
    std::fs::write(&file.0, "# B\n").unwrap();
    cx.executor().advance_clock(Duration::from_secs(60));
    draw(window, cx);
    let ws = workspace(window, cx);
    let shown = ws.read_with(cx, |ws, cx| {
        let git = ws.git.read(cx);
        (git.diff_top(cx), git.diff(cx).unwrap())
    });
    assert_eq!(shown, (Some(1), "-# A\n+# B\n".to_string()));
}
