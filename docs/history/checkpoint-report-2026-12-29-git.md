# Checkpoint review, 2026-12-29 (second): history, push/pull, discard

`6909c15..f1b7b50`, 49,183 lines of Rust (~+2,230): the git panel's
history, fetch/pull/push, discard; and the fixes of the review before
(`cc4e616..6909c15`). Two reviewers and own checks. (R): reproduced by a
reviewer, the panel's code on real repositories; (R2): git's part
reproduced again by the main session; (s): checked in the source by the
main session; the others only read by a reviewer. Not run: Windows, macOS,
a real server, the real trash from the panel.

## Plan

One commit each, in this order, each fix with its test:

1. What push and pull do that the user did not see: P1-P5, and M1. *(done; P5
   not run on Windows)*
2. Discard and leaving: X1-X4, and L1. *(done)*
3. The commit view: H1-H3, and M3. *(done)*
4. The small ones: M2, M4, M5. *(done)*
5. Less code: L2. *(done)*

Found on the way, fixed: from the Preview, Source could land on another line
on a slow machine (`main_area/src/place.rs`).

## Push and pull (`remote.rs`, `git.rs`)

- **P1** (R2) important: a bare `git push` follows `remote.*.push`,
  `push.default` and `remote.*.mirror`. With
  `remote.origin.push=+refs/heads/*:refs/heads/*` it overwrote someone
  else's commit, and said "Pushed"; with `push.default=matching` it sent
  another branch too. Fix: always an explicit `<commit shown>:<destination>`,
  the destination from `for-each-ref` (`%(push:remotename)`,
  `%(push:remoteref)`), "Publish" too. (R2: with an explicit destination
  git refuses, as it should.) Done with the branch's name, not the commit's id: hooks and
  submodules get what they expect.
- **P2** (R) important: "Stop" during the merge half of a pull leaves their
  files staged with no `MERGE_HEAD`: a commit would record them as the
  user's own. With `merge.autoStash` the user's edits are left only in
  `.git/MERGE_AUTOSTASH`. Fix: fetch, which can be stopped, then merge or
  rebase, which can't.
- **P3** (R) important: with `*.autoStash=true` git ends well even when
  putting the user's edits back made a conflict: the panel says "Pulled".
  Fix: read the status after, and show what git said if there are conflicts.
- **P4** (R2) important: a branch that followed a local one, now deleted, has
  `branch.X.remote=.`: "Publish" pushes to itself and says "Pushed". Fix:
  `remote_for` skips `.`.
- **P5** important on Windows: "Stop" ends `git.exe` only; what it started
  may finish the push. Fix: `taskkill /T`.

## Discard, and leaving the window

- **X1** (R) important: files go to the trash, then one `git restore` for
  all. If it fails (`index.lock` there, a filter that fails), they are gone
  from the folder and the message does not say they are in the trash. Fix:
  look for the lock first; on failure, one file at a time, and say where
  they are.
- **X2** (s) important: closing the window during a discard, a stage or a
  commit neither asks nor waits (`running()` only knows push and pull). A
  discard cut there leaves files only in the trash; a commit loses its
  message. Fix: the panel emits `Writing`, as the search does; a commit, whose hooks
  can take long, is asked about and can be stopped.
- **X3**: "Discard" answered while git is busy (the question does not block
  the panel under it): nothing is done, nothing is said. Fix: say it.
- **X4** (s): closing the window while a panel's question is shown replaces
  it; after "Cancel" no key works until a click. The search and the terminal
  too. Fix: no second question while one is shown.

## The commit view (`log.rs`, `patch.rs`)

- **H1** (R2) important: patches go to files by their order alone. A big file
  left out whose name is now a folder leaves that folder out too, and each
  file after shows another's changes. Same with a low `diff.renameLimit`,
  and names that are not UTF-8 with `core.quotePath=false`. Fix: match each
  patch to its file by name, as bytes; no patch rather than a wrong one.
- **H2** (R) important: a commit with 1,000 lines of ~3,800 characters each
  changed takes 43 s of one core (optimized), and closing it does not stop
  it. Fix: at most half a second of comparing for all the files, so no need
  to stop it.
- **H3**: the list is not read again after "Publish" (`origin/main` is
  missing), nor for a tag or a branch made elsewhere. Fix: `published` in
  what it was read for, and read again after a push, pull or fetch, and when
  the tab is shown.

## Small ones

- **M1** (R): `pull.rebase=interactive` starts an editor nobody sees. Fix:
  `GIT_SEQUENCE_EDITOR` and `GIT_EDITOR` that do nothing.
- **M2** (R): with `remote.pushDefault` another than the one pulled from,
  `↑1` stays after a push. Fix: count against that repository's branch.
- **M3** (R): `log.decorate=full` shows `refs/heads/main`. Fix:
  `--decorate=short`.
- **M4** (s): after a push or a commit ended with the window not used, the
  status is read every 2 s all the same.
- **M5** (s): each row looks for its file in the whole list at each draw
  (`discard_button`). Not measured.

## Less code

- **L1**: "The git program was not found" and "Not a git repository any
  more" are each written twice.
- **L2**: `panel_git/src/lib.rs` has 969 lines: push/pull and discard can go
  to their own files, as the history did.

## Found fine

- Dependency rules, `cfg(feature)` places, portability.
- 23 settings and 5 hooks put in a repository's own configuration: none runs
  when only looking.
- Odd names, renames, links in place of a folder, submodules, root and
  empty commits, colors and prefixes in the user's git settings.
- Programs left in the background, a hook that ignores the stop, 2 million
  lines printed: back in 1.3 s (Linux).
- The fixes of the review before.
- 100,000 commits: first 200 in 2 ms, 200 after 90,000 in 209 ms.
