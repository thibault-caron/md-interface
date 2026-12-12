//! The window's root view: wires the docks, panels and main area together.
//! This is the only place where feature crates meet.

use std::{path::PathBuf, rc::Rc};

use gpui_kit::*;
use main_area::MainArea;
use mdi_core::{Dock, DockPosition, OpenFile, ViewMode, actions::*};
use panel_git::GitPanel;
use panel_terminal::TerminalPanel;
use panel_tree::FileTreePanel;

pub struct Workspace {
    focus: FocusHandle,
    main: Entity<MainArea>,
    left: Entity<Dock>,
    bottom: Entity<Dock>,
    _subscriptions: Vec<Subscription>,
}

impl Workspace {
    pub fn new(root: PathBuf, file: Option<PathBuf>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let main = cx.new(|_| MainArea::new());
        let tree = cx.new(|_| FileTreePanel::new(root.clone()));
        let git = cx.new(|_| GitPanel::new(root.clone()));
        let terminal = cx.new(|_| TerminalPanel::new(root.clone()));

        let left = cx.new(|cx| {
            let mut dock = Dock::new(DockPosition::Left);
            dock.add_panel(Rc::new(tree.clone()), cx);
            dock.add_panel(Rc::new(git.clone()), cx);
            dock
        });
        let bottom = cx.new(|cx| {
            let mut dock = Dock::new(DockPosition::Bottom);
            dock.add_panel(Rc::new(terminal.clone()), cx);
            dock.toggle(cx); // start hidden, like Zed
            dock
        });

        let open_in_main = |this: &mut Self, ev: &OpenFile, cx: &mut Context<Self>| {
            this.main.update(cx, |main, cx| main.open(ev.0.clone(), cx));
        };
        let subscriptions = vec![
            cx.subscribe(&tree, move |this, _, ev: &OpenFile, cx| open_in_main(this, ev, cx)),
            cx.subscribe(&git, move |this, _, ev: &OpenFile, cx| open_in_main(this, ev, cx)),
        ];

        if let Some(file) = file {
            main.update(cx, |main, cx| main.open(file, cx));
        }

        let focus = cx.focus_handle();
        window.focus(&focus, cx);

        Self {
            focus,
            main,
            left,
            bottom,
            _subscriptions: subscriptions,
        }
    }

    fn with_main(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut MainArea, &mut Context<MainArea>)) {
        self.main.update(cx, f);
    }
}

impl Render for Workspace {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("workspace")
            .key_context("Workspace")
            .track_focus(&self.focus)
            // Docks
            .on_action(cx.listener(|this, _: &ToggleLeftDock, _, cx| {
                this.left.update(cx, |d, cx| d.toggle(cx))
            }))
            .on_action(cx.listener(|this, _: &ToggleBottomDock, _, cx| {
                this.bottom.update(cx, |d, cx| d.toggle(cx))
            }))
            .on_action(cx.listener(|this, _: &ToggleFileTree, _, cx| {
                this.left.update(cx, |d, cx| d.toggle_panel(panel_tree::PANEL_ID, cx))
            }))
            .on_action(cx.listener(|this, _: &ToggleGitPanel, _, cx| {
                this.left.update(cx, |d, cx| d.toggle_panel(panel_git::PANEL_ID, cx))
            }))
            .on_action(cx.listener(|this, _: &ToggleTerminal, _, cx| {
                this.bottom.update(cx, |d, cx| d.toggle_panel(panel_terminal::PANEL_ID, cx))
            }))
            // Main area
            .on_action(cx.listener(|this, _: &ShowPreview, _, cx| {
                this.with_main(cx, |m, cx| m.set_mode(ViewMode::Preview, cx))
            }))
            .on_action(cx.listener(|this, _: &ShowSource, _, cx| {
                this.with_main(cx, |m, cx| m.set_mode(ViewMode::Source, cx))
            }))
            .on_action(cx.listener(|this, _: &ShowLivePreview, _, cx| {
                this.with_main(cx, |m, cx| m.set_mode(ViewMode::LivePreview, cx))
            }))
            .on_action(cx.listener(|this, _: &CycleViewMode, _, cx| this.with_main(cx, |m, cx| m.cycle_mode(cx))))
            .on_action(cx.listener(|this, _: &NextTab, _, cx| this.with_main(cx, |m, cx| m.activate_offset(1, cx))))
            .on_action(cx.listener(|this, _: &PreviousTab, _, cx| {
                this.with_main(cx, |m, cx| m.activate_offset(-1, cx))
            }))
            .on_action(cx.listener(|this, _: &CloseTab, _, cx| this.with_main(cx, |m, cx| m.close_active(cx))))
            // Layout:  [left dock | [main area / bottom dock]]
            .size_full()
            .flex()
            .flex_row()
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
    }
}
