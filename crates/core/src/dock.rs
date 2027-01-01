//! Docks are the toggleable side/bottom areas. Each holds one or more panels;
//! one panel is visible at a time and a small header switches between them.

use std::collections::{HashMap, HashSet};

use gpui_kit::assets::IconName;
use gpui_kit::base::{h_flex, v_flex};
use gpui_kit::component::{
    ActiveTheme as _, Icon, Selectable as _, Sizable as _,
    button::{Button, ButtonVariants as _},
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::{DockState, UiState};

/// Quiet time after a resize before its size is saved.
const SAVE_AFTER: std::time::Duration = std::time::Duration::from_millis(500);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DockPosition {
    Left,
    Right,
    Bottom,
}

impl DockPosition {
    /// What its size is remembered as.
    fn size_name(self) -> &'static str {
        match self {
            Self::Left => "left_dock_size",
            Self::Right => "right_dock_size",
            Self::Bottom => "bottom_dock_size",
        }
    }

    /// The width (sides) or height (bottom) of a dock never resized, in px.
    fn default_size(self) -> f32 {
        match self {
            Self::Left | Self::Right => 260.,
            Self::Bottom => 240.,
        }
    }

    /// `size` within limits: the panel stays usable, and so does the main
    /// area in a `window` of this size. `wide`: for a panel with a width of
    /// its own.
    fn fit(self, size: f32, wide: bool, window: Size<Pixels>) -> f32 {
        let most = if wide { 0.6 } else { 0.4 };
        let (min, max) = match self {
            Self::Left | Self::Right => (140., window.width.as_f32() * most),
            Self::Bottom => (80., window.height.as_f32() * 0.7),
        };
        size.min(max).max(min)
    }
}

/// The edge of this dock is being dragged.
struct EdgeDrag(DockPosition);

/// Implement this in a panel crate to make a view dockable.
pub trait Panel: Render {
    /// Stable id, used to activate the panel from an action.
    fn panel_id(&self) -> &'static str;
    fn title(&self) -> SharedString;
    /// Icon of its status bar button.
    fn icon(&self) -> IconName;
    /// The action that shows or hides it (bound to a key in the app).
    fn toggle_action(&self) -> Box<dyn Action>;
    /// What gets the keyboard when the panel's key shows it (a field to type
    /// in). The key then hides the panel only when it has the keyboard.
    fn keyboard_focus(&self, _cx: &App) -> Option<FocusHandle> {
        None
    }
    /// Whether it has the keyboard: with several fields, any of them.
    fn has_keyboard(&self, window: &Window, cx: &App) -> bool {
        self.keyboard_focus(cx)
            .is_some_and(|focus| focus.is_focused(window))
    }
    /// The width it has at the side, apart from that of the other panels:
    /// the name it is remembered as, and the default in px.
    fn side_width(&self) -> Option<(&'static str, f32)> {
        None
    }
    /// The action that moves it to another dock.
    fn move_action(&self) -> Option<Box<dyn Action>> {
        None
    }
    /// Whether its header names what it shows, as tabs do: its title is then only
    /// there to switch between the dock's panels, not when it is alone.
    fn has_tabs(&self) -> bool {
        false
    }
    /// What the dock's header shows next to its title, while it is shown.
    fn header(&mut self, _cx: &mut Context<Self>) -> Option<AnyElement> {
        None
    }
    /// The programs running in it, which end with the window: the user is
    /// asked first.
    fn running(&self, _cx: &App) -> Vec<String> {
        Vec::new()
    }
}

/// Type-erased handle so a `Dock` can store panels of different types.
pub trait PanelHandle: 'static {
    fn panel_id(&self, cx: &App) -> &'static str;
    fn title(&self, cx: &App) -> SharedString;
    fn icon(&self, cx: &App) -> IconName;
    fn toggle_action(&self, cx: &App) -> Box<dyn Action>;
    fn keyboard_focus(&self, cx: &App) -> Option<FocusHandle>;
    fn has_keyboard(&self, window: &Window, cx: &App) -> bool;
    fn has_tabs(&self, cx: &App) -> bool;
    fn header(&self, cx: &mut App) -> Option<AnyElement>;
    fn running(&self, cx: &App) -> Vec<String>;
    fn side_width(&self, cx: &App) -> Option<(&'static str, f32)>;
    fn move_action(&self, cx: &App) -> Option<Box<dyn Action>>;
    fn view(&self) -> AnyView;
}

impl<T: Panel> PanelHandle for Entity<T> {
    fn panel_id(&self, cx: &App) -> &'static str {
        self.read(cx).panel_id()
    }
    fn title(&self, cx: &App) -> SharedString {
        self.read(cx).title()
    }
    fn icon(&self, cx: &App) -> IconName {
        self.read(cx).icon()
    }
    fn toggle_action(&self, cx: &App) -> Box<dyn Action> {
        self.read(cx).toggle_action()
    }
    fn keyboard_focus(&self, cx: &App) -> Option<FocusHandle> {
        self.read(cx).keyboard_focus(cx)
    }
    fn has_keyboard(&self, window: &Window, cx: &App) -> bool {
        self.read(cx).has_keyboard(window, cx)
    }
    fn has_tabs(&self, cx: &App) -> bool {
        self.read(cx).has_tabs()
    }
    fn header(&self, cx: &mut App) -> Option<AnyElement> {
        self.update(cx, |panel, cx| panel.header(cx))
    }
    fn running(&self, cx: &App) -> Vec<String> {
        self.read(cx).running(cx)
    }
    fn side_width(&self, cx: &App) -> Option<(&'static str, f32)> {
        self.read(cx).side_width()
    }
    fn move_action(&self, cx: &App) -> Option<Box<dyn Action>> {
        self.read(cx).move_action()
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
    /// The user's sizes, in px, by the name they are remembered as: the
    /// dock's, and those of the panels with their own. `None`: the default.
    sizes: HashMap<&'static str, Option<f32>>,
    /// Those not saved yet.
    changed: HashSet<&'static str>,
    /// Saves them soon; replacing it cancels it.
    save: Option<Task<()>>,
    _quit: Subscription,
}

impl Dock {
    pub fn new(position: DockPosition, cx: &mut Context<Self>) -> Self {
        Self {
            position,
            panels: Vec::new(),
            active: 0,
            open: true,
            sizes: HashMap::from([(
                position.size_name(),
                UiState::size(position.size_name(), cx),
            )]),
            changed: HashSet::new(),
            save: None,
            // Resized just before quitting.
            _quit: cx.on_app_quit(|this, cx| {
                if this.save.take().is_some() {
                    this.save_sizes(cx)();
                }
                async {}
            }),
        }
    }

    /// The name and the default of the size it has now, and whether it is the
    /// panel's own.
    fn size_now(&self, cx: &App) -> (&'static str, f32, bool) {
        let side = self.position != DockPosition::Bottom;
        let panel = self.panels.get(self.active).filter(|_| side);
        match panel.and_then(|panel| panel.side_width(cx)) {
            Some((name, default)) => (name, default, true),
            None => (
                self.position.size_name(),
                self.position.default_size(),
                false,
            ),
        }
    }

    fn save_sizes(&mut self, cx: &App) -> impl FnOnce() + Send + 'static {
        let changed = self.changed.drain();
        let sizes = changed.map(|name| (name, self.sizes.get(name).copied().flatten()));
        UiState::save_sizes(sizes.collect(), cx)
    }

    /// Resizes it (`None`: to the default) and remembers it.
    fn set_size(&mut self, size: Option<f32>, cx: &mut Context<Self>) {
        let (name, ..) = self.size_now(cx);
        if self.sizes.insert(name, size) == Some(size) {
            return;
        }
        self.changed.insert(name);
        self.save = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SAVE_AFTER).await;
            this.update(cx, |this, cx| {
                this.save = None;
                let save = this.save_sizes(cx);
                cx.background_spawn(async move { save() }).detach();
            })
            .ok();
        }));
        cx.notify();
    }

    /// The strip along the edge next to the main area: a drag resizes the
    /// dock, a double click gives it its default size back.
    fn resize_handle(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let handle = div()
            .id("dock-resize")
            .debug_selector(|| format!("resize-{:?}", self.position))
            .absolute()
            .occlude()
            .hover(|s| s.bg(cx.theme().drag_border))
            .on_drag(EdgeDrag(self.position), |_, _, _, cx| cx.new(|_| Empty))
            .on_click(cx.listener(|this, event: &ClickEvent, _, cx| {
                if event.click_count() == 2 {
                    this.set_size(None, cx);
                }
            }));
        let side = |d: Stateful<Div>| d.top_0().bottom_0().w(px(4.)).cursor_col_resize();
        match self.position {
            DockPosition::Left => side(handle).right_0(),
            DockPosition::Right => side(handle).left_0(),
            DockPosition::Bottom => handle
                .top_0()
                .left_0()
                .right_0()
                .h(px(4.))
                .cursor_row_resize(),
        }
    }

    /// Follows the mouse while an edge is dragged.
    fn edge_dragged(
        &mut self,
        event: &DragMoveEvent<EdgeDrag>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Every dock hears of every drag.
        if event.drag(cx).0 != self.position {
            return;
        }
        let (mouse, dock) = (event.event.position, event.bounds);
        let size = match self.position {
            DockPosition::Left => mouse.x - dock.left(),
            DockPosition::Right => dock.right() - mouse.x,
            DockPosition::Bottom => dock.bottom() - mouse.y,
        };
        let (.., wide) = self.size_now(cx);
        let size = (self.position).fit(size.as_f32(), wide, window.viewport_size());
        self.set_size(Some(size), cx);
    }

    pub fn add_panel(&mut self, panel: Box<dyn PanelHandle>, cx: &mut Context<Self>) {
        if let Some((name, _)) = panel.side_width(cx) {
            self.sizes.insert(name, UiState::size(name, cx));
        }
        self.panels.push(panel);
        cx.notify();
    }

    /// Takes the panel out, to add it to another dock.
    pub fn remove_panel(
        &mut self,
        panel_id: &str,
        cx: &mut Context<Self>,
    ) -> Option<Box<dyn PanelHandle>> {
        let ix = self.index_of(panel_id, cx)?;
        // Before the other dock reads its size.
        if self.save.take().is_some() {
            self.save_sizes(cx)();
        }
        let panel = self.panels.remove(ix);
        if ix < self.active {
            self.active -= 1;
        } else if ix == self.active {
            self.active = 0;
        }
        cx.notify();
        Some(panel)
    }

    /// What a session keeps of it.
    pub fn state(&self, cx: &App) -> DockState {
        DockState {
            open: self.open,
            panel: self.panels.get(self.active).map(|p| p.panel_id(cx).into()),
        }
    }

    /// As it was. A panel this build does not have changes nothing.
    pub fn restore(&mut self, state: &DockState, cx: &mut Context<Self>) {
        let panel = state.panel.as_deref();
        if let Some(ix) = panel.and_then(|id| self.index_of(id, cx)) {
            (self.open, self.active) = (state.open, ix);
            cx.notify();
        }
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

    /// The programs running in its panels, shown or not.
    pub fn running(&self, cx: &App) -> Vec<String> {
        self.panels.iter().flat_map(|p| p.running(cx)).collect()
    }

    /// Whether a panel not shown (any more) still has the keyboard.
    pub fn hidden_has_keyboard(&self, window: &Window, cx: &App) -> bool {
        self.panels.iter().enumerate().any(|(ix, panel)| {
            let shown = self.is_open() && ix == self.active;
            !shown && panel.has_keyboard(window, cx)
        })
    }

    /// One status bar button per panel: shows or hides it, highlighted
    /// while it is shown. `key_context` is where its key is bound.
    pub fn panel_buttons(dock: &Entity<Dock>, key_context: &'static str, cx: &App) -> Vec<Button> {
        let this = dock.read(cx);
        this.panels
            .iter()
            .map(|panel| {
                let (id, dock) = (panel.panel_id(cx), dock.clone());
                Button::new(id)
                    .ghost()
                    .xsmall()
                    .compact()
                    .icon(Icon::new(panel.icon(cx)))
                    .selected(this.is_panel_visible(id, cx))
                    .tooltip_with_action(
                        panel.title(cx),
                        &*panel.toggle_action(cx),
                        Some(key_context),
                    )
                    .on_click(move |_, window, cx| {
                        dock.update(cx, |d, cx| d.toggle_panel(id, window, cx))
                    })
            })
            .collect()
    }

    /// Makes `element` handle each panel's toggle action.
    pub fn on_toggle_actions<E: InteractiveElement>(
        dock: &Entity<Dock>,
        mut element: E,
        cx: &App,
    ) -> E {
        for panel in &dock.read(cx).panels {
            let (id, dock) = (panel.panel_id(cx), dock.clone());
            element = element.on_boxed_action(&*panel.toggle_action(cx), move |_, window, cx| {
                dock.update(cx, |d, cx| d.toggle_panel(id, window, cx))
            });
        }
        element
    }

    fn index_of(&self, panel_id: &str, cx: &App) -> Option<usize> {
        self.panels.iter().position(|p| p.panel_id(cx) == panel_id)
    }

    /// Zed-like behaviour: if the panel is already visible, hide the dock;
    /// otherwise open the dock on that panel. A panel with a
    /// [`Panel::keyboard_focus`] first gets the keyboard.
    pub fn toggle_panel(&mut self, panel_id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ix) = self.index_of(panel_id, cx) else {
            return;
        };
        let focus = self.panels[ix].keyboard_focus(cx);
        let ready = focus.as_ref().is_none_or(|f| f.is_focused(window));
        if self.open && self.active == ix && ready {
            self.open = false;
            cx.notify();
        } else {
            self.show_panel(panel_id, window, cx);
        }
    }

    /// Opens the dock on this panel, which gets the keyboard if it takes it.
    pub fn show_panel(&mut self, panel_id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ix) = self.index_of(panel_id, cx) else {
            return;
        };
        (self.open, self.active) = (true, ix);
        if let Some(focus) = self.panels[ix].keyboard_focus(cx) {
            window.focus(&focus, cx);
        }
        cx.notify();
    }

    pub fn has_panel(&self, panel_id: &str, cx: &App) -> bool {
        self.index_of(panel_id, cx).is_some()
    }
}

impl Render for Dock {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.is_open() {
            return div().id("dock-closed");
        }

        let more = self.panels[self.active].header(cx);
        let tabs = self.panels[self.active].has_tabs(cx);
        let titles = self.panels.len() > 1 || !tabs;
        let theme = cx.theme();
        let (border_color, bg) = (theme.border, theme.background);

        let header = h_flex()
            .id("dock-header")
            .gap_1()
            .px_1()
            .py_0p5()
            .border_b_1()
            .border_color(border_color)
            .children(
                self.panels
                    .iter()
                    .enumerate()
                    .filter(|_| titles)
                    .map(|(ix, panel)| {
                        let title = panel.title(cx);
                        Button::new(("dock-panel", ix))
                            .debug_selector(move || format!("dock-title-{title}"))
                            .ghost()
                            .xsmall()
                            .label(panel.title(cx))
                            .selected(ix == self.active)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.active = ix;
                                cx.notify();
                            }))
                    }),
            )
            .when(titles && tabs, |d| {
                d.child(div().w_px().h_4().flex_shrink_0().bg(border_color))
            })
            .children(more)
            .children(self.panels[self.active].move_action(cx).map(|action| {
                let (icon, tooltip) = match self.position {
                    DockPosition::Bottom => (IconName::PanelRight, "Move to the right"),
                    _ => (IconName::PanelBottom, "Move to the bottom"),
                };
                let button = Button::new("dock-move")
                    .ghost()
                    .xsmall()
                    .icon(Icon::new(icon));
                let button = button.tooltip_with_action(tooltip, &*action, None);
                div().ml_auto().child(button.on_click(move |_, window, cx| {
                    window.dispatch_action(action.boxed_clone(), cx)
                }))
            }));

        let panel = self.panels[self.active].view();
        let body = div()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            // Drawn again only when something it shows changed, not on each frame.
            .child(panel.cached(StyleRefinement::default().size_full()));

        let dock = v_flex()
            .id("dock")
            .relative()
            .bg(bg)
            .border_color(border_color)
            .child(header)
            .child(body)
            .child(self.resize_handle(cx))
            .on_drag_move(cx.listener(Self::edge_dragged));

        let (name, default, wide) = self.size_now(cx);
        let size = self.sizes.get(name).copied().flatten().unwrap_or(default);
        // A smaller window shrinks it, but its own size stays.
        let size = px(self.position.fit(size, wide, window.viewport_size()));
        match self.position {
            DockPosition::Left => dock.w(size).h_full().flex_shrink_0().border_r_1(),
            DockPosition::Right => dock.w(size).h_full().flex_shrink_0().border_l_1(),
            DockPosition::Bottom => dock.h(size).w_full().flex_shrink_0().border_t_1(),
        }
    }
}
