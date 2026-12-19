//! The window's root view: wires the docks, panels and main area together.
//! This is the only place where feature crates meet.

use std::path::PathBuf;

use gpui_kit::assets::IconName;
use gpui_kit::component::{
    ActiveTheme as _, Icon, Selectable as _, Sizable as _,
    button::{Button, ButtonVariants as _},
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use main_area::MainArea;
#[allow(unused_imports)] // `OpenFile` is unused when no panel emits it.
use mdi_core::{Dock, DockPosition, OpenFile, Settings, ThemeSetting, ViewMode, actions::*};

use crate::help::{Dismissed, HelpPalette};

pub struct Workspace {
    focus: FocusHandle,
    pub(crate) main: Entity<MainArea>,
    left: Entity<Dock>,
    right: Entity<Dock>,
    bottom: Entity<Dock>,
    help: Option<(Entity<HelpPalette>, Subscription)>,
    _subscriptions: Vec<Subscription>,
}

impl Workspace {
    pub fn new(
        root: PathBuf,
        file: Option<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let main = cx.new(MainArea::new);
        let left = cx.new(|_| Dock::new(DockPosition::Left));
        let right = cx.new(|_| Dock::new(DockPosition::Right));
        let bottom = cx.new(|_| Dock::new(DockPosition::Bottom));
        // The status bar shows which panels are open.
        let mut subscriptions = vec![
            cx.observe(&left, |_, _, cx| cx.notify()),
            cx.observe(&right, |_, _, cx| cx.notify()),
            cx.observe(&bottom, |_, _, cx| cx.notify()),
        ];

        // Each panel is optional at compile time (see app/Cargo.toml features).
        #[cfg(feature = "file-tree")]
        {
            let tree = cx.new(|_| panel_tree::FileTreePanel::new(root.clone()));
            subscriptions.push(cx.subscribe_in(&tree, window, Self::on_open_file));
            left.update(cx, |dock, cx| dock.add_panel(Box::new(tree), cx));
        }
        #[cfg(feature = "outline")]
        {
            main.update(cx, |main, _| main.enable_outline());
            let outline = cx.new(|_| panel_outline::OutlinePanel::new());
            subscriptions.push(cx.subscribe_in(&outline, window, Self::on_reveal));
            let panel = outline.clone();
            subscriptions.push(cx.subscribe(
                &main,
                move |_, _, event: &mdi_core::OutlineChanged, cx| {
                    panel.update(cx, |o, cx| o.set_headings(event.0.clone(), cx))
                },
            ));
            right.update(cx, |dock, cx| dock.add_panel(Box::new(outline), cx));
        }
        #[cfg(feature = "git")]
        {
            let git = cx.new(|_| panel_git::GitPanel::new(root.clone()));
            subscriptions.push(cx.subscribe_in(&git, window, Self::on_open_file));
            right.update(cx, |dock, cx| dock.add_panel(Box::new(git), cx));
        }
        #[cfg(feature = "terminal")]
        {
            let terminal = cx.new(|_| panel_terminal::TerminalPanel::new(root.clone()));
            bottom.update(cx, |dock, cx| {
                dock.add_panel(Box::new(terminal), cx);
                dock.toggle(cx); // start hidden, like Zed
            });
        }
        let _ = &root; // Unused when every panel is compiled out.

        // Before opening the file, which focuses its view.
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        if let Some(file) = file {
            main.update(cx, |main, cx| main.open(file, window, cx));
        }

        let theme = cx.global::<Settings>().theme;
        crate::theme::apply(theme, window, cx);
        if theme == ThemeSetting::System {
            // Follow the desktop when it switches between light and dark.
            subscriptions.push(cx.observe_window_appearance(window, |_, window, cx| {
                crate::theme::apply(ThemeSetting::System, window, cx)
            }));
        }

        // Closing the window quits, after asking about unsaved files.
        let this = cx.entity().downgrade();
        window.on_window_should_close(cx, move |window, cx| {
            // Never close directly: `quit` closes once the user has answered.
            this.update(cx, |ws, cx| ws.quit(window, cx))
                .map(|_| false)
                .unwrap_or(true)
        });

        Self {
            focus,
            main,
            left,
            right,
            bottom,
            help: None,
            _subscriptions: subscriptions,
        }
    }

    #[allow(dead_code)] // Unused when no panel emits `OpenFile`.
    fn on_open_file<E>(
        &mut self,
        _emitter: &Entity<E>,
        event: &OpenFile,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.main
            .update(cx, |main, cx| main.open(event.0.clone(), window, cx));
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
            .update(cx, |main, cx| main.reveal(event.0, window, cx));
    }

    /// Quits the app, after asking to save unsaved files (if any).
    fn quit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let confirmed = self.main.update(cx, |m, cx| m.confirm_unsaved(window, cx));
        cx.spawn(async move |_, cx| {
            if confirmed.await {
                cx.update(|cx| cx.quit());
            }
        })
        .detach();
    }

    /// Opens the help palette, or closes it if open.
    fn toggle_help(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((help, _)) = &self.help {
            // Closed by the palette, which gives focus back; `Dismissed` clears it.
            help.update(cx, |h, cx| h.close(None, window, cx));
        } else {
            let help = cx.new(|cx| HelpPalette::new(window, cx));
            let sub = cx.subscribe(&help, |this, _, _: &Dismissed, cx| {
                this.help = None;
                cx.notify();
            });
            self.help = Some((help, sub));
        }
        cx.notify();
    }

    /// A small status bar button that shows or hides a panel; highlighted
    /// while the panel is shown.
    #[allow(dead_code)] // Unused when every panel is compiled out.
    fn panel_button(
        dock: &Entity<Dock>,
        panel_id: &'static str,
        icon: IconName,
        tooltip: &'static str,
        action: &dyn Action,
        cx: &App,
    ) -> Button {
        let dock = dock.clone();
        Button::new(panel_id)
            .ghost()
            .xsmall()
            .compact()
            .icon(Icon::new(icon))
            .selected(dock.read(cx).is_panel_visible(panel_id, cx))
            .tooltip_with_action(tooltip, action, Some("Workspace"))
            .on_click(move |_, _, cx| dock.update(cx, |d, cx| d.toggle_panel(panel_id, cx)))
    }

    /// Bottom bar: buttons for the left dock's panels on the left; the
    /// terminal (bottom dock), then the right dock's panels on the right.
    fn render_status_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let (left, right) = (div().flex().items_center(), div().flex().items_center());
        #[cfg(feature = "file-tree")]
        let left = left.child(Self::panel_button(
            &self.left,
            panel_tree::PANEL_ID,
            IconName::FolderTree,
            "Files",
            &ToggleFileTree,
            cx,
        ));
        #[cfg(feature = "terminal")]
        let right = right.child(Self::panel_button(
            &self.bottom,
            panel_terminal::PANEL_ID,
            IconName::SquareTerminal,
            "Terminal",
            &ToggleTerminal,
            cx,
        ));
        #[cfg(feature = "outline")]
        let right = right.child(Self::panel_button(
            &self.right,
            panel_outline::PANEL_ID,
            IconName::ListTree,
            "Outline",
            &ToggleOutline,
            cx,
        ));
        #[cfg(feature = "git")]
        let right = right.child(Self::panel_button(
            &self.right,
            panel_git::PANEL_ID,
            IconName::GitBranch,
            "Git",
            &ToggleGitPanel,
            cx,
        ));
        let theme = cx.theme();
        div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .justify_between()
            .w_full()
            .h(px(24.))
            .px_1()
            .border_t_1()
            .border_color(theme.border)
            .bg(theme.background)
            .child(left)
            .child(right)
    }

    fn with_main(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut MainArea, &mut Window, &mut Context<MainArea>),
    ) {
        self.main.update(cx, |main, cx| f(main, window, cx));
    }
}

impl Render for Workspace {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let root = div()
            .id("workspace")
            .key_context("Workspace")
            .track_focus(&self.focus)
            // Asks about unsaved files first, like the window's close button.
            .on_action(cx.listener(|this, _: &Quit, window, cx| this.quit(window, cx)))
            .on_action(cx.listener(|this, _: &ShowHelp, window, cx| this.toggle_help(window, cx)))
            // Docks; no toggle for a dock left empty (its panels compiled out).
            .when(!self.left.read(cx).is_empty(), |d| {
                d.on_action(cx.listener(|this, _: &ToggleLeftDock, _, cx| {
                    this.left.update(cx, |d, cx| d.toggle(cx))
                }))
            })
            .when(!self.right.read(cx).is_empty(), |d| {
                d.on_action(cx.listener(|this, _: &ToggleRightDock, _, cx| {
                    this.right.update(cx, |d, cx| d.toggle(cx))
                }))
            })
            .when(!self.bottom.read(cx).is_empty(), |d| {
                d.on_action(cx.listener(|this, _: &ToggleBottomDock, _, cx| {
                    this.bottom.update(cx, |d, cx| d.toggle(cx))
                }))
            })
            // Main area
            .on_action(cx.listener(|this, _: &ShowPreview, window, cx| {
                this.with_main(window, cx, |m, window, cx| {
                    m.set_mode(ViewMode::Preview, window, cx)
                })
            }))
            .on_action(cx.listener(|this, _: &ShowSource, window, cx| {
                this.with_main(window, cx, |m, window, cx| {
                    m.set_mode(ViewMode::Source, window, cx)
                })
            }))
            .on_action(cx.listener(|this, _: &ShowLivePreview, window, cx| {
                this.with_main(window, cx, |m, window, cx| {
                    m.set_mode(ViewMode::LivePreview, window, cx)
                })
            }))
            .on_action(cx.listener(|this, _: &CycleViewMode, window, cx| {
                this.with_main(window, cx, |m, window, cx| m.cycle_mode(window, cx))
            }))
            .on_action(cx.listener(|this, _: &NextTab, window, cx| {
                this.with_main(window, cx, |m, window, cx| m.activate_offset(1, window, cx))
            }))
            .on_action(cx.listener(|this, _: &PreviousTab, window, cx| {
                this.with_main(window, cx, |m, window, cx| {
                    m.activate_offset(-1, window, cx)
                })
            }))
            .on_action(cx.listener(|this, _: &CloseTab, window, cx| {
                this.with_main(window, cx, |m, window, cx| m.close_active(window, cx))
            }))
            .on_action(
                cx.listener(|this, _: &Save, _, cx| {
                    this.main.update(cx, |m, cx| m.save_active(cx))
                }),
            )
            .on_action(|_: &IncreaseContentFontSize, _, cx| {
                crate::theme::zoom_content(Some(1.0), cx)
            })
            .on_action(|_: &DecreaseContentFontSize, _, cx| {
                crate::theme::zoom_content(Some(-1.0), cx)
            })
            .on_action(|_: &ResetContentFontSize, _, cx| crate::theme::zoom_content(None, cx));

        // Panel toggles exist only for the panels compiled in.
        #[cfg(feature = "file-tree")]
        let root = root.on_action(cx.listener(|this, _: &ToggleFileTree, _, cx| {
            this.left
                .update(cx, |d, cx| d.toggle_panel(panel_tree::PANEL_ID, cx))
        }));
        #[cfg(feature = "outline")]
        let root = root.on_action(cx.listener(|this, _: &ToggleOutline, _, cx| {
            this.right
                .update(cx, |d, cx| d.toggle_panel(panel_outline::PANEL_ID, cx))
        }));
        #[cfg(feature = "git")]
        let root = root.on_action(cx.listener(|this, _: &ToggleGitPanel, _, cx| {
            this.right
                .update(cx, |d, cx| d.toggle_panel(panel_git::PANEL_ID, cx))
        }));
        #[cfg(feature = "terminal")]
        let root = root.on_action(cx.listener(|this, _: &ToggleTerminal, _, cx| {
            this.bottom
                .update(cx, |d, cx| d.toggle_panel(panel_terminal::PANEL_ID, cx))
        }));

        // Layout:  [left dock | [main area / bottom dock] | right dock]
        //          [status bar                                     ]
        let status_bar = self.render_status_bar(cx);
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
            .when_some(self.help.as_ref(), |root, (help, _)| {
                root.child(deferred(help.clone()))
            })
    }
}
