//! Outline: the headings of the active markdown file, indented by level.
//! Clicking one emits `RevealOffset`; the app sends it to the main area,
//! which also feeds this panel (`set_headings`) on `OutlineChanged`.

use std::{ops::Range, rc::Rc};

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::*;
use mdi_core::{Heading, Panel, RevealOffset};

pub const PANEL_ID: &str = "outline";

/// Indent per heading level below the document's top level.
const INDENT: f32 = 12.;

#[derive(Default)]
pub struct OutlinePanel {
    headings: Rc<[Heading]>,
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
        self.headings = headings;
        cx.notify();
    }

    fn render_rows(&mut self, range: Range<usize>, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        let hover = cx.theme().accent;
        range
            .filter_map(|ix| {
                let heading = self.headings.get(ix)?;
                let offset = heading.offset;
                let depth = heading.level.saturating_sub(self.top_level);
                Some(
                    div()
                        .id(("outline-heading", ix))
                        .flex()
                        .w_full()
                        .h(px(24.))
                        .items_center()
                        .pl(px(8. + depth as f32 * INDENT))
                        .pr_2()
                        .text_sm()
                        .cursor_pointer()
                        .hover(move |s| s.bg(hover))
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

impl Panel for OutlinePanel {
    fn panel_id(&self) -> &'static str {
        PANEL_ID
    }
    fn title(&self) -> SharedString {
        "Outline".into()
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
                self.headings.len(),
                cx.processor(|this, range: Range<usize>, _window, cx| this.render_rows(range, cx)),
            )
            .size_full(),
        )
    }
}
