//! Lint in the Source editor: runs `mdi_markdown::lint` off the UI thread
//! once typing stops, shows the results as the editor's diagnostics
//! (underline + message on hover), and applies their fixes.
//!
//! The editor clears its diagnostics on every edit. We put the last run's
//! back at once, moved with the edit (those the edit touched are left out),
//! so the underlines don't blink while typing; the next run replaces them.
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
/// Above this many problems, edits hide them until the next run instead
/// of moving them: re-adding costs ~9 us each (dev build), all on the UI
/// thread, on every key (39k problems: 340 ms per key).
const FOLLOW_MAX: usize = 1000;

#[derive(Default)]
pub(crate) struct Lint {
    /// The last run's results, with offsets in the text it ran on.
    diagnostics: Vec<Diagnostic>,
    /// Where each of `diagnostics` is in the current text; `None` once an
    /// edit touched it; empty once an edit hid them all (`FOLLOW_MAX`).
    shown: Vec<Option<Range<usize>>>,
    /// `diagnostics` belong to the current text (false from an edit until
    /// the next run ends): only then are their fixes used.
    fresh: bool,
    /// The pending run; replacing it cancels it.
    task: Option<Task<()>>,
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
        tab.lint.shown = outcome
            .diagnostics
            .iter()
            .map(|d| Some(d.range.clone()))
            .collect();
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
        if tab.lint.shown.len() > FOLLOW_MAX {
            tab.lint.shown.clear();
        }
        if tab.lint.shown.iter().all(Option::is_none) {
            return;
        }
        for (start, old_end, new_end) in edits {
            for shown in &mut tab.lint.shown {
                *shown = shown.take().and_then(|r| shift(r, start, old_end, new_end));
            }
        }
        tab.lint.show(&tab.document.editor, cx);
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
    /// Replaces the editor's diagnostics with the shown problems.
    fn show(&self, editor: &Entity<EditorState>, cx: &mut App) {
        editor.update(cx, |state, cx| {
            let rope = state.text().clone();
            let Some(set) = state.diagnostics_mut() else {
                return;
            };
            set.reset(&rope);
            set.extend(
                self.diagnostics
                    .iter()
                    .zip(&self.shown)
                    .filter_map(|(d, shown)| {
                        let range = shown_range(&rope, shown.clone()?);
                        Some(
                            EditorDiagnostic::new(
                                rope.offset_to_position(range.start)
                                    ..rope.offset_to_position(range.end),
                                d.message.clone(),
                            )
                            .with_severity(DiagnosticSeverity::Warning)
                            .with_code(format!("{}/{}", d.rule.id, d.rule.alias))
                            .with_source("markdownlint"),
                        )
                    }),
            );
            cx.notify();
        });
    }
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
    use super::shift;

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
