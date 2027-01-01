//! The window's root view: wires the docks, panels and main area together.
//! This is the only place where feature crates meet.

use std::path::PathBuf;

use gpui_kit::component::{ActiveTheme as _, kbd::Kbd};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use main_area::MainArea;
use mdi_core::{
    Dock, DockPosition, OpenMatch, Settings, TemplateWanted, ThemeSetting, ViewMode, actions::*,
};

use crate::palette::{Chosen, Dismissed, Palette};
use crate::windows;

pub struct Workspace {
    focus: FocusHandle,
    pub(crate) main: Entity<MainArea>,
    pub(crate) left: Entity<Dock>,
    pub(crate) right: Entity<Dock>,
    pub(crate) bottom: Entity<Dock>,
    #[cfg(feature = "speech")]
    pub(crate) speech: Entity<crate::speech::Speech>,
    #[cfg(feature = "speech")]
    pub(crate) dictation: Entity<crate::dictation::Dictation>,
    #[cfg(feature = "file-tree")]
    pub(crate) tree: Entity<panel_tree::FileTreePanel>,
    #[cfg(feature = "search")]
    search: Entity<panel_search::SearchPanel>,
    #[cfg(all(feature = "terminal", any(all(test, unix), feature = "speech")))]
    pub(crate) terminal: Entity<panel_terminal::TerminalPanel>,
    #[cfg(all(test, feature = "git"))]
    pub(crate) git: Entity<panel_git::GitPanel>,
    palette: Option<(Entity<Palette>, Subscription)>,
    /// The system's window to choose a folder is open.
    pub(crate) picking: bool,
    pub(crate) keeper: crate::session::Keeper,
    _subscriptions: Vec<Subscription>,
}

impl Workspace {
    pub fn new(
        root: PathBuf,
        file: Option<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let main = cx.new(|cx| MainArea::new(root.clone(), cx));
        main.update(cx, |main, cx| main.watch_files(window, cx));
        let left = cx.new(|cx| Dock::new(DockPosition::Left, cx));
        let right = cx.new(|cx| Dock::new(DockPosition::Right, cx));
        let bottom = cx.new(|cx| Dock::new(DockPosition::Bottom, cx));
        window.set_window_title(&windows::title(&root));
        let this = cx.weak_entity();
        windows::opened(window, &root, this, cx);
        let keeper = crate::session::Keeper::new(root.clone(), cx);
        // The status bar shows which panels are open.
        let dock_changed = |this: &mut Self, _: Entity<Dock>, cx: &mut Context<Self>| {
            this.session_changed(cx);
            cx.notify();
        };
        let mut subscriptions = vec![
            cx.observe(&left, dock_changed),
            cx.observe(&right, dock_changed),
            cx.observe(&bottom, dock_changed),
            cx.observe(&main, |this, _, cx| this.session_changed(cx)),
            cx.subscribe_in(&main, window, |this, _, _: &TemplateWanted, window, cx| {
                this.choose_template(window, cx)
            }),
            cx.observe_window_activation(window, |this, window, cx| {
                if window.is_window_active() {
                    windows::used(window, cx);
                    // Not every drive tells of its changes.
                    this.main
                        .update(cx, |main, cx| main.file_changed(None, window, cx));
                }
            }),
            cx.on_app_quit(|this, cx| {
                this.save_session(cx);
                async {}
            }),
        ];

        // Each panel is optional at compile time (see app/Cargo.toml features).
        #[cfg(feature = "file-tree")]
        let tree = cx.new(|cx| panel_tree::FileTreePanel::new(root.clone(), cx));
        #[cfg(feature = "file-tree")]
        {
            subscriptions.push(cx.subscribe_in(&tree, window, Self::on_open));
            subscriptions.push(cx.subscribe_in(
                &tree,
                window,
                |this, _, event: &mdi_core::FileMoved, window, cx| {
                    this.main
                        .update(cx, |m, cx| m.file_moved(&event.from, &event.to, window, cx))
                },
            ));
            left.update(cx, |dock, cx| dock.add_panel(Box::new(tree.clone()), cx));
        }
        #[cfg(feature = "search")]
        let search = {
            let texts = main.clone();
            let open = move |cx: &App| texts.read(cx).open_texts(cx);
            let search =
                cx.new(|cx| panel_search::SearchPanel::new(root.clone(), open, window, cx));
            subscriptions.push(cx.subscribe_in(&search, window, Self::on_open));
            subscriptions.push(cx.subscribe_in(
                &search,
                window,
                |this, _, event: &mdi_core::EditOpenFiles, window, cx| {
                    this.main
                        .update(cx, |m, cx| m.edit_open(event.clone(), window, cx))
                },
            ));
            subscriptions.push(cx.subscribe(&search, Self::on_writing));
            left.update(cx, |dock, cx| dock.add_panel(Box::new(search.clone()), cx));
            search
        };
        #[cfg(feature = "outline")]
        {
            main.update(cx, |main, _| main.enable_outline());
            let outline = cx.new(|cx| panel_outline::OutlinePanel::new(window, cx));
            subscriptions.push(cx.subscribe_in(&outline, window, Self::on_reveal));
            subscriptions.push(cx.subscribe_in(
                &outline,
                window,
                |this, _, event: &panel_outline::EditSection, window, cx| {
                    let (heading, edit) = (Some(event.heading), event.edit);
                    this.main
                        .update(cx, |main, cx| main.edit_section(heading, edit, window, cx))
                },
            ));
            let panel = outline.clone();
            subscriptions.push(cx.subscribe(
                &main,
                move |_, _, event: &mdi_core::OutlineChanged, cx| {
                    panel.update(cx, |o, cx| {
                        o.set_headings(
                            event.path.clone(),
                            event.headings.clone(),
                            event.section,
                            event.moved,
                            cx,
                        );
                    })
                },
            ));
            let panel = outline.clone();
            subscriptions.push(cx.subscribe(
                &main,
                move |_, _, event: &mdi_core::SectionChanged, cx| {
                    panel.update(cx, |o, cx| o.set_section(event.0, cx))
                },
            ));
            right.update(cx, |dock, cx| dock.add_panel(Box::new(outline), cx));
        }
        #[cfg(feature = "git")]
        cx.set_global(panel_git::DiffColors(|cx| {
            std::sync::Arc::new(main_area::text_colors(cx))
        }));
        #[cfg(feature = "git")]
        let git = cx.new(|cx| panel_git::GitPanel::new(root.clone(), window, cx));
        #[cfg(feature = "git")]
        {
            subscriptions.push(cx.subscribe_in(
                &git,
                window,
                |this, _, panel_git::OpenDiff(diff): &panel_git::OpenDiff, window, cx| {
                    let title = diff.read(cx).title();
                    this.show_guest(diff, title, window, cx)
                },
            ));
            subscriptions.push(cx.subscribe_in(
                &git,
                window,
                |this, _, panel_git::OpenCommit(commit): &panel_git::OpenCommit, window, cx| {
                    let title = commit.read(cx).title();
                    this.show_guest(commit, title, window, cx)
                },
            ));
            subscriptions.push(cx.subscribe(&git, Self::on_writing));
            // It follows the changes only while shown.
            let panel = git.clone();
            subscriptions.push(cx.observe(&right, move |_, right, cx| {
                let shown = right.read(cx).is_panel_visible(panel_git::PANEL_ID, cx);
                panel.update(cx, |git, cx| git.set_shown(shown, cx));
            }));
            right.update(cx, |dock, cx| dock.add_panel(Box::new(git.clone()), cx));
        }
        #[cfg(feature = "terminal")]
        let terminal = cx.new(|cx| panel_terminal::TerminalPanel::new(root.clone(), window, cx));
        #[cfg(feature = "terminal")]
        {
            let terminal = terminal.clone();
            subscriptions.push(cx.subscribe_in(&terminal, window, Self::on_open));
            subscriptions.push(cx.subscribe(
                &terminal,
                |this, _, _: &panel_terminal::AllClosed, cx| {
                    for dock in [&this.right, &this.bottom] {
                        dock.update(cx, |dock, cx| {
                            if dock.is_panel_visible(panel_terminal::PANEL_ID, cx) {
                                dock.toggle(cx);
                            }
                        });
                    }
                },
            ));
            let dock = match mdi_core::UiState::is_on(mdi_core::Choice::TerminalOnTheRight, cx) {
                true => &right,
                false => &bottom,
            };
            dock.update(cx, |dock, cx| {
                if dock.is_empty() {
                    dock.toggle(cx); // start hidden, like Zed
                }
                dock.add_panel(Box::new(terminal), cx);
            });
        }
        let _ = &root; // Unused when every panel is compiled out.

        // A panel hidden while it has the keyboard gives it to the file.
        for dock in [&left, &right, &bottom] {
            subscriptions.push(cx.observe_in(dock, window, |this, dock, window, cx| {
                if dock.read(cx).hidden_has_keyboard(window, cx) {
                    this.main
                        .update(cx, |main, cx| main.focus_active(window, cx));
                }
            }));
        }

        // The microphone goes off with the file or the terminal it writes in.
        #[cfg(feature = "speech")]
        {
            fn check<E>(this: &mut Workspace, _: Entity<E>, cx: &mut Context<Workspace>) {
                this.dictation.update(cx, |d, cx| d.check(cx));
            }
            subscriptions.push(cx.observe(&main, check));
            #[cfg(feature = "terminal")]
            {
                subscriptions.push(cx.observe(&terminal, check));
                subscriptions.extend([&right, &bottom].map(|dock| cx.observe(dock, check)));
            }
        }

        // The second key of `Alt+T` can take its time, unlike GPUI's one
        // second. The status bar shows the first meanwhile. (No key is
        // bound both alone and as the start of others: that would wait.)
        subscriptions.push(cx.observe_pending_input(window, |_, window, cx| {
            let this = cx.entity();
            window.set_pending_input_timeout_paused(&this, true, cx);
            cx.notify();
        }));

        // Before opening the file, which focuses its view.
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        if let Some(session) = keeper.restored() {
            for (dock, state) in [&left, &right, &bottom].into_iter().zip(&session.docks) {
                dock.update(cx, |dock, cx| dock.restore(state, cx));
            }
            main.update(cx, |main, cx| {
                main.restore(session.tabs, session.active, window, cx)
            });
        }
        if let Some(file) = file {
            main.update(cx, |main, cx| main.open(file, window, cx));
        }

        let theme = cx.global::<Settings>().theme;
        crate::theme::apply(theme, window, cx);
        // Follow the desktop when it switches between light and dark.
        subscriptions.push(cx.observe_window_appearance(window, |_, window, cx| {
            if cx.global::<Settings>().theme == ThemeSetting::System {
                crate::theme::apply(ThemeSetting::System, window, cx)
            }
        }));

        // Closing the window asks about its unsaved files first.
        let this = cx.entity().downgrade();
        window.on_window_should_close(cx, move |window, cx| {
            // Never close directly: `close` does once the user has answered.
            this.update(cx, |ws, cx| ws.close(window, cx))
                .map(|_| false)
                .unwrap_or(true)
        });

        Self {
            focus,
            #[cfg(feature = "speech")]
            dictation: cx.new(|_| crate::dictation::Dictation::default()),
            #[cfg(feature = "speech")]
            speech: cx.new(|cx| crate::speech::Speech::new(main.clone(), cx)),
            main,
            left,
            right,
            bottom,
            #[cfg(feature = "file-tree")]
            tree,
            #[cfg(feature = "search")]
            search,
            #[cfg(all(feature = "terminal", any(all(test, unix), feature = "speech")))]
            terminal,
            #[cfg(all(test, feature = "git"))]
            git,
            palette: None,
            picking: false,
            keeper,
            _subscriptions: subscriptions,
        }
    }

    /// Where to dictate: the terminal if it has the keyboard, else the file.
    #[cfg(feature = "speech")]
    pub(crate) fn dictation_target(
        &self,
        _window: &Window,
        cx: &App,
    ) -> Option<crate::dictation::Target> {
        #[cfg(feature = "terminal")]
        if let Some(id) = self.terminal.read(cx).takes_dictation(_window, cx) {
            let (shown, put) = (self.terminal.clone(), self.terminal.clone());
            let docks = [self.right.clone(), self.bottom.clone()];
            return Some(crate::dictation::Target {
                shown: Box::new(move |cx| {
                    let panel = panel_terminal::PANEL_ID;
                    let visible = |dock: &Entity<Dock>| dock.read(cx).is_panel_visible(panel, cx);
                    shown.read(cx).shows(id, cx) && docks.iter().any(visible)
                }),
                put: Box::new(move |text, _, cx| {
                    put.update(cx, |terminal, cx| terminal.put_phrase(id, text, cx))
                }),
            });
        }
        let file = self.main.read(cx).takes_dictation()?;
        let (shown, put) = (self.main.clone(), self.main.clone());
        Some(crate::dictation::Target {
            shown: Box::new(move |cx| shown.read(cx).takes_dictation() == Some(file)),
            put: Box::new(move |text, window, cx| {
                put.update(cx, |main, cx| main.insert_dictated(file, text, window, cx))
            }),
        })
    }

    #[allow(dead_code)] // Unused when no panel emits it.
    fn on_open<E>(
        &mut self,
        _emitter: &Entity<E>,
        event: &OpenMatch,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.main
            .update(cx, |main, cx| main.open_match(event.clone(), window, cx));
    }

    /// Leaving waits for the files a panel writes.
    #[allow(dead_code)] // Unused when no panel emits it.
    fn on_writing<E>(&mut self, _: Entity<E>, event: &mdi_core::Writing, cx: &mut Context<Self>) {
        self.main.update(cx, |main, _| main.wait_for(event.clone()));
    }

    /// Shows a view of the git panel in the main area.
    #[cfg(feature = "git")]
    fn show_guest<V: Render + Focusable + EventEmitter<OpenMatch>>(
        &mut self,
        view: &Entity<V>,
        title: SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Until it is closed.
        cx.subscribe_in(view, window, Self::on_open).detach();
        let (view, focus) = (view.clone().into(), view.focus_handle(cx));
        self.main
            .update(cx, |m, cx| m.show_guest(title, view, focus, window, cx));
    }

    #[allow(dead_code)] // Unused without the outline panel.
    fn on_reveal<E>(
        &mut self,
        _emitter: &Entity<E>,
        event: &mdi_core::RevealOffset,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.main
            .update(cx, |main, cx| main.reveal_heading(event.0, window, cx));
    }

    /// Closes the window, after asking about what runs in it and its unsaved
    /// files (if any).
    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.weak_entity();
        self.before_leaving(window, cx, move |window, cx| {
            windows::close(&this, window, cx)
        });
    }

    /// Moves the terminal to the right, or back to the bottom, and shows it
    /// there. What runs in it goes on.
    #[cfg(feature = "terminal")]
    fn move_terminal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        const ID: &str = panel_terminal::PANEL_ID;
        let to_the_right = self.bottom.read(cx).has_panel(ID, cx);
        let (from, to) = match to_the_right {
            true => (&self.bottom, &self.right),
            false => (&self.right, &self.bottom),
        };
        let Some(panel) = from.update(cx, |dock, cx| dock.remove_panel(ID, cx)) else {
            return;
        };
        to.update(cx, |dock, cx| {
            dock.add_panel(panel, cx);
            dock.show_panel(ID, window, cx);
        });
        let save =
            mdi_core::UiState::save_choice(mdi_core::Choice::TerminalOnTheRight, to_the_right, cx);
        cx.background_spawn(async move { save() }).detach();
    }

    pub(crate) fn has_palette(&self) -> bool {
        self.palette.is_some()
    }

    /// Opens this palette, or closes the one open.
    pub(crate) fn toggle_palette(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        new: impl FnOnce(&mut Window, &mut Context<Palette>) -> Palette,
    ) {
        if let Some((palette, _)) = &self.palette {
            // Closed by the palette, which gives focus back; `Dismissed` clears it.
            palette.update(cx, |p, cx| p.close(None, window, cx));
        } else {
            let palette = cx.new(|cx| new(window, cx));
            let sub = cx.subscribe_in(&palette, window, |this, _, done: &Dismissed, window, cx| {
                this.palette = None;
                this.main
                    .update(cx, |main, cx| main.focus_given_back(window, cx));
                match done.0.clone() {
                    Some(Chosen::Folder { path, new_window }) => {
                        this.change_folder(path, new_window, window, cx)
                    }
                    Some(Chosen::Template(path)) => this.insert_template(path, window, cx),
                    None => {}
                }
                cx.notify();
            });
            self.palette = Some((palette, sub));
        }
        cx.notify();
    }

    /// Bottom bar: buttons for the left dock's panels on the left, then the
    /// active file's problem count, and the key pressed when it waits for
    /// a second one; on the right the cursor's position and the word count,
    /// the terminal (bottom dock), then the right dock's panels.
    fn render_status_bar(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let buttons = |dock| Dock::panel_buttons(dock, crate::keymap::WORKSPACE, cx);
        let pending = window.pending_input_keystrokes().map(|keys| {
            let keys: Vec<_> = keys.iter().map(Kbd::format).collect();
            let color = cx.theme().muted_foreground;
            let text = format!("{} …", keys.join(" "));
            div().px_2().text_xs().text_color(color).child(text)
        });
        let left = div()
            .flex()
            .items_center()
            .children(buttons(&self.left))
            .child(self.main.read(cx).problem_count());
        #[cfg(feature = "speech")]
        let left = left
            .child(self.speech.clone())
            .child(self.dictation.clone());
        let left = left.children(pending);
        let right = div()
            .flex()
            .items_center()
            .child(self.main.read(cx).file_info())
            .children(buttons(&self.bottom))
            .children(buttons(&self.right));
        let theme = cx.theme();
        div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .justify_between()
            .w_full()
            .h_6()
            .px_1()
            .border_t_1()
            .border_color(theme.border)
            .bg(theme.background)
            .child(left)
            .child(right)
    }
}

/// Passes an action on to `view`.
fn on<T: 'static, A, F>(view: &Entity<T>, f: F) -> impl Fn(&A, &mut Window, &mut App) + use<T, A, F>
where
    F: Fn(&mut T, &A, &mut Window, &mut Context<T>) + 'static,
{
    let view = view.clone();
    move |action, window, cx| view.update(cx, |view, cx| f(view, action, window, cx))
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let root = div()
            .id("workspace")
            .key_context("Workspace")
            .track_focus(&self.focus)
            // Asks about the unsaved files of every window first.
            .on_action(|_: &Quit, _, cx| cx.defer(windows::quit))
            .on_action(cx.listener(|this, _: &ShowHelp, window, cx| {
                this.toggle_palette(window, cx, Palette::help)
            }))
            .on_action(
                cx.listener(|this, _: &NewWindow, window, cx| this.open_folder(true, window, cx)),
            )
            .on_action(
                cx.listener(|this, _: &OpenFolder, window, cx| this.open_folder(false, window, cx)),
            )
            .on_action(
                cx.listener(|this, _: &OpenSettings, window, cx| this.open_settings(window, cx)),
            )
            .on_action(
                cx.listener(|this, _: &RecentFolders, window, cx| this.recent_folders(window, cx)),
            )
            // Docks; no toggle for a dock left empty (its panels compiled out).
            .when(!self.left.read(cx).is_empty(), |d| {
                d.on_action(on(&self.left, |d, _: &ToggleLeftDock, _, cx| d.toggle(cx)))
            })
            .when(!self.right.read(cx).is_empty(), |d| {
                d.on_action(on(&self.right, |d, _: &ToggleRightDock, _, cx| {
                    d.toggle(cx)
                }))
            })
            .when(!self.bottom.read(cx).is_empty(), |d| {
                d.on_action(on(&self.bottom, |d, _: &ToggleBottomDock, _, cx| {
                    d.toggle(cx)
                }))
            })
            .on_action(on(&self.main, |m, _: &NextProblem, window, cx| {
                m.go_to_problem(true, window, cx)
            }))
            .on_action(on(&self.main, |m, _: &PreviousProblem, window, cx| {
                m.go_to_problem(false, window, cx)
            }))
            // Main area
            .on_action(on(&self.main, |m, _: &ShowVisual, window, cx| {
                m.show_visual(true, window, cx)
            }))
            .on_action(on(&self.main, |m, _: &ShowSource, window, cx| {
                m.set_mode(ViewMode::Source, window, cx)
            }))
            .on_action(on(&self.main, |m, _: &EditVisual, window, cx| {
                m.show_visual(false, window, cx)
            }))
            .on_action(on(&self.main, |m, _: &SwitchViewMode, window, cx| {
                m.switch_mode(window, cx)
            }))
            .on_action(on(&self.main, |m, _: &ToggleLock, window, cx| {
                m.toggle_lock(window, cx)
            }))
            .on_action(on(&self.main, |m, _: &NextTab, window, cx| {
                m.activate_offset(1, window, cx)
            }))
            .on_action(on(&self.main, |m, _: &PreviousTab, window, cx| {
                m.activate_offset(-1, window, cx)
            }))
            .on_action(on(&self.main, |m, _: &CloseTab, window, cx| {
                m.close_active(window, cx)
            }))
            .on_action(on(&self.main, |m, _: &ReopenClosedTab, window, cx| {
                m.reopen_closed(window, cx)
            }))
            .on_action(on(&self.main, |m, _: &CloseOtherTabs, window, cx| {
                m.close_others(window, cx)
            }))
            .on_action(on(&self.main, |m, _: &CloseSavedTabs, window, cx| {
                m.close_saved(window, cx)
            }))
            .on_action(on(&self.main, |m, _: &CloseAllTabs, window, cx| {
                m.close_every_tab(window, cx)
            }))
            .on_action(on(&self.main, |m, _: &CopyFilePath, _, cx| {
                if let Some(path) = m.active_path() {
                    let path = path.display().to_string();
                    cx.write_to_clipboard(ClipboardItem::new_string(path));
                }
            }))
            .on_action(on(&self.main, |m, _: &ShowInFileManager, _, cx| {
                if let Some(path) = m.active_path() {
                    cx.reveal_path(path);
                }
            }))
            .on_action(|CopyText(text): &CopyText, _, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(text.to_string()));
            })
            .on_action(on(&self.main, |m, _: &Find, window, cx| {
                m.find(false, window, cx)
            }))
            .on_action(on(&self.main, |m, _: &Replace, window, cx| {
                m.find(true, window, cx)
            }))
            .on_action(on(&self.main, |m, _: &Save, window, cx| {
                m.save_active(window, cx)
            }))
            .on_action(|_: &IncreaseContentFontSize, _, cx| {
                crate::theme::zoom_content(Some(1.0), cx)
            })
            .on_action(|_: &DecreaseContentFontSize, _, cx| {
                crate::theme::zoom_content(Some(-1.0), cx)
            })
            .on_action(|_: &ResetContentFontSize, _, cx| crate::theme::zoom_content(None, cx));

        #[cfg(feature = "file-tree")]
        let root = root.on_action(cx.listener(|this, _: &panel_tree::Dismiss, window, cx| {
            this.main
                .update(cx, |main, cx| main.focus_active(window, cx));
        }));
        #[cfg(feature = "file-tree")]
        let root = root.on_action(cx.listener(|this, _: &NewFile, window, cx| {
            // Given back once the name is typed.
            let before = window.focused(cx);
            this.left.update(cx, |dock, cx| {
                dock.show_panel(panel_tree::PANEL_ID, window, cx);
            });
            if let Some(before) = before {
                window.focus(&before, cx);
            }
            // Next to the file shown.
            let folder = this.main.read(cx).active_folder();
            let folder = folder.unwrap_or(this.keeper.folder.clone());
            this.tree
                .update(cx, |tree, cx| tree.new_file(&folder, window, cx));
        }));

        #[cfg(feature = "search")]
        let root = root.on_action(cx.listener(|this, _: &ReplaceInFolder, window, cx| {
            this.left.update(cx, |dock, cx| {
                if !dock.is_panel_visible(panel_search::PANEL_ID, cx) {
                    dock.toggle_panel(panel_search::PANEL_ID, window, cx);
                }
            });
            this.search.update(cx, |s, cx| s.show_replace(window, cx));
        }));

        #[cfg(feature = "speech")]
        let root = root
            .on_action(cx.listener(|this, _: &Dictate, window, cx| {
                let target = this.dictation_target(window, cx);
                this.dictation
                    .update(cx, |d, cx| d.toggle(target, window, cx));
            }))
            .on_action(on(&self.speech, |s, _: &ReadAloud, window, cx| {
                s.read_or_pause(window, cx)
            }))
            .on_action(on(&self.speech, |s, _: &ReadFromHere, window, cx| {
                s.read_from_menu(window, cx)
            }))
            .on_action(on(&self.speech, |s, _: &ReadNext, window, cx| {
                s.skip(true, window, cx)
            }))
            .on_action(on(&self.speech, |s, _: &ReadPrevious, window, cx| {
                s.skip(false, window, cx)
            }))
            .on_action(on(&self.speech, |s, _: &StopReading, _, cx| s.stop(cx)));

        #[cfg(feature = "terminal")]
        let root = root.on_action(
            cx.listener(|this, _: &MoveTerminal, window, cx| this.move_terminal(window, cx)),
        );

        // Each panel's show/hide action.
        let root = [&self.left, &self.right, &self.bottom]
            .into_iter()
            .fold(root, |root, dock| Dock::on_toggle_actions(dock, root, cx));

        // Layout:  [left dock | [main area / bottom dock] | right dock]
        //          [status bar                                     ]
        let status_bar = self.render_status_bar(window, cx);
        root.size_full()
            .relative()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_1()
                    .min_h_0()
                    .child(self.left.clone())
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .child(div().flex_1().min_h_0().child(self.main.clone()))
                            .child(self.bottom.clone()),
                    )
                    .child(self.right.clone()),
            )
            .child(status_bar)
            .when_some(self.palette.as_ref(), |root, (palette, _)| {
                // Over an image opened from Visual (priority 1).
                root.child(deferred(palette.clone()).with_priority(2))
            })
    }
}
