//! Outline: the headings of the active markdown file, indented by level.
//! A heading with subheadings has a chevron that folds them, like folders
//! in the file tree; two buttons fold and unfold all. The heading of the
//! section being read or edited (`set_section`) is highlighted. Clicking a heading emits `RevealOffset`; the app sends
//! it to the main area, which also feeds this panel (`set_headings`) on
//! `OutlineChanged`.
//!
//! The field at the top has the keyboard: it filters the headings, and the
//! arrows select one. Dragging a heading, its menu or `Alt` and the arrows
//! emit `EditSection`, for the main area too.

use std::{
    collections::{HashMap, HashSet},
    ops::Range,
    path::{Path, PathBuf},
    rc::Rc,
};

use gpui_kit::assets::IconName;
use gpui_kit::component::{
    ActiveTheme as _, Icon, Sizable as _,
    button::{Button, ButtonVariants as _},
    input::{Input, InputEvent, InputState},
    menu::ContextMenuExt as _,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use mdi_core::{Heading, OutlineChanged, Panel, RevealOffset};
pub use mdi_markdown::commands::SectionEdit;

pub const PANEL_ID: &str = "outline";

/// Where the panel's keys are bound: its field has the keyboard.
pub const INPUT_CONTEXT: &str = "OutlinePanel > Input";

actions!(
    outline_panel,
    [
        SelectPrev,
        SelectNext,
        Confirm,
        Dismiss,
        /// Folds the heading selected, or goes to the one it is under.
        Fold,
        /// Unfolds it, or goes to the first one under it.
        Unfold,
        MoveUp,
        MoveDown,
        Promote,
        Demote,
    ]
);

/// The user wants this done to the section of heading `heading`, by its
/// place in the list.
#[derive(Clone, Copy, Debug)]
pub struct EditSection {
    pub heading: usize,
    pub edit: SectionEdit,
}

/// A heading being dragged, from the list as it was.
struct Dragged {
    ix: usize,
    headings: Rc<[Heading]>,
}

/// What follows the mouse.
struct DraggedText(SharedString);

impl Render for DraggedText {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        div()
            .px_2()
            .rounded(theme.radius)
            .bg(theme.popover)
            .text_color(theme.popover_foreground)
            .border_1()
            .border_color(theme.border)
            .child(self.0.clone())
    }
}

/// Indent per heading level below the document's top level, in rems.
const INDENT: f32 = 0.75;

pub struct OutlinePanel {
    filter: Entity<InputState>,
    /// The heading the keyboard is on, by index.
    selected: Option<usize>,
    headings: Rc<[Heading]>,
    /// The document shown.
    path: Option<PathBuf>,
    folded: Folds,
    /// The headings shown, by index: those not inside a folded one, or those
    /// that match the filter and what they are under.
    rows: Vec<usize>,
    /// The smallest level in `headings`: drawn without indent.
    top_level: u8,
    /// The current section's heading, by index.
    section: Option<usize>,
    scroll: UniformListScrollHandle,
}

impl EventEmitter<RevealOffset> for OutlinePanel {}
impl EventEmitter<EditSection> for OutlinePanel {}

impl OutlinePanel {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let filter = cx.new(|cx| InputState::new(window, cx).placeholder("Filter headings"));
        cx.subscribe(&filter, |this, _, event, cx| {
            if matches!(event, InputEvent::Change) {
                this.filter_changed(cx);
            }
        })
        .detach();
        Self {
            filter,
            selected: None,
            headings: Rc::default(),
            path: None,
            folded: Folds::default(),
            rows: Vec::new(),
            top_level: 1,
            section: None,
            scroll: UniformListScrollHandle::new(),
        }
    }

    /// What is typed in the field, in lower case.
    fn wanted(&self, cx: &App) -> String {
        self.filter.read(cx).value().trim().to_lowercase()
    }

    fn matches(&self, ix: usize, wanted: &str) -> bool {
        self.headings[ix].text.to_lowercase().contains(wanted)
    }

    fn filter_changed(&mut self, cx: &mut Context<Self>) {
        self.rebuild_rows(cx);
        let wanted = self.wanted(cx);
        self.selected = None;
        if wanted.is_empty() {
            self.show_section();
        } else {
            let first = self.rows.iter().find(|&&ix| self.matches(ix, &wanted));
            self.select(first.copied(), cx);
        }
        cx.notify();
    }

    fn select(&mut self, ix: Option<usize>, cx: &mut Context<Self>) {
        self.selected = ix;
        if let Some(row) = section_row(&self.rows, ix) {
            self.scroll.scroll_to_item(row, ScrollStrategy::Nearest);
        }
        cx.notify();
    }

    /// The row of the heading selected, or at first of the section shown.
    fn selected_row(&self) -> Option<usize> {
        section_row(&self.rows, self.selected.or(self.section))
    }

    fn selected_heading(&self) -> Option<usize> {
        self.rows.get(self.selected_row()?).copied()
    }

    /// The next heading (`1`) or the one before (`-1`), around the ends.
    /// With a filter, only those that match.
    fn step(&mut self, by: isize, cx: &mut Context<Self>) {
        let wanted = self.wanted(cx);
        let count = self.rows.len() as isize;
        let from = match (self.selected_row(), by) {
            (Some(row), _) => row as isize,
            (None, 1) => -1,
            (None, _) => count,
        };
        let rows = (1..=count).map(|n| self.rows[(from + n * by).rem_euclid(count) as usize]);
        let next = rows.into_iter().find(|&ix| self.matches(ix, &wanted));
        if next.is_some() {
            self.select(next, cx);
        }
    }

    /// `Left`, `Right`: with a filter, they are the field's.
    fn fold_selected(&mut self, fold: bool, cx: &mut Context<Self>) {
        let Some(ix) = self.selected_heading() else {
            return;
        };
        if !self.wanted(cx).is_empty() {
            return cx.propagate();
        }
        if self.has_children(ix) && self.is_folded(ix) != fold {
            self.toggle_fold(ix, cx);
            return self.select(Some(ix), cx);
        }
        let level = self.headings[ix].level;
        let to = match fold {
            true => self.headings[..ix].iter().rposition(|h| h.level < level),
            false => self.has_children(ix).then_some(ix + 1),
        };
        self.select(to.or(Some(ix)), cx);
    }

    fn confirm(&mut self, cx: &mut Context<Self>) {
        if let Some(ix) = self.selected_heading() {
            cx.emit(RevealOffset(self.headings[ix].offset));
        }
    }

    /// Empties the field; if it is, hides the panel.
    fn dismiss(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.filter.read(cx).value().is_empty() {
            return window.dispatch_action(self.toggle_action(), cx);
        }
        let filter = self.filter.clone();
        filter.update(cx, |filter, cx| filter.set_value("", window, cx));
        self.filter_changed(cx);
    }

    fn edit_selected(&mut self, edit: SectionEdit, cx: &mut Context<Self>) {
        if let Some(heading) = self.selected_heading() {
            // It stays selected where it goes.
            self.selected = Some(heading);
            cx.emit(EditSection { heading, edit });
        }
    }

    /// Dropped on heading `on`: before it. `None`: under the last one.
    fn dropped(&mut self, dragged: &Dragged, on: Option<usize>, cx: &mut Context<Self>) {
        // The list may have changed meanwhile.
        if on != Some(dragged.ix) && Rc::ptr_eq(&dragged.headings, &self.headings) {
            self.selected = Some(dragged.ix);
            cx.emit(EditSection {
                heading: dragged.ix,
                edit: SectionEdit::MoveBefore(on),
            });
        }
    }

    pub fn set_headings(
        &mut self,
        OutlineChanged {
            path,
            headings,
            section,
            moved,
        }: OutlineChanged,
        cx: &mut Context<Self>,
    ) {
        // Where the heading selected is now. The id of one that moved may be
        // another's of the same name.
        let same = self.path == path;
        let id = self
            .selected
            .filter(|_| same)
            .map(|ix| &self.headings[ix].id);
        self.selected = id.and_then(|id| {
            let by_id = || headings.iter().position(|h| h.id == *id);
            moved.or_else(by_id)
        });
        self.top_level = headings.iter().map(|h| h.level).min().unwrap_or(1);
        self.path = path;
        self.headings = headings;
        self.section = section;
        self.rebuild_rows(cx);
        // Even if its index is the same: its row may have moved.
        self.show_section();
        cx.notify();
    }

    /// Highlights heading `section` and keeps it in view.
    pub fn set_section(&mut self, section: Option<usize>, cx: &mut Context<Self>) {
        if self.section != section {
            self.section = section;
            if self.wanted(cx).is_empty() {
                self.show_section();
            }
            cx.notify();
        }
    }

    fn show_section(&self) {
        if let Some(row) = section_row(&self.rows, self.section) {
            self.scroll.scroll_to_item(row, ScrollStrategy::Nearest);
        }
    }

    /// Folds (or unfolds) every heading that has subheadings, but not a lone
    /// top one (the document's title): only its row would stay.
    fn fold_all(&mut self, fold: bool, cx: &mut Context<Self>) {
        let Some(path) = &self.path else {
            return;
        };
        let top = |h: &&Heading| h.level == self.top_level;
        let title = self.headings.iter().filter(top).count() == 1;
        let folded = (0..self.headings.len())
            .filter(|&ix| fold && self.has_children(ix))
            .filter(|&ix| !(title && top(&&self.headings[ix])))
            .map(|ix| self.headings[ix].id.clone())
            .collect();
        self.folded.0.insert(path.clone(), folded);
        self.rebuild_rows(cx);
        self.show_section();
        cx.notify();
    }

    fn is_folded(&self, ix: usize) -> bool {
        self.folded
            .contains(self.path.as_deref(), &self.headings[ix].id)
    }

    fn rebuild_rows(&mut self, cx: &App) {
        let levels: Vec<u8> = self.headings.iter().map(|h| h.level).collect();
        let wanted = self.wanted(cx);
        if !wanted.is_empty() {
            let matches = |ix| self.matches(ix, &wanted);
            self.rows = matching(&levels, matches);
            return;
        }
        let folded: Vec<bool> = (0..self.headings.len())
            .map(|ix| self.is_folded(ix))
            .collect();
        self.rows = visible(&levels, &folded);
    }

    fn toggle_fold(&mut self, ix: usize, cx: &mut Context<Self>) {
        let (Some(path), Some(heading)) = (&self.path, self.headings.get(ix)) else {
            return;
        };
        self.folded.toggle(path, &heading.id);
        self.rebuild_rows(cx);
        cx.notify();
    }

    /// Whether heading `ix` has subheadings (the next one is deeper).
    fn has_children(&self, ix: usize) -> bool {
        match (self.headings.get(ix), self.headings.get(ix + 1)) {
            (Some(h), Some(next)) => next.level > h.level,
            _ => false,
        }
    }

    fn render_rows(
        &mut self,
        range: Range<usize>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let theme = cx.theme();
        let (hover, muted, line) = (theme.accent, theme.muted_foreground, theme.drag_border);
        let wanted = self.wanted(cx);
        let keyboard = self.has_keyboard(window, cx);
        let selected = self.selected_row().filter(|_| keyboard);
        let this = cx.entity().downgrade();
        let current = section_row(&self.rows, self.section);
        range
            .filter_map(|row| {
                let ix = *self.rows.get(row)?;
                let heading = &self.headings[ix];
                let offset = heading.offset;
                let depth = heading.level.saturating_sub(self.top_level);
                let text = heading.text.clone();
                let dragged = Dragged {
                    ix,
                    headings: self.headings.clone(),
                };
                let (menu_of, listed) = (this.clone(), self.headings.clone());
                let marker = match (self.has_children(ix), self.is_folded(ix)) {
                    _ if !wanted.is_empty() => "",
                    (true, true) => "▸",
                    (true, false) => "▾",
                    (false, _) => "",
                };
                Some(
                    shared::ui::list_row(("outline-heading", ix), cx)
                        .debug_selector(move || format!("outline-heading-{ix}"))
                        .h_6()
                        .pl(rems(0.25 + depth as f32 * INDENT))
                        .pr_2()
                        .when(current == Some(row), |d| d.bg(hover))
                        .border_1()
                        .border_color(match selected == Some(row) {
                            true => line,
                            false => transparent_black(),
                        })
                        // Only there to tell where one that matches is.
                        .when(!self.matches(ix, &wanted), |d| d.text_color(muted))
                        .child(
                            div()
                                .id(("outline-fold", ix))
                                .flex_shrink_0()
                                .w_3p5()
                                .text_color(muted)
                                .child(marker)
                                .when(!marker.is_empty(), |d| {
                                    d.on_click(cx.listener(move |this, _, _, cx| {
                                        cx.stop_propagation();
                                        this.toggle_fold(ix, cx);
                                    }))
                                }),
                        )
                        .child(
                            div()
                                .min_w_0()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .child(heading.text.clone()),
                        )
                        .on_click(cx.listener(move |_, _, _, cx| cx.emit(RevealOffset(offset))))
                        .on_drag(dragged, move |_, _, _, cx| {
                            cx.new(|_| DraggedText(text.clone()))
                        })
                        .drag_over::<Dragged>(move |s, _, _, _| s.border_t_2().border_color(line))
                        .on_drop(cx.listener(move |this, dragged: &Dragged, _, cx| {
                            this.dropped(dragged, Some(ix), cx)
                        }))
                        .context_menu(move |menu, _, _| {
                            let item = |label, edit| {
                                let (this, listed) = (menu_of.clone(), listed.clone());
                                shared::menu::item(label, move |_, cx| {
                                    this.update(cx, |this, cx| {
                                        // As for one dropped.
                                        if Rc::ptr_eq(&listed, &this.headings) {
                                            this.selected = Some(ix);
                                            this.edit_selected(edit, cx)
                                        }
                                    })
                                    .ok();
                                })
                            };
                            menu.item(item("Move Section Up", SectionEdit::MoveUp))
                                .item(item("Move Section Down", SectionEdit::MoveDown))
                                .separator()
                                .item(item("Promote Section", SectionEdit::Promote))
                                .item(item("Demote Section", SectionEdit::Demote))
                        })
                        .into_any_element(),
                )
            })
            .collect()
    }
}

/// Folded headings by document, named by heading id (its offset moves with
/// edits). Kept while switching tabs.
#[derive(Default)]
struct Folds(HashMap<PathBuf, HashSet<SharedString>>);

impl Folds {
    fn contains(&self, path: Option<&Path>, id: &SharedString) -> bool {
        path.and_then(|p| self.0.get(p))
            .is_some_and(|f| f.contains(id))
    }

    fn toggle(&mut self, path: &Path, id: &SharedString) {
        let folded = self.0.entry(path.to_path_buf()).or_default();
        if !folded.remove(id) {
            folded.insert(id.clone());
        }
    }
}

/// The row of heading `section`, or of the folded one that hides it.
fn section_row(rows: &[usize], section: Option<usize>) -> Option<usize> {
    let section = section?;
    rows.partition_point(|&ix| ix <= section).checked_sub(1)
}

/// The headings not hidden by a folded heading above them: a folded
/// heading hides the ones after it that are deeper than it.
fn visible(levels: &[u8], folded: &[bool]) -> Vec<usize> {
    let mut rows = Vec::new();
    let mut hide_deeper_than: Option<u8> = None;
    for (ix, &level) in levels.iter().enumerate() {
        match hide_deeper_than {
            Some(top) if level > top => continue,
            _ => hide_deeper_than = None,
        }
        rows.push(ix);
        if folded[ix] {
            hide_deeper_than = Some(level);
        }
    }
    rows
}

/// The headings that match, and those they are under.
fn matching(levels: &[u8], matches: impl Fn(usize) -> bool) -> Vec<usize> {
    let mut rows = Vec::new();
    // The level of the last one shown: from the end, what it is under is less.
    let mut under = 0;
    for (ix, &level) in levels.iter().enumerate().rev() {
        if matches(ix) || level < under {
            rows.push(ix);
            under = level;
        }
    }
    rows.reverse();
    rows
}

impl Panel for OutlinePanel {
    fn panel_id(&self) -> &'static str {
        PANEL_ID
    }
    fn title(&self) -> SharedString {
        "Outline".into()
    }
    fn icon(&self) -> IconName {
        IconName::ListTree
    }
    fn toggle_action(&self) -> Box<dyn Action> {
        Box::new(mdi_core::actions::ToggleOutline)
    }
    fn keyboard_focus(&self, cx: &App) -> Option<FocusHandle> {
        Some(self.filter.read(cx).focus_handle(cx))
    }
}

impl Render for OutlinePanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let button = |id, icon, tooltip, fold| {
            Button::new(id)
                .ghost()
                .xsmall()
                .icon(Icon::new(icon))
                .tooltip(tooltip)
                .on_click(cx.listener(move |this, _, _, cx| this.fold_all(fold, cx)))
        };
        let buttons = div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .px_2()
            .pb_1()
            .child(
                div().flex_1().min_w_0().pr_1().child(
                    Input::new(&self.filter)
                        .small()
                        .prefix(Icon::new(IconName::Search).small()),
                ),
            )
            .child(button(
                "outline-fold-all",
                IconName::ListChevronsDownUp,
                "Fold all",
                true,
            ))
            .child(button(
                "outline-unfold-all",
                IconName::ListChevronsUpDown,
                "Unfold all",
                false,
            ));
        let rows = uniform_list(
            "outline-rows",
            self.rows.len(),
            cx.processor(|this, range: Range<usize>, window, cx| {
                this.render_rows(range, window, cx)
            }),
        )
        .track_scroll(&self.scroll)
        .flex_1()
        .min_h_0();
        let empty = match (self.headings.is_empty(), self.rows.is_empty()) {
            (true, _) => Some("No headings"),
            (_, true) => Some("No heading matches"),
            _ => None,
        };
        let edit =
            |edit| move |this: &mut Self, cx: &mut Context<Self>| this.edit_selected(edit, cx);
        let (up, down) = (edit(SectionEdit::MoveUp), edit(SectionEdit::MoveDown));
        let (promote, demote) = (edit(SectionEdit::Promote), edit(SectionEdit::Demote));
        div()
            .id("outline-panel")
            .key_context("OutlinePanel")
            .on_action(cx.listener(|this, _: &SelectPrev, _, cx| this.step(-1, cx)))
            .on_action(cx.listener(|this, _: &SelectNext, _, cx| this.step(1, cx)))
            .on_action(cx.listener(|this, _: &Confirm, _, cx| this.confirm(cx)))
            .on_action(cx.listener(|this, _: &Dismiss, window, cx| this.dismiss(window, cx)))
            .on_action(cx.listener(|this, _: &Fold, _, cx| this.fold_selected(true, cx)))
            .on_action(cx.listener(|this, _: &Unfold, _, cx| this.fold_selected(false, cx)))
            .on_action(cx.listener(move |this, _: &MoveUp, _, cx| up(this, cx)))
            .on_action(cx.listener(move |this, _: &MoveDown, _, cx| down(this, cx)))
            .on_action(cx.listener(move |this, _: &Promote, _, cx| promote(this, cx)))
            .on_action(cx.listener(move |this, _: &Demote, _, cx| demote(this, cx)))
            // Below the last heading: to the end.
            .on_drop(cx.listener(|this, dragged: &Dragged, _, cx| this.dropped(dragged, None, cx)))
            .size_full()
            .flex()
            .flex_col()
            .py_1()
            .child(buttons)
            .map(|d| match empty {
                Some(text) => d.child(shared::ui::placeholder(text, cx)),
                None => d.child(rows),
            })
    }
}

#[cfg(test)]
mod tests {
    use super::{Folds, matching, section_row, visible};
    use std::path::PathBuf;

    #[test]
    fn folds_belong_to_one_document() {
        let (a, b) = (PathBuf::from("a.md"), PathBuf::from("b.md"));
        let notes = "notes".into();
        let mut folds = Folds::default();
        folds.toggle(&a, &notes);
        assert!(folds.contains(Some(&a), &notes));
        assert!(!folds.contains(Some(&b), &notes), "same heading in b.md");
        assert!(!folds.contains(None, &notes));
        folds.toggle(&a, &notes);
        assert!(!folds.contains(Some(&a), &notes));
    }

    #[test]
    fn a_folded_heading_stands_for_its_subheadings() {
        let rows = [0, 1, 4]; // 2 and 3 are folded in 1.
        assert_eq!(section_row(&rows, None), None);
        assert_eq!(section_row(&rows, Some(1)), Some(1));
        assert_eq!(section_row(&rows, Some(3)), Some(1));
        assert_eq!(section_row(&rows, Some(4)), Some(2));
        assert_eq!(section_row(&[], Some(4)), None);
    }

    #[test]
    fn a_match_is_shown_with_what_it_is_under() {
        // # A, ## B, ### C, ## D, # E, ## F
        let levels = [1, 2, 3, 2, 1, 2];
        assert_eq!(matching(&levels, |ix| ix == 2), [0, 1, 2]);
        assert_eq!(matching(&levels, |ix| ix == 3), [0, 3]);
        assert_eq!(matching(&levels, |ix| ix == 0 || ix == 5), [0, 4, 5]);
        assert!(matching(&levels, |_| false).is_empty());
    }

    #[test]
    fn folding_hides_deeper_headings_only() {
        // # A, ## B, ### C, ## D, # E
        let levels = [1, 2, 3, 2, 1];
        assert_eq!(visible(&levels, &[false; 5]), [0, 1, 2, 3, 4]);
        assert_eq!(
            visible(&levels, &[false, true, false, false, false]),
            [0, 1, 3, 4]
        );
        assert_eq!(visible(&levels, &[true, true, false, false, false]), [0, 4]);
        // The last heading folded, and a level skip (# then ###).
        assert_eq!(
            visible(&levels, &[false, false, false, false, true]),
            [0, 1, 2, 3, 4]
        );
        assert_eq!(visible(&[1, 3, 2], &[true, false, false]), [0]);
        // A folded heading inside a folded one stays folded when shown again.
        assert_eq!(
            visible(&levels, &[false, true, true, false, false]),
            [0, 1, 3, 4]
        );
    }
}

#[cfg(test)]
mod panel_tests {
    use super::OutlinePanel;
    use gpui_kit::{Entity, TestAppContext, VisualTestContext, px, size};
    use mdi_core::{Heading, OutlineChanged};

    /// Lists headings of these levels, the last one's section current.
    fn list(panel: &Entity<OutlinePanel>, levels: &[u8], cx: &mut VisualTestContext) {
        let heading = |(ix, &level): (usize, &u8)| Heading {
            level,
            text: format!("H{ix}").into(),
            offset: ix * 10,
            id: format!("h{ix}").into(),
        };
        let headings: Vec<_> = levels.iter().enumerate().map(heading).collect();
        let last = headings.len() - 1;
        panel.update(cx, |p, cx| {
            let changed = OutlineChanged {
                path: Some("a.md".into()),
                headings: headings.into(),
                section: Some(last),
                moved: None,
            };
            p.set_headings(changed, cx)
        });
        cx.run_until_parked();
    }

    fn rows(panel: &Entity<OutlinePanel>, cx: &VisualTestContext) -> Vec<usize> {
        panel.read_with(cx, |p, _| p.rows.clone())
    }

    /// Also when only the list changes, not the section's index.
    #[gpui_kit::test]
    fn keeps_the_section_in_view(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let (panel, cx) = cx.add_window_view(OutlinePanel::new);
        cx.simulate_resize(size(px(200.), px(300.)));
        // (scrolled by, at most)
        let scrolled = |cx: &VisualTestContext| {
            panel.read_with(cx, |p, _| {
                let handle = p.scroll.0.borrow().base_handle.clone();
                (-handle.offset().y, handle.max_offset().y)
            })
        };
        panel.update(cx, |p, cx| p.set_section(Some(102), cx));
        list(&panel, &[1; 103], cx);
        let (by, most) = scrolled(cx);
        assert!(most > px(1000.) && by == most, "{by} of {most}");
        panel.update(cx, |p, cx| p.set_section(Some(0), cx));
        cx.run_until_parked();
        assert_eq!(scrolled(cx).0, px(0.));
    }

    #[gpui_kit::test]
    fn folds_all_but_a_lone_title(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let (panel, cx) = cx.add_window_view(OutlinePanel::new);
        list(&panel, &[1, 2, 3, 2, 3], cx);
        panel.update(cx, |p, cx| p.fold_all(true, cx));
        assert_eq!(rows(&panel, cx), [0, 1, 3], "the title stays open");
        panel.update(cx, |p, cx| p.fold_all(false, cx));
        assert_eq!(rows(&panel, cx), [0, 1, 2, 3, 4]);
        list(&panel, &[1, 2, 1, 2], cx);
        panel.update(cx, |p, cx| p.fold_all(true, cx));
        assert_eq!(rows(&panel, cx), [0, 2]);
    }

    #[gpui_kit::test]
    fn the_keyboard_selects_folds_and_edits(cx: &mut TestAppContext) {
        use super::{EditSection, SectionEdit};
        use std::{cell::RefCell, rc::Rc};

        cx.update(gpui_kit::init);
        let (panel, cx) = cx.add_window_view(OutlinePanel::new);
        // # H0, ## H1, ### H2, ## H3
        list(&panel, &[1, 2, 3, 2], cx);
        let on = |cx: &VisualTestContext| panel.read_with(cx, |p, _| p.selected_heading());
        assert_eq!(on(cx), Some(3), "from the section shown");
        panel.update(cx, |p, cx| p.step(1, cx));
        assert_eq!(on(cx), Some(0), "around the end");
        panel.update(cx, |p, cx| {
            p.step(1, cx);
            p.fold_selected(true, cx);
        });
        assert_eq!((on(cx), rows(&panel, cx)), (Some(1), vec![0, 1, 3]));
        panel.update(cx, |p, cx| p.fold_selected(false, cx));
        assert_eq!((on(cx), rows(&panel, cx).len()), (Some(1), 4));
        panel.update(cx, |p, cx| p.fold_selected(false, cx));
        assert_eq!(on(cx), Some(2), "to the first one under it");
        panel.update(cx, |p, cx| p.fold_selected(true, cx));
        assert_eq!(on(cx), Some(1), "back to what it is under");

        let filter = |text: &'static str, cx: &mut VisualTestContext| {
            let input = panel.read_with(cx, |p, _| p.filter.clone());
            cx.update(|window, cx| {
                input.update(cx, |input, cx| input.set_value(text, window, cx));
                panel.update(cx, |p, cx| p.filter_changed(cx));
            });
        };
        filter("h3 ", cx);
        assert_eq!((on(cx), rows(&panel, cx)), (Some(3), vec![0, 3]));
        panel.update(cx, |p, cx| p.step(1, cx));
        assert_eq!(on(cx), Some(3), "the only one that matches");
        filter("", cx);
        assert_eq!(rows(&panel, cx).len(), 4);

        let seen = Rc::new(RefCell::new(Vec::new()));
        let told = seen.clone();
        cx.update(|_, cx| {
            cx.subscribe(&panel, move |_, e: &EditSection, _| {
                told.borrow_mut().push((e.heading, e.edit))
            })
            .detach();
        });
        panel.update(cx, |p, cx| p.edit_selected(SectionEdit::MoveUp, cx));
        cx.run_until_parked();
        assert_eq!(*seen.borrow(), [(3, SectionEdit::MoveUp)]);
    }
}
