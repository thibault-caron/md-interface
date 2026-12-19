//! Lint in the Source editor: runs `mdi_markdown::lint` off the UI thread
//! once typing stops, shows the results as the editor's diagnostics
//! (underline + message on hover), and applies their fixes.
//!
//! Every problem is kept here (`Lint::shown`, moved by each edit); the
//! editor gets only those near the rows on screen, again when it scrolls
//! away from them. Adding one to the editor costs ~9 us (dev build), so
//! giving it all 39k of a big file froze the UI for ~330 ms.
//! The editor clears its diagnostics on every edit: we give them back at
//! once, moved with the edit (those it touched are left out), so the
//! underlines don't blink while typing; the next run replaces them.
//! Fixes are only used from a run on the current text: a run in progress
//! is cancelled by the next edit, so a result always matches its text.

use std::{
    collections::HashMap,
    ops::Range,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, SystemTime},
};

use gpui_kit::base::input::{Diagnostic as EditorDiagnostic, DiagnosticSeverity};
use gpui_kit::component::input::{EditorState, Rope, RopeExt as _};
use gpui_kit::*;
use mdi_core::TransactionExt as _;
use mdi_markdown::lint::{self, Config, Diagnostic};
use shared::FileKind;

use crate::MainArea;

/// Quiet time after the last edit before linting.
const DEBOUNCE: Duration = Duration::from_millis(400);
/// Above this size a run costs ~0.5 s of CPU (8.5 MB: 464 ms, debug), so
/// wait for a longer pause: `BIG_DEBOUNCE`.
const BIG_FILE: usize = 1 << 20;
const BIG_DEBOUNCE: Duration = Duration::from_secs(2);
/// Rows given to the editor on each side of the rows on screen, as a
/// multiple of their count (at least `MIN_MARGIN`): scrolling within them
/// needs no update.
const MARGIN: usize = 2;
const MIN_MARGIN: usize = 50;

#[derive(Default)]
pub(crate) struct Lint {
    /// The last run's results, with offsets in the text it ran on.
    diagnostics: Vec<Diagnostic>,
    /// Where `diagnostics` are in the current text, sorted by start; those
    /// an edit touched are dropped.
    shown: Vec<Shown>,
    /// The longest of `shown`: those starting this far before a range may
    /// still reach it.
    longest: usize,
    /// The rows whose problems the editor has.
    rows: Range<usize>,
    /// `diagnostics` belong to the current text (false from an edit until
    /// the next run ends): only then are their fixes used.
    fresh: bool,
    /// The pending run; replacing it cancels it.
    task: Option<Task<()>>,
}

struct Shown {
    range: Range<usize>,
    /// Index in `Lint::diagnostics`.
    ix: usize,
}

struct Outcome {
    diagnostics: Vec<Diagnostic>,
    /// `.markdownlint.json` could not be read: linted with the defaults.
    config_error: Option<String>,
}

/// Parsed `.markdownlint.json(c)` files by path, shared by every tab and
/// lint run. A file is read again only when its modification time changes.
#[derive(Clone, Default)]
pub(crate) struct ConfigCache(Arc<Mutex<HashMap<PathBuf, CachedConfig>>>);

struct CachedConfig {
    modified: Option<SystemTime>,
    config: Result<Config, String>,
}

impl ConfigCache {
    /// The config for files in `dir`, and an error to show if the file
    /// could not be read. The error is returned only when the file is
    /// (re)read, so the banner does not come back on every run.
    fn get(&self, dir: Option<&Path>) -> (Config, Option<String>) {
        let Some(path) = dir.and_then(mdi_core::markdownlint::find) else {
            return (Config::default(), None);
        };
        let modified = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        let mut map = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(cached) = map.get(&path)
            && modified.is_some()
            && cached.modified == modified
        {
            return (cached.config.clone().unwrap_or_default(), None);
        }
        let config = mdi_core::markdownlint::read(&path)
            .map(|keys| Config::from_keys(keys.iter().map(|(k, on)| (k.as_str(), *on))));
        let error = config.as_ref().err().cloned();
        let shown = config.clone().unwrap_or_default();
        map.insert(path, CachedConfig { modified, config });
        (shown, error)
    }
}

/// The work of one lint run of the file at `path`, holding `rope`, to run
/// in the background.
fn job(path: &Path, configs: &ConfigCache, rope: Rope) -> impl Future<Output = Outcome> + use<> {
    let dir = path.parent().map(Path::to_path_buf);
    let configs = configs.clone();
    async move { run(&rope.to_string(), dir.as_deref(), &configs) }
}

/// Lints `text` with the `.markdownlint.json(c)` that applies in `dir`.
fn run(text: &str, dir: Option<&Path>, configs: &ConfigCache) -> Outcome {
    let (config, config_error) = configs.get(dir);
    Outcome {
        diagnostics: lint::lint(text, &config),
        config_error,
    }
}

impl MainArea {
    /// Lints tab `ix` after `DEBOUNCE` (now if `!debounce`), replacing any
    /// pending run. Markdown files only.
    pub(crate) fn schedule_lint(&mut self, ix: usize, debounce: bool, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get_mut(ix) else {
            return;
        };
        if tab.document.kind != FileKind::Markdown {
            return;
        }
        tab.lint.fresh = false;
        let editor = tab.document.editor.clone();
        // Any edit replaces this task, so the text can't change before the
        // result is shown.
        let rope = editor.read(cx).text().clone();
        let delay = match (debounce, rope.len() > BIG_FILE) {
            (false, _) => None,
            (true, false) => Some(DEBOUNCE),
            (true, true) => Some(BIG_DEBOUNCE),
        };
        let job = job(&tab.document.path, &self.lint_configs, rope);
        tab.lint.task = Some(cx.spawn(async move |this, cx| {
            if let Some(delay) = delay {
                cx.background_executor().timer(delay).await;
            }
            let outcome = cx.background_spawn(job).await;
            this.update(cx, |this, cx| this.show_lint(editor, outcome, cx))
                .ok();
        }));
    }

    fn show_lint(&mut self, editor: Entity<EditorState>, outcome: Outcome, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.iter_mut().find(|t| t.document.editor == editor) else {
            return;
        };
        if let Some(err) = outcome.config_error {
            self.error = Some(format!("Lint config: {err}").into());
            cx.notify();
        }
        // `lint` sorts by start.
        tab.lint.shown = (outcome.diagnostics.iter().enumerate())
            .map(|(ix, d)| Shown {
                range: d.range.clone(),
                ix,
            })
            .collect();
        tab.lint.longest = tab
            .lint
            .shown
            .iter()
            .map(|s| s.range.len())
            .max()
            .unwrap_or(0);
        tab.lint.diagnostics = outcome.diagnostics;
        tab.lint.fresh = true;
        tab.lint.show(&editor, cx);
    }

    /// The text of tab `ix` changed (`start..old_end` became
    /// `start..new_end`, in order): moves the shown problems with it and
    /// shows them again, as the editor just cleared them.
    pub(crate) fn lint_follow_edits(
        &mut self,
        ix: usize,
        edits: impl IntoIterator<Item = (usize, usize, usize)>,
        cx: &mut Context<Self>,
    ) {
        let Some(tab) = self.tabs.get_mut(ix) else {
            return;
        };
        if tab.lint.shown.is_empty() {
            return;
        }
        for (start, old_end, new_end) in edits {
            tab.lint.follow_edit(start, old_end, new_end);
        }
        tab.lint.show(&tab.document.editor, cx);
    }

    /// `editor` was laid out (its Source view prepaints): if its rows on
    /// screen moved out of those whose problems it has (scrolling), gives
    /// it the problems near the new ones, after this frame.
    pub(crate) fn lint_check_viewport(
        this: &WeakEntity<Self>,
        editor: &Entity<EditorState>,
        cx: &mut App,
    ) {
        let Some(visible) = editor.read(cx).visible_row_range() else {
            return;
        };
        let Some(main) = this.upgrade() else {
            return;
        };
        let main = main.read(cx);
        let Some(tab) = main.tabs.iter().find(|t| t.document.editor == *editor) else {
            return;
        };
        let rows = &tab.lint.rows;
        if tab.lint.shown.is_empty() || (rows.start <= visible.start && visible.end <= rows.end) {
            return;
        }
        let (this, editor) = (this.clone(), editor.clone());
        cx.defer(move |cx| {
            this.update(cx, |this, cx| {
                if let Some(tab) = this.tabs.iter_mut().find(|t| t.document.editor == editor) {
                    tab.lint.show(&editor, cx);
                }
            })
            .ok();
        });
    }

    /// `Ctrl+.`: fixes the problem under the cursor, else the first fixable
    /// one on its line. Returns false if there is none.
    pub(crate) fn fix_lint_at_cursor(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(tab) = self.tabs.get(self.active) else {
            return false;
        };
        let editor = tab.document.editor.clone();
        let (cursor, line) = {
            let state = editor.read(cx);
            let cursor = state.selected_range().start;
            let row = state.text().offset_to_point(cursor).row;
            let rope = state.text();
            (
                cursor,
                rope.line_start_offset(row)..rope.line_end_offset(row),
            )
        };
        if !tab.lint.fresh {
            return false;
        }
        let fixable = || tab.lint.diagnostics.iter().filter(|d| d.fix.is_some());
        let found = fixable()
            .find(|d| d.range.start <= cursor && cursor <= d.range.end)
            .or_else(|| fixable().find(|d| d.range.start <= line.end && line.start <= d.range.end));
        let Some(fix) = found.and_then(|d| d.fix.clone()) else {
            return false;
        };
        let cursor = fix.map_offset(cursor);
        fix.with_selection(cursor..cursor)
            .apply(&editor, window, cx);
        true
    }

    /// `Alt+Shift+L`: every fix that applies, as one undo step. Uses the
    /// current diagnostics; right after typing, lints first (in the
    /// background) and fixes when that run ends. An edit meanwhile cancels.
    pub(crate) fn fix_all_lint(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return;
        };
        if tab.document.kind != FileKind::Markdown {
            return;
        }
        let editor = tab.document.editor.clone();
        if tab.lint.fresh {
            apply_fix_all(&tab.lint.diagnostics, &editor, window, cx);
            return;
        }
        let job = job(
            &tab.document.path,
            &self.lint_configs,
            editor.read(cx).text().clone(),
        );
        tab.lint.task = Some(cx.spawn_in(window, async move |this, cx| {
            let outcome = cx.background_spawn(job).await;
            this.update_in(cx, |this, window, cx| {
                this.show_lint(editor.clone(), outcome, cx);
                if let Some(tab) = this.tabs.iter().find(|t| t.document.editor == editor) {
                    apply_fix_all(&tab.lint.diagnostics, &editor, window, cx);
                }
            })
            .ok();
        }));
    }
}

impl Lint {
    /// Moves the problems after `start..old_end` (now `start..new_end`)
    /// and drops those it touched. Only those starting after
    /// `start - longest` can be touched; those starting after `old_end`
    /// all move by the same amount (a plain loop: up to 123k per key).
    fn follow_edit(&mut self, start: usize, old_end: usize, new_end: usize) {
        let first = (self.shown).partition_point(|s| s.range.start + self.longest < start);
        let after = first + self.shown[first..].partition_point(|s| s.range.start <= old_end);
        for s in &mut self.shown[after..] {
            s.range.start = s.range.start - old_end + new_end;
            s.range.end = s.range.end - old_end + new_end;
        }
        let mut kept = first;
        for i in first..after {
            if let Some(range) = shift(self.shown[i].range.clone(), start, old_end, new_end) {
                self.shown[i].range = range;
                self.shown.swap(kept, i);
                kept += 1;
            }
        }
        self.shown.drain(kept..after);
    }

    /// The problems that may touch bytes `range`, in order.
    fn within(&self, range: Range<usize>) -> impl Iterator<Item = &Shown> {
        let first = (self.shown).partition_point(|s| s.range.start + self.longest < range.start);
        self.shown[first..]
            .iter()
            .take_while(move |s| s.range.start <= range.end)
            .filter(move |s| s.range.end >= range.start)
    }

    /// Replaces the editor's diagnostics with the problems near the rows
    /// on screen (around the cursor before the first layout).
    fn show(&mut self, editor: &Entity<EditorState>, cx: &mut App) {
        let rows = rows_to_give(editor.read(cx));
        editor.update(cx, |state, cx| {
            let rope = state.text().clone();
            let Some(set) = state.diagnostics_mut() else {
                return;
            };
            set.reset(&rope);
            let bytes = rope.line_start_offset(rows.start)
                ..rope.line_end_offset(rows.end.saturating_sub(1).max(rows.start));
            set.extend(self.within(bytes).map(|shown| {
                let d = &self.diagnostics[shown.ix];
                let range = shown_range(&rope, shown.range.clone());
                EditorDiagnostic::new(
                    rope.offset_to_position(range.start)..rope.offset_to_position(range.end),
                    d.message.clone(),
                )
                .with_severity(DiagnosticSeverity::Warning)
                .with_code(format!("{}/{}", d.rule.id, d.rule.alias))
                .with_source("markdownlint")
            }));
            cx.notify();
        });
        self.rows = rows;
    }
}

/// The rows on screen with `MARGIN` around them, clamped to the text.
fn rows_to_give(state: &EditorState) -> Range<usize> {
    let rope = state.text();
    let visible = state.visible_row_range().unwrap_or_else(|| {
        let row = rope.offset_to_point(state.selected_range().start).row;
        row..row + 1
    });
    let margin = (visible.len() * MARGIN).max(MIN_MARGIN);
    let lines = rope.lines_len().max(1);
    visible.start.saturating_sub(margin).min(lines - 1)..(visible.end + margin).min(lines)
}

/// `range` after bytes `start..old_end` became `start..new_end`; `None` if
/// the edit touched it (even at an end: typing after trailing spaces fixes
/// them).
fn shift(
    range: Range<usize>,
    start: usize,
    old_end: usize,
    new_end: usize,
) -> Option<Range<usize>> {
    if range.end < start {
        Some(range)
    } else if range.start > old_end {
        let moved = |x: usize| x - old_end + new_end;
        Some(moved(range.start)..moved(range.end))
    } else {
        None
    }
}

/// Applies every fix in `diagnostics` as one undo step, keeping the cursor
/// where it was (not after the last fix).
fn apply_fix_all(
    diagnostics: &[Diagnostic],
    editor: &Entity<EditorState>,
    window: &mut Window,
    cx: &mut App,
) {
    let cursor = editor.read(cx).selected_range().start;
    let fixes = lint::fix_all(diagnostics);
    let cursor = fixes.map_offset(cursor);
    fixes
        .with_selection(cursor..cursor)
        .apply(editor, window, cx);
}

/// Where to underline: a problem at a single point (a missing blank line or
/// final newline) gets the character next to it, so it can be seen and
/// hovered.
fn shown_range(rope: &Rope, range: Range<usize>) -> Range<usize> {
    if !range.is_empty() {
        return range;
    }
    let row = rope.offset_to_point(range.start).row;
    let (start, end) = (rope.line_start_offset(row), rope.line_end_offset(row));
    if start < end {
        start..end
    } else if range.start > 0 {
        // An empty line: underline the line break before it.
        range.start - 1..range.start
    } else {
        range
    }
}

#[cfg(test)]
mod tests {
    use super::{Lint, Shown, shift};

    fn lint(ranges: &[std::ops::Range<usize>]) -> Lint {
        let shown: Vec<_> = (ranges.iter().cloned().enumerate())
            .map(|(ix, range)| Shown { range, ix })
            .collect();
        Lint {
            longest: ranges.iter().map(|r| r.len()).max().unwrap_or(0),
            shown,
            ..Lint::default()
        }
    }

    fn ranges(lint: &Lint) -> Vec<(usize, std::ops::Range<usize>)> {
        lint.shown.iter().map(|s| (s.ix, s.range.clone())).collect()
    }

    #[test]
    fn edits_move_or_drop_the_problems_after_them() {
        // A long one (0..30) that an edit far into it still touches.
        let mut lint = lint(&[0..30, 2..4, 10..12, 40..41]);
        // "abc" typed at 20: touches 0..30 only.
        lint.follow_edit(20, 20, 23);
        assert_eq!(ranges(&lint), [(1, 2..4), (2, 10..12), (3, 43..44)]);
        // 10..12 deleted.
        lint.follow_edit(10, 12, 10);
        assert_eq!(ranges(&lint), [(1, 2..4), (3, 41..42)]);
    }

    #[test]
    fn within_finds_the_problems_touching_a_range() {
        let lint = lint(&[0..30, 2..4, 10..12, 40..41]);
        let found = |r| lint.within(r).map(|s| s.ix).collect::<Vec<_>>();
        assert_eq!(found(25..35), [0]);
        assert_eq!(found(5..10), [0, 2]);
        assert_eq!(found(41..50), [3]);
        assert_eq!(found(42..50), Vec::<usize>::new());
    }

    #[test]
    fn shift_keeps_moves_or_drops() {
        // "ab" inserted at 10.
        assert_eq!(shift(2..5, 10, 10, 12), Some(2..5));
        assert_eq!(shift(20..25, 10, 10, 12), Some(22..27));
        // Bytes 10..20 deleted.
        assert_eq!(shift(30..31, 10, 20, 10), Some(20..21));
        // Touched, inside or at an end.
        assert_eq!(shift(5..10, 10, 10, 12), None);
        assert_eq!(shift(10..15, 10, 10, 12), None);
        assert_eq!(shift(12..14, 10, 20, 10), None);
    }
}
