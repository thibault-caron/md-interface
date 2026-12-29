//! Replacing in the folder. The list shows every change before it is made
//! and nothing else is changed: open files in their editors, the others on
//! disk, unless their text is no longer the one searched.

use std::{
    collections::{HashMap, HashSet},
    io,
    ops::Range,
    path::PathBuf,
};

use futures::FutureExt as _;
use gpui_kit::component::{
    Disableable as _, Selectable as _, Sizable as _,
    button::{Button, ButtonVariants as _},
    checkbox::Checkbox,
    input::{Input, InputState},
};
use gpui_kit::*;
use mdi_core::{Edit, EditOpenFiles, Transaction, Writing, actions::ReplaceInFolder};
use mdi_search::{MAX_MATCHES, Matches};

use crate::{Found, SearchPanel};

/// The replace field and what goes with it.
pub(crate) struct Replace {
    pub shown: bool,
    pub with: Entity<InputState>,
    /// The matches not to replace: file and match, by index in the results.
    pub left_out: HashSet<(usize, usize)>,
    /// Asking, or writing files.
    pub busy: bool,
    /// What the last one did.
    pub done: Option<String>,
}

/// The changes of one file.
struct Change {
    path: PathBuf,
    fingerprint: u64,
    ranges: Vec<Range<usize>>,
}

/// What was done, to tell.
#[derive(Clone, Default)]
struct Outcome {
    matches: usize,
    files: usize,
    /// Of `files`, those changed in their editor.
    open: usize,
    /// The files not changed, and why.
    failed: Vec<String>,
}

impl Outcome {
    fn add(&mut self, change: &Change, open: bool, result: io::Result<bool>) {
        let why = match result {
            Ok(true) => {
                self.matches += change.ranges.len();
                self.files += 1;
                self.open += usize::from(open);
                return;
            }
            Ok(false) => "changed since the search".to_string(),
            Err(err) => err.to_string(),
        };
        let name = change.path.file_name().unwrap_or_default();
        self.failed
            .push(format!("{}: {why}", name.to_string_lossy()));
    }

    fn message(&self) -> String {
        let (matches, files) = (matches(self.matches), files(self.files));
        let mut text = format!("Replaced {matches} in {files}.");
        if self.open > 0 {
            text += &format!(" Open and not saved: {}.", self.open);
        }
        if let Some(first) = self.failed.first() {
            text += &format!(" Not changed: {first}");
            if self.failed.len() > 1 {
                text += &format!(", and {} more", self.failed.len() - 1);
            }
            text += ".";
        }
        text
    }
}

fn matches(count: usize) -> String {
    match count {
        1 => "1 match".into(),
        _ => format!("{count} matches"),
    }
}

pub(crate) fn files(count: usize) -> String {
    match count {
        1 => "1 file".into(),
        _ => format!("{count} files"),
    }
}

/// Writes one file. False if its text is not the one searched any more.
fn write(change: &Change, with: &str) -> io::Result<bool> {
    let content = std::fs::read(&change.path)?;
    let new = mdi_search::replace(&content, change.fingerprint, &change.ranges, with);
    match new {
        Some(new) => mdi_core::write_atomic(&change.path, &new).map(|_| true),
        None => Ok(false),
    }
}

impl SearchPanel {
    /// Shows the replace field, with the keyboard in the first field to
    /// fill.
    pub fn show_replace(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.replace.shown {
            self.set_replace(true, cx);
        }
        let field = match self.input.read(cx).value().is_empty() {
            true => &self.input,
            false => &self.replace.with,
        };
        let focus = field.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
    }

    /// Replacing finds only the exact text: searches again.
    pub(crate) fn set_replace(&mut self, shown: bool, cx: &mut Context<Self>) {
        self.replace.shown = shown;
        self.show(None, true, cx);
        self.start(std::time::Duration::ZERO, true, cx);
    }

    /// The matches found and not left out.
    fn to_replace(&self) -> usize {
        match &self.found {
            Some(Found::ToReplace(found)) => {
                let all: usize = found.files.iter().map(|f| f.matches.len()).sum();
                all - self.replace.left_out.len()
            }
            _ => 0,
        }
    }

    fn can_replace(&self) -> bool {
        // While a search runs, the list is not of what is typed.
        self.replace.shown && !self.replace.busy && self.running.is_none() && self.to_replace() > 0
    }

    pub(crate) fn replace_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Found::ToReplace(found)) = &self.found else {
            return;
        };
        if !self.can_replace() {
            return;
        }
        let left_out = &self.replace.left_out;
        let changes: Vec<Change> = (found.files.iter().enumerate())
            .map(|(ix, file)| Change {
                path: file.path.clone(),
                fingerprint: file.fingerprint,
                ranges: (file.matches.iter().enumerate())
                    .filter(|(n, _)| !left_out.contains(&(ix, *n)))
                    .map(|(_, found)| found.range.clone())
                    .collect(),
            })
            .filter(|change| !change.ranges.is_empty())
            .collect();
        let with = self.replace.with.read(cx).value().to_string();

        let open: HashSet<PathBuf> = (self.open)(cx).into_iter().map(|(path, _)| path).collect();
        let closed = changes.iter().filter(|c| !open.contains(&c.path)).count();
        let answer = (closed > 0).then(|| {
            let message = format!(
                "Replace {} in {}?",
                matches(self.to_replace()),
                files(changes.len())
            );
            let detail = match closed == changes.len() {
                true => "These files are not open: this can't be undone.".to_string(),
                false => format!("{} not open: there it can't be undone.", files(closed)),
            };
            let buttons = ["Replace", "Cancel"];
            window.prompt(PromptLevel::Warning, &message, Some(&detail), &buttons, cx)
        });
        self.replace.busy = true;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let agreed = match answer {
                Some(answer) => answer.await.ok() == Some(0),
                None => true,
            };
            let mut outcome = None;
            if agreed {
                let started = this.update(cx, |this, cx| {
                    let (mut done, closed) = this.change_open(changes, &with, cx);
                    let writing = cx.background_spawn(async move {
                        for change in &closed {
                            done.add(change, false, write(change, &with));
                        }
                        done
                    });
                    let writing = writing.shared();
                    let ended = writing.clone().map(drop);
                    cx.emit(Writing(cx.background_spawn(ended).shared()));
                    writing
                });
                let Ok(writing) = started else {
                    return;
                };
                outcome = Some(writing.await);
            }
            this.update_in(cx, |this, window, cx| {
                this.replace.busy = false;
                if let Some(outcome) = outcome {
                    // No new search: it could find the matches again (`a`
                    // by `ab`), and a second `Enter` replace them again.
                    this.running = None;
                    this.show(None, true, cx);
                    this.replace.done = Some(outcome.message());
                }
                // The prompt took the keyboard.
                if window.focused(cx).is_none() {
                    let focus = this.replace.with.read(cx).focus_handle(cx);
                    window.focus(&focus, cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Changes the open files; returns the changes of the others.
    fn change_open(
        &self,
        changes: Vec<Change>,
        with: &str,
        cx: &mut Context<Self>,
    ) -> (Outcome, Vec<Change>) {
        let open: HashMap<_, _> = (self.open)(cx).into_iter().collect();
        let (mut outcome, mut closed, mut edits) = (Outcome::default(), Vec::new(), Vec::new());
        for change in changes {
            let Some(text) = open.get(&change.path) else {
                closed.push(change);
                continue;
            };
            let text = text.to_string();
            let same = mdi_search::fingerprint(text.as_bytes()) == change.fingerprint;
            if same {
                let ranges = change.ranges.iter();
                let edit = ranges.map(|range| Edit::new(range.clone(), with));
                edits.push((change.path.clone(), Transaction::new(edit.collect())));
            }
            outcome.add(&change, true, Ok(same));
        }
        if !edits.is_empty() {
            cx.emit(EditOpenFiles(edits));
        }
        (outcome, closed)
    }

    /// The line under the fields, to replace.
    pub(crate) fn replace_summary(&self, found: &Matches) -> String {
        let count = found.files.iter().map(|f| f.matches.len()).sum();
        match (found.too_many, count) {
            (true, _) => format!("More than {MAX_MATCHES} matches: search for something longer"),
            (_, 0) => "No results (case and accents count)".into(),
            _ => format!("{} in {}", matches(count), files(found.files.len())),
        }
    }

    /// The button that shows or hides the replace field.
    pub(crate) fn replace_toggle(&self, cx: &mut Context<Self>) -> impl IntoElement {
        Button::new("toggle-replace")
            .ghost()
            .small()
            .icon(gpui_kit::assets::IconName::Replace)
            .selected(self.replace.shown)
            .tooltip_with_action("Replace in folder", &ReplaceInFolder, None)
            .on_click(cx.listener(|this, _, window, cx| match this.replace.shown {
                true => this.hide_replace(window, cx),
                false => this.show_replace(window, cx),
            }))
    }

    pub(crate) fn hide_replace(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.set_replace(false, cx);
        let focus = self.input.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
    }

    /// The replace field and its button.
    pub(crate) fn replace_row(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let label = match (self.replace.busy, self.to_replace()) {
            (true, _) => "Replacing…".to_string(),
            (_, 0) => "Replace".to_string(),
            (_, count) => format!("Replace {count}"),
        };
        div()
            .flex()
            .items_center()
            .gap_1()
            .px_2()
            .pb_2()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(Input::new(&self.replace.with)),
            )
            .child(
                Button::new("replace-all")
                    .small()
                    .label(label)
                    .disabled(!self.can_replace())
                    .on_click(cx.listener(|this, _, window, cx| this.replace_all(window, cx))),
            )
    }

    /// The box to leave out a match, or every match of a file (`None`).
    pub(crate) fn include_box(
        &self,
        file: usize,
        one: Option<usize>,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let Some(Found::ToReplace(found)) = &self.found else {
            return None;
        };
        let covered = match one {
            Some(one) => one..one + 1,
            None => 0..found.files[file].matches.len(),
        };
        let left_out = &self.replace.left_out;
        let checked = covered.clone().any(|n| !left_out.contains(&(file, n)));
        let id = ("include", (file << 20) + one.map_or(0, |n| n + 1));
        let toggle = cx.listener(move |this, checked: &bool, _, cx| {
            // The list is about to change, or being replaced.
            if this.running.is_some() || this.replace.busy {
                return;
            }
            for n in covered.clone() {
                match checked {
                    true => this.replace.left_out.remove(&(file, n)),
                    false => this.replace.left_out.insert((file, n)),
                };
            }
            cx.notify();
        });
        Some(
            div()
                .id(id)
                .debug_selector(|| format!("include-{file}-{one:?}"))
                .flex_shrink_0()
                // Not a click on the row, which opens the file.
                .on_click(|_, _, cx| cx.stop_propagation())
                .child(
                    Checkbox::new("box")
                        .small()
                        .tab_stop(false)
                        .checked(checked)
                        .on_change(toggle),
                ),
        )
    }
}

/// A line as it will be: the match struck out, then the new text.
pub(crate) fn changed_line(
    excerpt: &str,
    found: Range<usize>,
    with: &str,
    (old, new): (Hsla, Hsla),
) -> StyledText {
    let text = format!("{}{with}{}", &excerpt[..found.end], &excerpt[found.end..]);
    let added = found.end..found.end + with.len();
    let removed = HighlightStyle {
        color: Some(old),
        strikethrough: Some(StrikethroughStyle {
            thickness: px(1.),
            color: Some(old),
        }),
        ..Default::default()
    };
    let mut marks = vec![(found, removed)];
    if !added.is_empty() {
        marks.push((added, HighlightStyle::color(new)));
    }
    StyledText::new(text).with_highlights(marks)
}
