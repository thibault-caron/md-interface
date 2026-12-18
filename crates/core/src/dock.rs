//! Docks are the toggleable side/bottom areas. Each holds one or more panels;
//! one panel is visible at a time and a small header switches between them.

use gpui_kit::base::{h_flex, v_flex};
use gpui_kit::component::{
    ActiveTheme as _, Selectable as _, Sizable as _,
    button::{Button, ButtonVariants as _},
};
use gpui_kit::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DockPosition {
    Left,
    Right,
    Bottom,
}

/// Implement this in a panel crate to make a view dockable.
pub trait Panel: Render {
    /// Stable id, used to activate the panel from an action.
    fn panel_id(&self) -> &'static str;
    fn title(&self) -> SharedString;
}

/// Type-erased handle so a `Dock` can store panels of different types.
pub trait PanelHandle: 'static {
    fn panel_id(&self, cx: &App) -> &'static str;
    fn title(&self, cx: &App) -> SharedString;
    fn view(&self) -> AnyView;
}

impl<T: Panel> PanelHandle for Entity<T> {
    fn panel_id(&self, cx: &App) -> &'static str {
        self.read(cx).panel_id()
    }
    fn title(&self, cx: &App) -> SharedString {
        self.read(cx).title()
    }
    fn view(&self) -> AnyView {
        self.clone().into()
    }
}

pub struct Dock {
    position: DockPosition,
    panels: Vec<Box<dyn PanelHandle>>,
    active: usize,
    open: bool,
}

impl Dock {
    pub fn new(position: DockPosition) -> Self {
        Self {
            position,
            panels: Vec::new(),
            active: 0,
            open: true,
        }
    }

    pub fn add_panel(&mut self, panel: Box<dyn PanelHandle>, cx: &mut Context<Self>) {
        self.panels.push(panel);
        cx.notify();
    }

    pub fn is_empty(&self) -> bool {
        self.panels.is_empty()
    }

    pub fn is_open(&self) -> bool {
        self.open && !self.panels.is_empty()
    }

    pub fn toggle(&mut self, cx: &mut Context<Self>) {
        self.open = !self.open;
        cx.notify();
    }

    /// Whether this panel is the one shown (and the dock is open).
    pub fn is_panel_visible(&self, panel_id: &str, cx: &App) -> bool {
        self.is_open() && self.index_of(panel_id, cx) == Some(self.active)
    }

    fn index_of(&self, panel_id: &str, cx: &App) -> Option<usize> {
        self.panels.iter().position(|p| p.panel_id(cx) == panel_id)
    }

    /// Zed-like behaviour: if the panel is already visible, hide the dock;
    /// otherwise open the dock on that panel.
    pub fn toggle_panel(&mut self, panel_id: &str, cx: &mut Context<Self>) {
        let Some(ix) = self.index_of(panel_id, cx) else {
            return;
        };
        if self.open && self.active == ix {
            self.open = false;
        } else {
            self.open = true;
            self.active = ix;
        }
        cx.notify();
    }
}

impl Render for Dock {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.is_open() {
            return div().id("dock-closed");
        }

        let theme = cx.theme();
        let (border_color, bg) = (theme.border, theme.background);

        let header = h_flex()
            .id("dock-header")
            .gap_1()
            .px_1()
            .py_0p5()
            .border_b_1()
            .border_color(border_color)
            .children(self.panels.iter().enumerate().map(|(ix, panel)| {
                Button::new(("dock-panel", ix))
                    .ghost()
                    .xsmall()
                    .label(panel.title(cx))
                    .selected(ix == self.active)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.active = ix;
                        cx.notify();
                    }))
            }));

        let body = div()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .child(self.panels[self.active].view());

        let dock = v_flex()
            .id("dock")
            .bg(bg)
            .border_color(border_color)
            .child(header)
            .child(body);

        // Fixed sizes for now; drag-to-resize comes later.
        match self.position {
            DockPosition::Left => dock.w(px(260.)).h_full().flex_shrink_0().border_r_1(),
            DockPosition::Right => dock.w(px(260.)).h_full().flex_shrink_0().border_l_1(),
            DockPosition::Bottom => dock.h(px(240.)).w_full().flex_shrink_0().border_t_1(),
        }
    }
}
