//! A commit in the main area: its message, who made it and when, then what
//! it changed, file by file. It never changes: read once.

use std::path::PathBuf;

use gpui_kit::component::{ActiveTheme as _, Sizable as _, button::Button, button::ButtonVariants};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use mdi_core::OpenMatch;

use crate::{
    counts,
    diff_view::{line_row, page, sign},
    git::Kind,
    kind_letter,
    log::{self, Details, Entry},
};

/// A row of the view.
#[derive(Clone, Copy)]
enum Row {
    About,
    File(usize),
    /// Why a file has no line, or not all.
    Note(usize),
    Line(usize, usize),
}

pub struct CommitView {
    top: PathBuf,
    entry: Entry,
    /// `None`: not read yet.
    details: Option<Result<Details, String>>,
    rows: Vec<Row>,
    list: ListState,
    focus: FocusHandle,
    _read: Task<()>,
}

/// To open a file.
impl EventEmitter<OpenMatch> for CommitView {}

impl Focusable for CommitView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl CommitView {
    pub(crate) fn new(top: PathBuf, entry: Entry, cx: &mut Context<Self>) -> Self {
        let read = cx.background_spawn({
            let (top, id) = (top.clone(), entry.id.clone());
            async move { log::details(&top, &id) }
        });
        let read = cx.spawn(async move |this, cx| {
            let details = read.await;
            this.update(cx, |this, cx| this.set_details(details, cx))
                .ok();
        });
        Self {
            top,
            entry,
            details: None,
            rows: Vec::new(),
            list: ListState::new(0, ListAlignment::Top, px(400.)),
            focus: cx.focus_handle(),
            _read: read,
        }
    }

    fn set_details(&mut self, details: Result<Details, String>, cx: &mut Context<Self>) {
        if let Ok(details) = &details {
            self.rows.push(Row::About);
            for (ix, file) in details.files.iter().enumerate() {
                self.rows.push(Row::File(ix));
                self.rows.extend(file.patch.note.map(|_| Row::Note(ix)));
                let lines = 0..file.patch.lines.len();
                self.rows.extend(lines.map(|line| Row::Line(ix, line)));
            }
        }
        self.list.reset(self.rows.len());
        self.details = Some(details);
        cx.notify();
    }

    fn short_id(&self) -> &str {
        self.entry.id.get(..8).unwrap_or(&self.entry.id)
    }

    pub fn title(&self) -> SharedString {
        format!("{} (commit)", self.short_id()).into()
    }

    /// What it shows, for the UI tests.
    #[doc(hidden)]
    pub fn text(&self) -> String {
        let Some(Ok(details)) = &self.details else {
            return String::new();
        };
        let rows = self.rows.iter().map(|row| match *row {
            Row::About => format!("{}\n{}\n", details.subject, details.body),
            Row::File(ix) => format!("== {}\n", details.files[ix].path),
            Row::Note(ix) => format!("{}\n", details.files[ix].patch.note.unwrap_or_default()),
            Row::Line(ix, line) => {
                let line = &details.files[ix].patch.lines[line];
                format!("{}{}\n", sign(line.tag), line.text)
            }
        });
        rows.collect()
    }

    /// Opens the file `ix` as it is now, at a line, from 1.
    fn open(&self, ix: usize, line: usize, cx: &mut Context<Self>) {
        if let Some(Ok(details)) = &self.details {
            cx.emit(OpenMatch {
                path: self.top.join(&details.files[ix].path),
                place: Some((line.saturating_sub(1), 0..0)),
            });
        }
    }

    fn render_row(&mut self, ix: usize, cx: &mut Context<Self>) -> AnyElement {
        let (Some(Ok(details)), Some(&row)) = (&self.details, self.rows.get(ix)) else {
            return div().into_any_element();
        };
        let muted = cx.theme().muted_foreground;
        match row {
            Row::About => self.render_about(details, cx).into_any_element(),
            Row::File(file) => self.render_file(file, details, cx).into_any_element(),
            Row::Note(file) => {
                let note = details.files[file].patch.note.unwrap_or_default();
                let row = div().px_3().py_1().text_sm().text_color(muted);
                row.child(note).into_any_element()
            }
            Row::Line(file, line) => {
                let line = &details.files[file].patch.lines[line];
                let at = line.new;
                line_row(ix, line, cx)
                    .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                        if let Some(at) = at.filter(|_| event.click_count() == 2) {
                            this.open(file, at, cx);
                        }
                    }))
                    .into_any_element()
            }
        }
    }

    fn render_about(&self, details: &Details, cx: &App) -> Div {
        let theme = cx.theme();
        let muted = theme.muted_foreground;
        let all = details.files.iter().filter_map(|f| f.lines);
        let all = all.fold((0, 0), |all, one| (all.0 + one.0, all.1 + one.1));
        let files = match details.files.len() {
            0 => "No files changed".to_string(),
            1 => "1 file changed".to_string(),
            count => format!("{count} files changed"),
        };
        let id = self.entry.id.clone();
        let copy = Button::new("copy-id")
            .ghost()
            .xsmall()
            .label(self.short_id().to_string())
            .tooltip("Copy the commit's full id")
            .on_click(move |_, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(id.clone())));
        let line = || div().flex().flex_wrap().items_center().gap_3().text_sm();
        div()
            .flex()
            .flex_col()
            .gap_2()
            .px_3()
            .py_3()
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(details.subject.clone()),
            )
            .when(!details.body.is_empty(), |d| {
                d.child(div().text_sm().child(details.body.clone()))
            })
            .child(
                line()
                    .text_color(muted)
                    .child(format!("{} <{}>", details.author, details.email))
                    .child(details.date.clone())
                    .child(copy)
                    .children(self.entry.refs.iter().map(|name| ref_tag(name, cx))),
            )
            .child(
                line()
                    .text_color(muted)
                    .child(files)
                    .child(counts(Some(all), cx))
                    .when(details.parents > 1, |d| {
                        d.child("A merge: what it brought to the branch")
                    }),
            )
    }

    fn render_file(&self, ix: usize, details: &Details, cx: &mut Context<Self>) -> Div {
        let file = &details.files[ix];
        let theme = cx.theme();
        let (letter, color) = kind_letter(file.kind, theme);
        let path = match &file.old {
            Some(old) => format!("{old} → {}", file.path),
            None => file.path.clone(),
        };
        div()
            .flex()
            .w_full()
            .items_center()
            .gap_2()
            .px_3()
            .py_1()
            .border_t_1()
            .border_color(theme.border)
            .bg(theme.muted)
            .text_sm()
            .child(div().w(px(12.)).text_color(color).child(letter))
            .child(div().min_w_0().truncate().child(path))
            .child(counts(file.lines, cx))
            .child(div().flex_1())
            .when(file.kind != Kind::Deleted, |d| {
                d.child(
                    Button::new(("open-file", ix))
                        .xsmall()
                        .label("Open file")
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let line = this.first_change(ix);
                            this.open(ix, line, cx)
                        })),
                )
            })
    }

    fn first_change(&self, ix: usize) -> usize {
        match &self.details {
            Some(Ok(details)) => details.files[ix].patch.first_change(),
            _ => 1,
        }
    }
}

/// A branch or a tag.
pub(crate) fn ref_tag(name: &str, cx: &App) -> Div {
    let theme = cx.theme();
    div()
        .flex_shrink_0()
        .max_w(px(140.))
        .truncate()
        .px_1()
        .rounded_sm()
        .text_xs()
        .bg(theme.muted)
        .text_color(theme.foreground)
        .child(name.to_string())
}

impl Render for CommitView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let shown = match &self.details {
            None => shared::ui::placeholder("", cx).into_any_element(),
            Some(Err(said)) => shared::ui::placeholder(said.clone(), cx).into_any_element(),
            Some(Ok(_)) => list(
                self.list.clone(),
                cx.processor(|this, ix, _, cx| this.render_row(ix, cx)),
            )
            .size_full()
            .into_any_element(),
        };
        page("git-commit-view", &self.focus, |this: &Self| &this.list, cx).child(shown)
    }
}
