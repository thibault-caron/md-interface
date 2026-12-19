//! Outline: the headings of the active markdown file, indented by level.
//! A heading with subheadings has a chevron that folds them, like folders
//! in the file tree. Clicking a heading emits `RevealOffset`; the app sends
//! it to the main area, which also feeds this panel (`set_headings`) on
//! `OutlineChanged`.

use std::{
    collections::{HashMap, HashSet},
    ops::Range,
    path::{Path, PathBuf},
    rc::Rc,
};

use gpui_kit::assets::IconName;
use gpui_kit::component::ActiveTheme as _;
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
        cx: &mut Context<Self>,
    ) {
        self.top_level = headings.iter().map(|h| h.level).min().unwrap_or(1);
        self.path = path;
        self.headings = headings;
        self.rebuild_rows();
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
        div().size_full().py_1().child(
            uniform_list(
                "outline-rows",
                self.rows.len(),
                cx.processor(|this, range: Range<usize>, _window, cx| this.render_rows(range, cx)),
            )
            .size_full(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{Folds, visible};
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
