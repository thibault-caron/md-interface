//! Lint in the Source editor: runs `mdi_lint` on the tab's parse off the UI thread
//! once typing stops, shows the results as the editor's diagnostics
//! (underline + message on hover), and applies their fixes.
//!
//! Every problem is kept here (`Lint::shown`, a sum tree moved by each
//! edit, `problems.rs`); the editor gets only those near the rows on
//! screen, again when it scrolls away from them. Adding one to the editor costs ~9 us (dev build), so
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
use gpui_kit::component::{
    ActiveTheme as _,
    input::{
        EditorState, OverviewRulerDecoration, OverviewRulerDecorationCollection, OverviewRulerLane,
        Rope, RopeExt as _,
    },
};
use gpui_kit::*;
use mdi_core::TransactionExt as _;
use mdi_lint::{self as lint, Config, Diagnostic};
use mdi_markdown::Parsed;
use shared::FileKind;

use crate::MainArea;
use crate::problems::Problems;
use crate::spelling::{self, Spelled, spelling_enabled};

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
/// Marks beside the scrollbar at most: each is 6 pixels high. The editor looks
/// for the row of each one again at each edit (262 in a 9 MB book: 1 ms, dev
/// build).
const MAX_MARKS: usize = 500;

#[derive(Default)]
pub(crate) struct Lint {
    /// The last run's results, with offsets in the text it ran on.
    diagnostics: Vec<Diagnostic>,
    /// Where `diagnostics` are in the current text; those an edit touched
    /// are dropped.
    pub(crate) shown: Problems,
    pub(crate) spelled: Spelled,
    /// Where the problems are in the whole text, beside the scrollbar. The
    /// editor moves them with the edits.
    marks: Option<OverviewRulerDecorationCollection>,
    /// The rows whose problems the editor has.
    rows: Range<usize>,
    /// `diagnostics` belong to the current text (false from an edit until
    /// the next run ends): only then are their fixes used.
    pub(crate) fresh: bool,
    /// The pending run; replacing it cancels it.
    task: Option<Task<()>>,
    /// The editor's selection when last seen: a change closes the pop-up.
    selection: Range<usize>,
}

struct Outcome {
    diagnostics: Vec<Diagnostic>,
    /// `.markdownlint.json` could not be read: linted with the defaults.
    config_error: Option<String>,
    /// And an error. `None`: not checked.
    spelled: Option<(Spelled, Vec<String>)>,
}

/// Parsed `.markdownlint.json(c)` files by path, shared by every tab and
/// lint run. A file is read again only when its modification time changes.
/// The user's rules (settings) too, made again when they change.
#[derive(Clone, Default)]
pub(crate) struct ConfigCache(Arc<Mutex<Configs>>);

#[derive(Default)]
struct Configs {
    files: HashMap<PathBuf, CachedConfig>,
    user: Option<(Vec<(String, serde_json::Value)>, Config)>,
}

struct CachedConfig {
    modified: Option<SystemTime>,
    config: Result<Config, String>,
}

/// Option warnings as one message, or none.
fn warning(source: &str, warnings: Vec<String>) -> Option<String> {
    (!warnings.is_empty()).then(|| format!("{source}: {}", warnings.join("; ")))
}

impl ConfigCache {
    /// The config for files in `dir`, and an error to show if the file
    /// could not be read or has bad options. The error is returned only
    /// when the file is (re)read or the settings change, so the banner
    /// does not come back on every run. With no project file up the folder
    /// tree: the user's `"lint": { "rules" }` (a project file wins whole,
    /// so a repo's CI config is followed).
    fn get(
        &self,
        dir: Option<&Path>,
        user_rules: &[(String, serde_json::Value)],
    ) -> (Config, Option<String>) {
        let mut cache = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let Some(path) = dir.and_then(crate::markdownlint::find) else {
            if let Some((rules, config)) = &cache.user
                && rules == user_rules
            {
                return (config.clone(), None);
            }
            let (config, mut warnings) = crate::markdownlint::config(user_rules);
            warnings.extend(crate::markdownlint::unknown_rules(user_rules));
            cache.user = Some((user_rules.to_vec(), config.clone()));
            return (config, warning("settings.json lint.rules", warnings));
        };
        let modified = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        if let Some(cached) = cache.files.get(&path)
            && modified.is_some()
            && cached.modified == modified
        {
            return (cached.config.clone().unwrap_or_default(), None);
        }
        let (config, error) = match crate::markdownlint::read(&path) {
            Ok(keys) => {
                let (config, warnings) = crate::markdownlint::config(&keys);
                (Ok(config), warning(&path.display().to_string(), warnings))
            }
            Err(e) => (Err(e.clone()), Some(e)),
        };
        let shown = config.clone().unwrap_or_default();
        cache.files.insert(path, CachedConfig { modified, config });
        (shown, error)
    }
}

/// The work of one lint run of the file at `path`, holding `rope`, to run
/// in the background. `parsed`: the tab's parse of that same text if it is
/// current, else the text is parsed here. `spelling`: checks it too.
fn job(
    path: &Path,
    configs: &ConfigCache,
    rope: Rope,
    parsed: Option<Parsed>,
    spelling: Option<spelling::Job>,
    cx: &App,
) -> impl Future<Output = Outcome> + use<> {
    let dir = path.parent().map(Path::to_path_buf);
    let configs = configs.clone();
    let user_rules = lint_settings(cx)
        .map(|s| s.rules.clone())
        .unwrap_or_default();
    let lints = lint_enabled(cx);
    async move {
        let text = rope.to_string();
        let parsed = parsed.unwrap_or_else(|| mdi_markdown::parse(&text));
        let (diagnostics, config_error) = match lints {
            true => {
                let (config, error) = configs.get(dir.as_deref(), &user_rules);
                (lint::lint_parsed(&text, &parsed, &config), error)
            }
            false => (vec![], None),
        };
        Outcome {
            diagnostics,
            config_error,
            spelled: spelling.map(|job| job.run(&parsed)),
        }
    }
}

impl MainArea {
    /// The text of tab `ix` as it is now, and the [`job`] linting it.
    fn lint_job(&self, ix: usize, cx: &App) -> (Rope, impl Future<Output = Outcome> + use<>) {
        let tab = &self.tabs[ix];
        let rope = tab.document.editor.read(cx).text().clone();
        let parsed = tab.parse.current();
        let job = job(
            &tab.document.path,
            &self.lint_configs,
            rope.clone(),
            parsed,
            None,
            cx,
        );
        (rope, job)
    }

    /// Lints tab `ix` after `DEBOUNCE` (now if `!debounce`), replacing any
    /// pending run. Markdown files only.
    pub(crate) fn schedule_lint(&mut self, ix: usize, debounce: bool, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get_mut(ix) else {
            return;
        };
        if tab.document.kind != FileKind::Markdown {
            return;
        }
        let showed = !tab.lint.shows_nothing();
        if !spelling_enabled(cx) {
            if !tab.lint.spelled.shown.is_empty() {
                cx.notify();
            }
            // Its dictionaries too.
            tab.lint.spelled = Spelled::default();
        }
        if !lint_enabled(cx) && !spelling_enabled(cx) {
            // Turned off: drop what an earlier run showed.
            if let Some(marks) = tab.lint.marks.take() {
                marks.dispose(cx);
            }
            tab.lint = Lint::default();
            if showed {
                tab.lint.show(&tab.document.editor, cx);
            }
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
        let (path, configs) = (tab.document.path.clone(), self.lint_configs.clone());
        tab.lint.task = Some(cx.spawn(async move |this, cx| {
            if let Some(delay) = delay {
                cx.background_executor().timer(delay).await;
            }
            // Read now: the edits before the pause are in the parse by now
            // (unless a whole parse still runs).
            let parsed = this
                .update(cx, |this, _| {
                    this.tabs[this.tab_of(&editor)?].parse.current()
                })
                .ok()
                .flatten();
            let Ok(job) = this.update(cx, |_, cx| {
                let spelling = spelling::job(cx);
                job(&path, &configs, rope, parsed, spelling, cx)
            }) else {
                return;
            };
            let outcome = cx.background_spawn(job).await;
            this.update(cx, |this, cx| this.show_lint(editor, outcome, cx))
                .ok();
        }));
    }

    /// The settings changed: lints every tab again if it was those of the
    /// lint or of the spelling.
    pub(crate) fn lint_settings_changed(&mut self, cx: &mut Context<Self>) {
        let spelling = spelling::spelling_settings(cx) != self.spelled_with.as_ref();
        if lint_settings(cx) == self.linted_with.as_ref() && !spelling {
            return;
        }
        self.linted_with = lint_settings(cx).cloned();
        if spelling {
            self.spelled_with = spelling::spelling_settings(cx).cloned();
            spelling::forget_dictionaries(cx);
        }
        for ix in 0..self.tabs.len() {
            self.schedule_lint(ix, false, cx);
        }
        self.sync_problem_count(cx);
    }

    fn show_lint(&mut self, editor: Entity<EditorState>, outcome: Outcome, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.iter_mut().find(|t| t.document.editor == editor) else {
            return;
        };
        let config = outcome.config_error.map(|e| format!("Lint config: {e}"));
        let mut errors = Vec::from_iter(config);
        if let Some((spelled, met)) = outcome.spelled {
            tab.lint.spelled = spelled;
            // Visual draws them too.
            cx.notify();
            let met = spelling::to_tell(met, cx).into_iter();
            errors.extend(met.map(|e| format!("Spelling: {e}")));
        }
        if !errors.is_empty() {
            self.error = Some(errors.join("; ").into());
            cx.notify();
        }
        // `lint` sorts by start.
        tab.lint.shown = Problems::new(outcome.diagnostics.iter().map(|d| d.range.clone()));
        tab.lint.diagnostics = outcome.diagnostics;
        tab.lint.fresh = true;
        tab.lint.show(&editor, cx);
        tab.lint.mark(&editor, cx);
        self.sync_problem_count(cx);
    }

    /// The theme changed.
    pub(crate) fn mark_problems(&mut self, cx: &mut Context<Self>) {
        for tab in &mut self.tabs {
            tab.lint.mark(&tab.document.editor, cx);
        }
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
        if tab.lint.shows_nothing() {
            return;
        }
        for (start, old_end, new_end) in edits {
            tab.lint.shown.edit(start, old_end, new_end);
            tab.lint.spelled.edit(start, old_end, new_end);
        }
        tab.lint.show(&tab.document.editor, cx);
        // The edit dropped the problems it touched.
        self.sync_problem_count(cx);
    }

    /// The editor redrew: if its cursor or selection moved, closes the
    /// problem pop-up (from `F8` or a hover), as in other editors.
    pub(crate) fn lint_popup_follow_cursor(
        &mut self,
        editor: Entity<EditorState>,
        cx: &mut Context<Self>,
    ) {
        let Some(ix) = self.tab_of(&editor) else {
            return;
        };
        let selection = editor.read(cx).selected_range();
        let lint = &mut self.tabs[ix].lint;
        if lint.selection == selection {
            return;
        }
        lint.selection = selection;
        if editor.read(cx).diagnostic_popover().is_some() {
            editor.update(cx, |state, cx| state.clear_diagnostic_popover(cx));
        }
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
        if tab.lint.shows_nothing() || (rows.start <= visible.start && visible.end <= rows.end) {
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

    /// `Ctrl+.`: fixes the problem under the cursor, else offers corrections
    /// for the misspelled word there, else fixes the first fixable problem on
    /// its line.
    pub(crate) fn fix_lint_at_cursor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get(self.active) else {
            return;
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
        let fixes = tab.lint.fresh && lint_enabled(cx);
        let fixable = || {
            let all = tab.lint.diagnostics.iter().filter(|_| fixes);
            all.filter(|d| d.is_fixable())
        };
        let here = fixable().find(|d| d.range.start <= cursor && cursor <= d.range.end);
        if here.is_none() && self.misspelled_at_cursor(cx).is_some() {
            return self.show_corrections(window, cx);
        }
        let found = here
            .or_else(|| fixable().find(|d| d.range.start <= line.end && line.start <= d.range.end));
        let Some(fix) = found.and_then(Diagnostic::fix) else {
            return;
        };
        let cursor = fix.map_offset(cursor);
        fix.with_selection(cursor..cursor)
            .apply(&editor, window, cx);
    }

    /// `Alt+Shift+L`: every fix that applies, as one undo step. Uses the
    /// current diagnostics; right after typing, lints first (in the
    /// background) and fixes when that run ends. An edit meanwhile cancels.
    pub(crate) fn fix_all_lint(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        if tab.document.kind != FileKind::Markdown || !lint_enabled(cx) {
            return;
        }
        self.fix_all(false, window, cx);
    }
}

impl MainArea {
    /// `Ctrl+S` with `"fix_on_save"`: every fix of the active tab, then the
    /// save. Typing right after `Ctrl+S` still saves, without the fixes,
    /// which no longer match.
    pub(crate) fn fix_and_save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.fix_all(true, window, cx);
    }

    /// With fresh diagnostics at once; else lints first, in the background.
    /// Not tied to the lint task, which an edit cancels.
    fn fix_all(&mut self, save: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        let editor = tab.document.editor.clone();
        if tab.lint.fresh {
            apply_fix_all(&tab.lint.diagnostics, &editor, window, cx);
            if save {
                self.save_after_edits(editor, window, cx);
            }
            return;
        }
        let (rope, job) = self.lint_job(self.active, cx);
        cx.spawn_in(window, async move |this, cx| {
            let outcome = cx.background_spawn(job).await;
            this.update_in(cx, |this, window, cx| {
                if *editor.read(cx).text() == rope {
                    this.show_lint(editor.clone(), outcome, cx);
                    // It may have been locked meanwhile.
                    if let Some(ix) = this
                        .tab_of(&editor)
                        .filter(|&ix| !this.tabs[ix].is_locked())
                    {
                        apply_fix_all(&this.tabs[ix].lint.diagnostics, &editor, window, cx);
                    }
                }
                if save {
                    this.save_after_edits(editor, window, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// Saves `editor`'s tab once the edits just made have reached its
    /// document (edit events are handled after this update).
    fn save_after_edits(
        &mut self,
        editor: Entity<EditorState>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.spawn_in(window, async move |this, cx| {
            this.update_in(cx, |this, window, cx| {
                if let Some(ix) = this.tab_of(&editor) {
                    this.save_and_flash(ix, window, cx);
                }
            })
            .ok();
        })
        .detach();
    }
}

impl Lint {
    fn shows_nothing(&self) -> bool {
        self.shown.is_empty() && self.spelled.shown.is_empty()
    }

    /// Replaces the editor's diagnostics with the problems near the rows
    /// on screen (around the cursor before the first layout).
    fn show(&mut self, editor: &Entity<EditorState>, cx: &mut App) {
        let rows = rows_to_give(editor.read(cx));
        self.show_rows(editor, rows, cx);
    }

    /// Shows the message of the problem at byte `offset` (just jumped to:
    /// `F8`) in the editor's pop-up, replacing one a hover left. A far jump
    /// lands outside the rows the editor has: give it the rows there first.
    pub(crate) fn present_at(&mut self, editor: &Entity<EditorState>, offset: usize, cx: &mut App) {
        let has = |cx: &App| {
            editor
                .read(cx)
                .diagnostics()
                .and_then(|set| {
                    // Not the spelling mistake there.
                    let mut there = set.range(offset..offset + 1);
                    there.find(|d| d.severity == DiagnosticSeverity::Warning)
                })
                .cloned()
        };
        let entry = match has(cx) {
            Some(entry) => Some(entry),
            None => {
                let state = editor.read(cx);
                let row = state.text().offset_to_point(offset).row;
                let lines = state.text().lines_len().max(1);
                let rows = row.saturating_sub(MIN_MARGIN)..(row + MIN_MARGIN).min(lines);
                self.show_rows(editor, rows, cx);
                has(cx)
            }
        };
        if let Some(entry) = entry {
            editor.update(cx, |state, cx| state.present_diagnostic(entry, cx));
        }
        // Seen here: the jump's own cursor move doesn't close it.
        self.selection = editor.read(cx).selected_range();
    }

    /// The ranges marked, for the UI tests.
    pub(crate) fn marked(&self, cx: &App) -> Vec<Range<usize>> {
        self.marks.as_ref().map_or(Vec::new(), |m| m.get_ranges(cx))
    }

    /// Marks the problems beside the scrollbar, as the underlines.
    fn mark(&mut self, editor: &Entity<EditorState>, cx: &mut App) {
        if self.shown.is_empty() && self.marks.is_none() {
            return;
        }
        let color = cx.theme().highlight_theme.style.status.warning(cx);
        let len = editor.read(cx).text().len();
        let all = self.shown.within(0..len).map(|(range, _)| range);
        let marks = spread(all, len / MAX_MARKS).map(|range| {
            OverviewRulerDecoration::new(range)
                .with_lane(OverviewRulerLane::Right)
                .with_color(color)
        });
        let marks = marks.collect();
        match &self.marks {
            Some(collection) => collection.set(marks, cx),
            None => {
                self.marks = Some(editor.update(cx, |state, cx| {
                    state.create_overview_ruler_decorations_collection(marks, cx)
                }))
            }
        }
    }

    fn show_rows(&mut self, editor: &Entity<EditorState>, rows: Range<usize>, cx: &mut App) {
        editor.update(cx, |state, cx| {
            let rope = state.text().clone();
            let Some(set) = state.diagnostics_mut() else {
                return;
            };
            set.reset(&rope);
            let bytes = rope.line_start_offset(rows.start)
                ..rope.line_end_offset(rows.end.saturating_sub(1).max(rows.start));
            set.extend(self.spelled.within(bytes.clone()).map(|(range, word)| {
                EditorDiagnostic::new(
                    rope.offset_to_position(range.start)..rope.offset_to_position(range.end),
                    format!("Unknown word: {word}"),
                )
                .with_severity(DiagnosticSeverity::Info)
                .with_source("spelling")
            }));
            set.extend(self.shown.within(bytes).map(|(range, ix)| {
                let d = &self.diagnostics[ix];
                let range = shown_range(&rope, range);
                EditorDiagnostic::new(
                    rope.offset_to_position(range.start)..rope.offset_to_position(range.end),
                    d.message(),
                )
                .with_severity(DiagnosticSeverity::Warning)
                .with_code(format!("{}/{}", d.rule.id, d.rule.aliases[0]))
                .with_source(if d.rule.is_ours() {
                    "mdi"
                } else {
                    "markdownlint"
                })
            }));
            cx.notify();
        });
        self.rows = rows;
    }
}

/// Those of `ranges`, in order, that start more than `apart` bytes after the
/// last one kept.
fn spread(
    ranges: impl Iterator<Item = Range<usize>>,
    apart: usize,
) -> impl Iterator<Item = Range<usize>> {
    let mut last: Option<usize> = None;
    ranges.filter(move |range| {
        let kept = last.is_none_or(|last| range.start > last + apart);
        if kept {
            last = Some(range.start);
        }
        kept
    })
}

/// Whether links in files of the folder `dir` are wanted as `<my file.md>`
/// (MDI004), not `my%20file.md`.
pub(crate) fn wants_brackets(dir: Option<&Path>, cx: &App) -> bool {
    // (Not through `ConfigCache`: it gives a bad file's error only once.)
    let keys = match dir.and_then(crate::markdownlint::find) {
        Some(path) => crate::markdownlint::read(&path).unwrap_or_default(),
        None => lint_settings(cx)
            .map(|s| s.rules.clone())
            .unwrap_or_default(),
    };
    let (config, _) = crate::markdownlint::config(&keys);
    lint_enabled(cx) && lint::rule("MDI004").is_some_and(|rule| config.is_enabled(rule))
}

/// As they are now.
pub(crate) fn lint_settings(cx: &App) -> Option<&mdi_core::LintSettings> {
    cx.try_global::<mdi_core::Settings>().map(|s| &s.lint)
}

/// The `"lint"` setting (on without settings, as in tests).
pub(crate) fn lint_enabled(cx: &App) -> bool {
    lint_settings(cx).is_none_or(|s| s.enabled)
}

/// `Ctrl+S` on tab `ix` should fix first: `"fix_on_save"`, lint on, markdown.
pub(crate) fn fixes_on_save(tab: &crate::TabItem, cx: &App) -> bool {
    tab.document.kind == FileKind::Markdown
        && lint_settings(cx).is_some_and(|s| s.enabled && s.fix_on_save)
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
    use super::spread;

    #[test]
    fn marks_are_spread() {
        let at = |starts: &[usize], apart| -> Vec<usize> {
            let ranges = starts.iter().map(|&s| s..s + 1);
            spread(ranges, apart).map(|r| r.start).collect()
        };
        // A short text keeps one a place.
        assert_eq!(at(&[0, 0, 1, 5], 0), [0, 1, 5]);
        assert_eq!(at(&[0, 5, 10, 11, 12, 30], 10), [0, 11, 30]);
    }
}
