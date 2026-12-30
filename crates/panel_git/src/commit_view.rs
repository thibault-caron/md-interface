//! A commit in the main area: its message, who made it and when, then what
//! it changed, file by file. It never changes: read once.

use std::path::PathBuf;

use gpui_kit::component::{
    ActiveTheme as _, Sizable as _,
    button::{Button, ButtonVariants as _},
    diff::{DiffFile, DiffLinePosition, DiffState},
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use mdi_core::OpenMatch;

use crate::{
    counts,
    diff_view::{kit_diff, new_diff, page, side_by_side_button},
    git::Kind,
    kind_letter,
    log::{self, Details, Entry, File},
    patch::sign,
};

pub struct CommitView {
    top: PathBuf,
    entry: Entry,
    /// `None`: not read yet.
    details: Option<Result<Details, String>>,
    shown: Entity<DiffState>,
    /// The message after its first line shows.
    message_open: bool,
    focus: FocusHandle,
    _read: Task<()>,
    _theme: Subscription,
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
            // Written for the kit there too: a big one takes time.
            async move {
                let details = log::details(&top, &id)?;
                let files = details.files.iter();
                let files = files.flat_map(|f| f.patch.files(f.kind, &f.path, f.old.as_deref()));
                let files: Vec<_> = files.collect();
                Ok((details, files))
            }
        });
        let read = cx.spawn(async move |this, cx| {
            let details = read.await;
            this.update(cx, |this, cx| this.set_details(details, cx))
                .ok();
        });
        let (shown, theme) = new_diff(cx);
        Self {
            top,
            entry,
            details: None,
            shown,
            message_open: false,
            _theme: theme,
            focus: cx.focus_handle(),
            _read: read,
        }
    }

    fn set_details(
        &mut self,
        read: Result<(Details, Vec<DiffFile>), String>,
        cx: &mut Context<Self>,
    ) {
        self.details = Some(read.map(|(details, files)| {
            self.shown
                .update(cx, |shown, cx| shown.set_files(files, cx));
            details
        }));
        cx.notify();
    }

    fn short_id(&self) -> &str {
        self.entry.id.get(..8).unwrap_or(&self.entry.id)
    }

    /// Whether the whole message shows, for the UI tests.
    #[doc(hidden)]
    pub fn message_open(&self) -> bool {
        self.message_open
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
        let mut out = format!("{}\n{}\n", details.subject, details.body);
        for file in &details.files {
            out += &format!("== {}\n", file.path);
            out.extend(file.patch.note.map(|note| format!("{note}\n")));
            for line in &file.patch.lines {
                out += &format!("{}{}\n", sign(line.tag), line.text);
            }
        }
        out
    }

    fn file(&self, path: &str) -> Option<&File> {
        let details = self.details.as_ref()?.as_ref().ok()?;
        details.files.iter().find(|file| file.path == path)
    }

    /// Opens a file as it is now, at a line, from 1.
    fn open(&self, path: &str, line: usize, cx: &mut Context<Self>) {
        cx.emit(OpenMatch {
            path: self.top.join(path),
            place: Some((line.saturating_sub(1), 0..0)),
        });
    }

    fn open_line(&self, line: &DiffLinePosition, cx: &mut Context<Self>) {
        if let Some(file) = self.file(line.path()).filter(|f| f.kind != Kind::Deleted)
            && let Some(at) = file.patch.line_to_open(line)
        {
            self.open(&file.path, at, cx);
        }
    }

    fn render_about(&self, details: &Details, cx: &mut Context<Self>) -> Div {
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
        let line = div().flex().flex_wrap().items_center().gap_x_3().text_sm();
        div()
            .flex()
            .flex_col()
            .gap_2()
            .px_3()
            .py_2()
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap_3()
                    .child(self.render_subject(details, cx))
                    .child(side_by_side_button(&self.shown, cx)),
            )
            .when(self.message_open && !details.body.is_empty(), |d| {
                d.child(div().pl_5().text_sm().child(details.body.clone()))
            })
            .child(
                line.text_color(muted)
                    .child(format!("{} <{}>", details.author, details.email))
                    .child(details.date.clone())
                    .child(copy)
                    .children(self.entry.refs.iter().map(|name| ref_tag(name, cx)))
                    .child(files)
                    .child(counts(Some(all), cx))
                    .when(details.parents > 1, |d| {
                        d.child("A merge: what it brought to the branch")
                    }),
            )
    }

    /// The first line of the message; a click shows the others.
    fn render_subject(&self, details: &Details, cx: &mut Context<Self>) -> AnyElement {
        let subject = div()
            .flex_1()
            .min_w_0()
            .font_weight(FontWeight::SEMIBOLD)
            .child(details.subject.clone());
        if details.body.is_empty() {
            return subject.into_any_element();
        }
        let arrow = if self.message_open { "▾" } else { "▸" };
        div()
            .id("message")
            .debug_selector(|| "commit-message".into())
            .flex()
            .flex_1()
            .min_w_0()
            .cursor_pointer()
            .on_click(cx.listener(|this, _, _, cx| {
                this.message_open = !this.message_open;
                cx.notify();
            }))
            .child(
                div()
                    .flex_none()
                    .w_5()
                    .text_color(cx.theme().muted_foreground)
                    .child(arrow),
            )
            .child(subject)
            .into_any_element()
    }

    /// After its name and counts.
    fn render_file_end(&self, file: &DiffFile, cx: &mut Context<Self>) -> Div {
        let muted = cx.theme().muted_foreground;
        let end = div().flex().items_center().gap_2().text_xs();
        let Some(file) = self.file(file.path()) else {
            return end;
        };
        let empty = file.patch.lines.is_empty();
        let end = end
            .children(empty.then(|| counts(file.lines, cx)))
            .children(
                file.patch
                    .note
                    .filter(|_| !empty)
                    .map(|note| div().text_color(muted).child(note)),
            );
        if file.kind == Kind::Deleted {
            return end;
        }
        let (path, line) = (file.path.clone(), file.patch.first_change());
        end.child(
            Button::new("open-file")
                .xsmall()
                .label("Open file")
                .on_click(cx.listener(move |this, _, _, cx| this.open(&path, line, cx))),
        )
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
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = page("git-commit-view", &self.focus, &self.shown, window, cx);
        let details = match &self.details {
            None => return page.child(shared::ui::placeholder("", cx)),
            Some(Err(said)) => return page.child(shared::ui::placeholder(said.clone(), cx)),
            Some(Ok(details)) => details,
        };
        let this = cx.entity().downgrade();
        let diff = kit_diff(&self.shown)
            .render_header_prefix({
                let this = this.clone();
                move |file, _, cx| {
                    let view = this.upgrade();
                    let kind = view.and_then(|v| Some(v.read(cx).file(file.path())?.kind));
                    let (letter, color) = kind_letter(kind.unwrap_or(Kind::Modified), cx.theme());
                    div().w(px(12.)).text_color(color).child(letter)
                }
            })
            .render_header_suffix({
                let this = this.clone();
                move |file, _, cx| {
                    let end = this.update(cx, |this, cx| this.render_file_end(file, cx));
                    end.unwrap_or_else(|_| div())
                }
            })
            .notice({
                let this = this.clone();
                move |file, _, cx| {
                    let note = this.upgrade()?.read(cx).file(file.path())?.patch.note?;
                    let muted = cx.theme().muted_foreground;
                    Some(div().px_3().py_1().text_sm().text_color(muted).child(note))
                }
            })
            .on_line_click(move |line, event, _, cx| {
                if event.click_count() == 2 {
                    this.update(cx, |this, cx| this.open_line(line, cx)).ok();
                }
            });
        // A long message scrolls apart.
        page.child(
            div()
                .id("about")
                .flex_shrink_0()
                .max_h(relative(0.4))
                .overflow_y_scroll()
                .child(self.render_about(details, cx)),
        )
        .child(div().flex_1().min_h_0().child(diff))
    }
}
