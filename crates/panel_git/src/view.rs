//! How the panel is drawn.

use super::*;

impl GitPanel {
    pub(super) fn tick(
        &self,
        staged: bool,
        ticked: Ticked,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let list = if staged { "staged" } else { "changed" };
        let name = format!("{list}-{}", ticked.name());
        let id = SharedString::from(name.clone());
        let change = cx.listener(move |this, _: &bool, window, cx| {
            this.move_over(staged, &ticked, window, cx)
        });
        shared::ui::row_box(id, name, staged, change)
    }

    /// Shown when the mouse is on the row.
    pub(super) fn discard_button(
        &self,
        ticked: Ticked,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        if !self.can_discard(&ticked) {
            return None;
        }
        let name = format!("discard-{}", ticked.name());
        let button = Button::new("discard")
            .ghost()
            .xsmall()
            .icon(IconName::Undo2)
            .tooltip("Discard the changes")
            .on_click(cx.listener(move |this, _, window, cx| this.discard(&ticked, window, cx)));
        let around = div()
            .id(SharedString::from(name.clone()))
            .debug_selector(|| name)
            .flex_shrink_0()
            .invisible()
            .group_hover(ROW_GROUP, |s| s.visible())
            // Not a click on the row.
            .on_click(|_, _, cx| cx.stop_propagation())
            .child(button);
        Some(around)
    }

    /// Whether one of these changes, not staged, can be.
    fn can_discard(&self, ticked: &Ticked) -> bool {
        let list = self.list(false);
        match ticked {
            Ticked::All => list.iter().any(can_discard),
            // Sorted: not the whole list for each row.
            Ticked::Folder(path) => {
                let from = list.partition_point(|c| c.path < *path);
                let inside = list[from..].iter().take_while(|c| c.path.starts_with(path));
                inside.into_iter().any(can_discard)
            }
            Ticked::File(path) => {
                let at = list.binary_search_by(|c| c.path.cmp(path));
                at.is_ok_and(|ix| can_discard(&list[ix]))
            }
        }
    }

    /// The right-click menu of a row.
    fn row_menu(
        &self,
        staged: bool,
        ticked: Ticked,
        cx: &mut Context<Self>,
    ) -> impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + use<> {
        let this = cx.weak_entity();
        let path = match &ticked {
            Ticked::All => None,
            Ticked::Folder(path) | Ticked::File(path) => {
                self.status().map(|status| status.top.join(path))
            }
        };
        move |popup, _, cx| {
            let Some(panel) = this.upgrade() else {
                return popup;
            };
            let discards = !staged && panel.read(cx).can_discard(&ticked);
            let name = if staged { "Unstage" } else { "Stage" };
            let (panel, one) = (this.clone(), ticked.clone());
            let popup = popup.item(menu::item(name, move |window, cx| {
                panel
                    .update(cx, |this, cx| this.move_over(staged, &one, window, cx))
                    .ok();
            }));
            let (panel, one) = (this.clone(), ticked.clone());
            let discard = menu::item("Discard Changes…", move |window, cx| {
                panel
                    .update(cx, |this, cx| this.discard(&one, window, cx))
                    .ok();
            });
            let popup = match staged {
                true => popup,
                false => popup.item(discard.disabled(!discards)),
            };
            let Some(path) = &path else {
                return popup;
            };
            let root = this.read_with(cx, |this, _| this.root.clone()).ok();
            let popup = menu::copy_path(popup.separator(), path, root.as_deref());
            popup.item(menu::reveal_item(path).disabled(!path.exists()))
        }
    }

    pub(super) fn render_rows(
        &mut self,
        range: Range<usize>,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let shown = self.diff.upgrade().map(|diff| {
            let diff = diff.read(cx);
            (diff.staged, diff.change.path.clone())
        });
        range
            .filter_map(|ix| {
                let row = match self.rows.get(ix)? {
                    Row::Title { .. } => shared::ui::list_title(ix),
                    Row::Node { .. } => shared::ui::list_row(ix, cx),
                };
                let row = row.group(ROW_GROUP).gap_2().px_2();
                let discard = |ticked: Ticked, staged: bool, cx: &mut Context<Self>| {
                    let button = (!staged).then(|| self.discard_button(ticked, cx));
                    button.flatten()
                };
                let theme = cx.theme();
                let (hover, muted) = (theme.accent, theme.muted_foreground);
                let indent = |depth: usize| px(8. + depth as f32 * 12.);
                Some(match self.rows.get(ix)? {
                    &Row::Title { staged } => {
                        let name = if staged { "Staged" } else { "Not staged" };
                        let list = self.list(staged);
                        let lines = list.iter().filter_map(|c| c.lines);
                        let all = lines.fold((0, 0), |all, one| (all.0 + one.0, all.1 + one.1));
                        row.text_color(muted)
                            .child(self.tick(staged, Ticked::All, cx))
                            .child(div().flex_1().child(format!("{name} ({})", list.len())))
                            .children(discard(Ticked::All, staged, cx))
                            .child(counts(Some(all), cx))
                            .context_menu(self.row_menu(staged, Ticked::All, cx))
                            .into_any_element()
                    }
                    Row::Node {
                        staged,
                        node:
                            Node::Folder {
                                path,
                                name,
                                depth,
                                open,
                            },
                    } => {
                        let (staged, path) = (*staged, path.clone());
                        let menu = self.row_menu(staged, Ticked::Folder(path.clone()), cx);
                        row.pl(indent(*depth))
                            .child(self.tick(staged, Ticked::Folder(path.clone()), cx))
                            .child(div().w(px(12.)).text_color(muted).child(if *open {
                                "▾"
                            } else {
                                "▸"
                            }))
                            .child(div().flex_1().min_w_0().truncate().child(name.clone()))
                            .children(discard(Ticked::Folder(path.clone()), staged, cx))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.toggle_folder(staged, path.clone(), cx)
                            }))
                            .context_menu(menu)
                            .into_any_element()
                    }
                    &Row::Node {
                        staged,
                        node: Node::File { ix, depth },
                    } => {
                        let change = self.list(staged).get(ix)?;
                        let (letter, color) = kind_letter(change.kind, theme);
                        let path = change.path.clone();
                        let folder = path.strip_suffix(change.name()).filter(|_| self.as_list);
                        let folder = folder.unwrap_or_default().trim_end_matches('/').to_string();
                        let deleted = change.kind == Kind::Deleted;
                        let selected =
                            (shown.as_ref()).is_some_and(|(s, p)| *s == staged && *p == path);
                        let selector = format!("open-{path}");
                        let menu = self.row_menu(staged, Ticked::File(path.clone()), cx);
                        row.pl(indent(depth))
                            .debug_selector(|| selector)
                            .when(selected, |d| d.bg(hover))
                            .child(self.tick(staged, Ticked::File(path.clone()), cx))
                            .child(div().w(px(12.)).text_color(color).child(letter))
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .when(deleted, |d| d.line_through())
                                    .child(change.name().to_string()),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_color(muted)
                                    .child(folder),
                            )
                            .children(discard(Ticked::File(path.clone()), staged, cx))
                            .child(counts(change.lines, cx))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.open(staged, &path, window, cx)
                            }))
                            .context_menu(menu)
                            .into_any_element()
                    }
                })
            })
            .collect()
    }

    /// The branch, then what goes to and comes from the remote repository,
    /// with the count of commits.
    pub(super) fn render_branch(&self, cx: &mut Context<Self>) -> Div {
        let row = div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .gap_1()
            .px_2()
            .pb_2()
            .text_sm()
            .text_color(cx.theme().muted_foreground);
        let Some(status) = self.status() else {
            return row;
        };
        let name = |text: String| div().flex_1().min_w_0().pl_1().truncate().child(text);
        if let Some(doing) = self.stoppable() {
            let stop = Button::new("git-stop")
                .debug_selector(|| "git-stop".into())
                .xsmall()
                .label("Stop")
                .on_click(cx.listener(|this, _, _, _| this.stop()));
            return row
                .child(name(doing.label.into()))
                .when(doing.can_stop, |row| row.child(stop));
        }
        let on_a_branch = !status.detached && !status.head.is_empty();
        let count = |arrow: &str, count: usize| match count {
            0 => arrow.to_string(),
            _ => format!("{arrow}{count}"),
        };
        let button = |what: Remote, id: &'static str, label: String, tooltip, enabled: bool| {
            Button::new(id)
                .debug_selector(move || id.into())
                .ghost()
                .xsmall()
                .label(label)
                .tooltip(tooltip)
                .disabled(!enabled || self.busy)
                .on_click(cx.listener(move |this, _, _, cx| this.act(what, cx)))
        };
        let push = match status.published {
            true => (count("↑", status.ahead), "Push the commits"),
            false => ("Publish".into(), "Push this branch for the first time"),
        };
        let can_push = on_a_branch && (status.ahead > 0 || !status.published);
        let there = status.remote.is_some();
        row.child(name(status.branch.clone()))
            .when(there, |row| {
                let look = "Fetch: look for new commits, without taking them";
                let take = "Pull: take the new commits";
                let down = count("↓", status.behind);
                row.child(button(
                    Remote::Fetch,
                    "git-fetch",
                    "Fetch".into(),
                    look,
                    true,
                ))
                .child(button(
                    Remote::Pull,
                    "git-pull",
                    down,
                    take,
                    status.published,
                ))
            })
            .child(button(Remote::Push, "git-push", push.0, push.1, can_push))
    }

    /// Why the last action failed, or what it did.
    pub(super) fn render_said(&self, cx: &App) -> Option<Stateful<Div>> {
        let (muted, danger) = (cx.theme().muted_foreground, cx.theme().danger);
        let failed = match &self.status {
            Some(Err(Error::Failed(said))) => Some(said.clone().into()),
            _ => self.failed.clone(),
        };
        let color = if failed.is_some() { danger } else { muted };
        let said = failed.or_else(|| self.done.clone())?;
        // A hook can say a lot.
        let said = div()
            .id("git-said")
            .flex_shrink_0()
            .max_h(px(160.))
            .overflow_y_scroll()
            .px_3()
            .pb_2()
            .text_xs()
            .text_color(color)
            .child(said);
        Some(said)
    }

    /// The two tabs.
    pub(super) fn render_tabs(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let tab = |label: &'static str, history: bool| {
            Button::new(label)
                .debug_selector(move || label.into())
                .ghost()
                .xsmall()
                .label(label)
                .selected(self.history.shown == history)
                .on_click(
                    cx.listener(move |this, _, window, cx| this.show_history(history, window, cx)),
                )
        };
        div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .gap_1()
            .p_2()
            .child(tab("Changes", false))
            .child(tab("History", true))
    }

    pub(super) fn commit_button(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let working = self.committing.is_some() || (self.busy && self.doing.is_none());
        let label = match (working, self.list(true).len()) {
            (true, _) => "Working…".to_string(),
            (_, 0) if self.only_a_merge() => "Commit the merge".to_string(),
            (_, 0) => "Commit".to_string(),
            (_, 1) => "Commit 1 file".to_string(),
            (_, count) => format!("Commit {count} files"),
        };
        Button::new("commit")
            .small()
            .primary()
            .label(label)
            .disabled(!self.can_commit(cx))
            // Not `INPUT_CONTEXT`: GPUI never ends reading a `>` there.
            .tooltip_with_action("Commit what is staged", &Commit, None)
            .on_click(cx.listener(|this, _, window, cx| this.commit(window, cx)))
    }
}

impl Render for GitPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // It has the keyboard, so this hides it.
        let hide = |_: &Dismiss, window: &mut Window, cx: &mut App| {
            window.dispatch_action(Box::new(ToggleGitPanel), cx)
        };
        if self.status == Some(Err(Error::NotARepository)) {
            // In place of the field, which may have the keyboard: with
            // nothing there to have it, no key would work.
            let focus = self.keyboard_focus(cx).unwrap_or_else(|| cx.focus_handle());
            return shared::ui::placeholder("Not a git repository", cx)
                .key_context(KEY_CONTEXT)
                .track_focus(&focus)
                .on_action(hide)
                .into_any_element();
        }
        let top = div()
            .flex()
            .flex_col()
            .flex_shrink_0()
            .child(self.render_tabs(cx))
            .child(self.render_branch(cx))
            .children(self.render_said(cx));
        if self.history.shown {
            return div()
                .key_context(KEY_CONTEXT)
                .on_action(hide)
                .size_full()
                .flex()
                .flex_col()
                .child(top)
                .child(self.render_history(cx))
                .into_any_element();
        }
        let clean = self.rows.is_empty() && self.status().is_some();
        div()
            .id("git-panel")
            .key_context(KEY_CONTEXT)
            .on_action(cx.listener(|this, _: &Commit, window, cx| this.commit(window, cx)))
            .on_action(hide)
            .size_full()
            .flex()
            .flex_col()
            .child(top)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .px_2()
                    .pb_2()
                    .child(Textarea::new(&self.message))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .debug_selector(|| "git-commit".into())
                            .child(self.commit_button(cx)),
                    ),
            )
            .child(match clean {
                true if self.only_a_merge() => {
                    shared::ui::placeholder("A merge to commit, without changes", cx)
                }
                true => shared::ui::placeholder("No changes", cx),
                false => div().flex_1().min_h_0().child(
                    uniform_list(
                        "git-rows",
                        self.rows.len(),
                        cx.processor(|this, range: Range<usize>, _, cx| {
                            this.render_rows(range, cx)
                        }),
                    )
                    .size_full(),
                ),
            })
            .into_any_element()
    }
}
