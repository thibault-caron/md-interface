//! Outline: the headings of the active markdown file, indented by level.
//! A heading with subheadings has a chevron that folds them, like folders
//! in the file tree. Clicking a heading emits `RevealOffset`; the app sends
//! it to the main area, which also feeds this panel (`set_headings`) on
//! `OutlineChanged`.

use std::{collections::HashSet, ops::Range, rc::Rc};

use gpui_kit::assets::IconName;
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use mdi_core::{Heading, Panel, RevealOffset};

pub const PANEL_ID: &str = "outline";

/// Indent per heading level below the document's top level.
const INDENT: f32 = 12.;

/// Names a heading across edits (its offset moves): level, text, and how
/// many headings with the same level and text come before it.
type Key = (u8, SharedString, usize);

#[derive(Default)]
pub struct OutlinePanel {
    headings: Rc<[Heading]>,
    keys: Vec<Key>,
    /// Folded headings. Kept when the list changes (edits, other tabs), so
    /// a heading stays folded while its level and text stay the same.
    folded: HashSet<Key>,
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

    pub fn set_headings(&mut self, headings: Rc<[Heading]>, cx: &mut Context<Self>) {
        self.top_level = headings.iter().map(|h| h.level).min().unwrap_or(1);
        self.keys = keys(&headings);
        self.headings = headings;
        self.rebuild_rows();
        cx.notify();
    }

    fn rebuild_rows(&mut self) {
        let levels: Vec<u8> = self.headings.iter().map(|h| h.level).collect();
        let folded: Vec<bool> = self.keys.iter().map(|k| self.folded.contains(k)).collect();
        self.rows = visible(&levels, &folded);
    }

    fn toggle_fold(&mut self, ix: usize, cx: &mut Context<Self>) {
        let Some(key) = self.keys.get(ix) else { return };
        if !self.folded.remove(key) {
            self.folded.insert(key.clone());
        }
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
                let marker = match (self.has_children(ix), self.folded.contains(&self.keys[ix])) {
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

fn keys(headings: &[Heading]) -> Vec<Key> {
    let mut seen: std::collections::HashMap<(u8, SharedString), usize> = Default::default();
    headings
        .iter()
        .map(|h| {
            let n = seen.entry((h.level, h.text.clone())).or_insert(0);
            *n += 1;
            (h.level, h.text.clone(), *n - 1)
        })
        .collect()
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
    use super::visible;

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
        // A folded heading inside a folded one stays folded when shown again.
        assert_eq!(
            visible(&levels, &[false, true, true, false, false]),
            [0, 1, 3, 4]
        );
    }
}
