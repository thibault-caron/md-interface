//! Lint in the Source editor: runs `mdi_markdown::lint` off the UI thread
//! once typing stops, shows the results as the editor's diagnostics
//! (underline + message on hover), and applies their fixes.
//!
//! The editor clears its diagnostics on every edit; so do we, and the next
//! run brings them back. A run in progress is cancelled by the next edit,
//! so a result always matches the text it is shown on.

use std::{
    collections::HashMap,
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

#[derive(Default)]
pub(crate) struct Lint {
    /// The last run's results, for the text as it is now (empty after an
    /// edit until the next run).
    diagnostics: Vec<Diagnostic>,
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
        tab.lint.diagnostics.clear();
        let editor = tab.document.editor.clone();
        // Any edit replaces this task, so the text can't change before the
        // result is shown.
        let rope = editor.read(cx).text().clone();
        let dir = tab.document.path.parent().map(Path::to_path_buf);
        let configs = self.lint_configs.clone();
        tab.lint.task = Some(cx.spawn(async move |this, cx| {
            if debounce {
                cx.background_executor().timer(DEBOUNCE).await;
            }
            let outcome = cx
                .background_spawn(async move { run(&rope.to_string(), dir.as_deref(), &configs) })
                .await;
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
        editor.update(cx, |state, cx| {
            let rope = state.text().clone();
            if let Some(set) = state.diagnostics_mut() {
                set.reset(&rope);
                set.extend(outcome.diagnostics.iter().map(|d| {
                    let range = shown_range(&rope, d.range.clone());
                    EditorDiagnostic::new(
                        rope.offset_to_position(range.start)..rope.offset_to_position(range.end),
                        d.message.clone(),
                    )
                    .with_severity(DiagnosticSeverity::Warning)
                    .with_code(format!("{}/{}", d.rule.id, d.rule.alias))
                    .with_source("markdownlint")
                }));
            }
            cx.notify();
        });
        tab.lint.diagnostics = outcome.diagnostics;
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

    /// `Alt+Shift+L`: every fix that applies, as one undo step. Lints the
    /// current text first, so it also works right after typing.
    pub(crate) fn fix_all_lint(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        if tab.document.kind != FileKind::Markdown {
            return;
        }
        let editor = tab.document.editor.clone();
        let dir: Option<PathBuf> = tab.document.path.parent().map(Path::to_path_buf);
        let (text, cursor) = {
            let state = editor.read(cx);
            (state.text().to_string(), state.selected_range().start)
        };
        let outcome = run(&text, dir.as_deref(), &self.lint_configs);
        // Keep the cursor where it was, not after the last fix.
        let fixes = lint::fix_all(&outcome.diagnostics);
        let cursor = fixes.map_offset(cursor);
        fixes
            .with_selection(cursor..cursor)
            .apply(&editor, window, cx);
    }
}

/// Where to underline: a problem at a single point (a missing blank line or
/// final newline) gets the character next to it, so it can be seen and
/// hovered.
fn shown_range(rope: &Rope, range: std::ops::Range<usize>) -> std::ops::Range<usize> {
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
