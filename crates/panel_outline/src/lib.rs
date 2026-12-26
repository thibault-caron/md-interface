//! Outline: the headings of the active markdown file, indented by level.
//! A heading with subheadings has a chevron that folds them, like folders
//! in the file tree; two buttons fold and unfold all. The heading of the
//! section being read or edited (`set_section`) is highlighted. Clicking a heading emits `RevealOffset`; the app sends
//! it to the main area, which also feeds this panel (`set_headings`) on
//! `OutlineChanged`.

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
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use mdi_core::{Heading, Panel, RevealOffset};

pub const PANEL_ID: &str = "outline";

/// Indent per heading level below the document's top level.
const INDENT: f32 = 12.;

#[derive(Default)]
pub struct OutlinePanel {
    headings: Rc<[Heading]>,
    /// The document shown.
    path: Option<PathBuf>,
    folded: Folds,
    /// The headings shown (not inside a folded one), by index.
    rows: Vec<usize>,
    /// The smallest level in `headings`: drawn without indent.
    top_level: u8,
    /// The current section's heading, by index.
    section: Option<usize>,
    scroll: UniformListScrollHandle,
}

impl EventEmitter<RevealOffset> for OutlinePanel {}

impl OutlinePanel {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_headings(
        &mut self,
        path: Option<PathBuf>,
        headings: Rc<[Heading]>,
        section: Option<usize>,
        cx: &mut Context<Self>,
    ) {
        self.top_level = headings.iter().map(|h| h.level).min().unwrap_or(1);
        self.path = path;
        self.headings = headings;
        self.section = section;
        self.rebuild_rows();
        // Even if its index is the same: its row may have moved.
        self.show_section();
        cx.notify();
    }

    /// Highlights heading `section` and keeps it in view.
    pub fn set_section(&mut self, section: Option<usize>, cx: &mut Context<Self>) {
        if self.section != section {
            self.section = section;
            self.show_section();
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
        self.rebuild_rows();
        self.show_section();
        cx.notify();
    }

    fn is_folded(&self, ix: usize) -> bool {
        self.folded
            .contains(self.path.as_deref(), &self.headings[ix].id)
    }

    fn rebuild_rows(&mut self) {
        let levels: Vec<u8> = self.headings.iter().map(|h| h.level).collect();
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
        self.rebuild_rows();
        cx.notify();
    }

    /// Whether heading `ix` has subheadings (the next one is deeper).
    fn has_children(&self, ix: usize) -> bool {
        match (self.headings.get(ix), self.headings.get(ix + 1)) {
            (Some(h), Some(next)) => next.level > h.level,
            _ => false,
        }
    }

    fn render_rows(&mut self, range: Range<usize>, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        let theme = cx.theme();
        let (hover, muted) = (theme.accent, theme.muted_foreground);
        let current = section_row(&self.rows, self.section);
        range
            .filter_map(|row| {
                let ix = *self.rows.get(row)?;
                let heading = &self.headings[ix];
                let offset = heading.offset;
                let depth = heading.level.saturating_sub(self.top_level);
                let marker = match (self.has_children(ix), self.is_folded(ix)) {
                    (true, true) => "▸",
                    (true, false) => "▾",
                    (false, _) => "",
                };
                Some(
                    div()
                        .id(("outline-heading", ix))
                        .flex()
                        .w_full()
                        .h(px(24.))
                        .items_center()
                        .pl(px(4. + depth as f32 * INDENT))
                        .pr_2()
                        .text_sm()
                        .cursor_pointer()
                        .hover(move |s| s.bg(hover))
                        .when(current == Some(row), |d| d.bg(hover))
                        .child(
                            div()
                                .id(("outline-fold", ix))
                                .flex_shrink_0()
                                .w(px(14.))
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
                        .on_click(cx.listener(move |_, _, _, cx| cx.emit(RevealOffset(offset)))),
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
}

impl Render for OutlinePanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.headings.is_empty() {
            return div()
                .size_full()
                .child(shared::ui::placeholder("No headings", cx));
        }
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
            .justify_end()
            .px_1()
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
            cx.processor(|this, range: Range<usize>, _window, cx| this.render_rows(range, cx)),
        )
        .track_scroll(&self.scroll)
        .flex_1()
        .min_h_0();
        div()
            .size_full()
            .flex()
            .flex_col()
            .py_1()
            .child(buttons)
            .child(rows)
    }
}

#[cfg(test)]
mod tests {
    use super::{Folds, section_row, visible};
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
    use mdi_core::Heading;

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
            p.set_headings(Some("a.md".into()), headings.into(), Some(last), cx)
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
        let (panel, cx) = cx.add_window_view(|_, _| OutlinePanel::new());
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
        let (panel, cx) = cx.add_window_view(|_, _| OutlinePanel::new());
        list(&panel, &[1, 2, 3, 2, 3], cx);
        panel.update(cx, |p, cx| p.fold_all(true, cx));
        assert_eq!(rows(&panel, cx), [0, 1, 3], "the title stays open");
        panel.update(cx, |p, cx| p.fold_all(false, cx));
        assert_eq!(rows(&panel, cx), [0, 1, 2, 3, 4]);
        list(&panel, &[1, 2, 1, 2], cx);
        panel.update(cx, |p, cx| p.fold_all(true, cx));
        assert_eq!(rows(&panel, cx), [0, 2]);
    }
}
