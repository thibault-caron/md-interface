//! The source's line numbers, in the margin ([`ViewStyle::line_numbers`]):
//! of each block, each line of code and each row of a table. The next lines
//! of a paragraph have none: they are drawn as one text.

use std::rc::Rc;

use gpui_kit::*;
use mdi_markdown::{
    Parsed, Side,
    model::{Block, BlockKind},
    selection::TextPos,
};

use crate::{ViewStyle, cursor::Drawn, doc::Source, render::PADDING};

/// Between the numbers and the text.
const GAP: f32 = 14.;

pub(crate) struct LineNumbers {
    parsed: Rc<Parsed>,
    /// The text of `parsed`.
    source: Source,
    color: Hsla,
    font: Font,
    size: Pixels,
    /// The margin they need, `PADDING` included.
    pub(crate) margin: Pixels,
}

impl LineNumbers {
    pub(crate) fn new(parsed: Rc<Parsed>, source: Source, style: &ViewStyle) -> Self {
        let size = style.font_size * 0.7;
        // Of a fixed width at first: the text does not move at line 10.
        let digits = (source.line_of(source.len()) + 1).to_string().len().max(3);
        Self {
            parsed,
            source,
            color: style.muted_text.opacity(0.6),
            font: font(style.mono_font_family.clone()),
            size,
            margin: (size * (0.62 * digits as f32) + px(GAP + 6.)).max(px(PADDING)),
        }
    }

    /// Those of block `ix`, over its box; its texts are in `layouts`.
    pub(crate) fn of_block(
        self: &Rc<Self>,
        ix: usize,
        block: &Block,
        layouts: Rc<Vec<Drawn>>,
    ) -> Option<impl IntoElement + use<>> {
        if block.is_blank() {
            return None;
        }
        let this = self.clone();
        let textless = block.is_textless();
        let centered = !matches!(block.kind, BlockKind::Image(_));
        let columns = match &block.kind {
            BlockKind::Table(table) => table.rows.first().map_or(1, |row| row.len().max(1)),
            _ => 1,
        };
        // Front matter: beside its keys.
        let keys = block.properties().iter().scan(0, |next, property| {
            let key = *next;
            *next += property.cells.len();
            Some(key)
        });
        let keys: Vec<usize> = keys.collect();
        let numbers = canvas(
            |_, _, _| {},
            move |bounds, _, window, cx| {
                let right = bounds.left();
                if textless {
                    let Some(block) = this.parsed.block(ix) else {
                        return;
                    };
                    let height = match centered {
                        true => bounds.size.height,
                        false => this.size * 1.5,
                    };
                    let at = point(right, bounds.top());
                    return this.paint(block.range.start, at, height, window, cx);
                }
                let seen = window.content_mask().bounds;
                let mut last = None;
                for (cell, drawn) in layouts.iter().enumerate().step_by(columns) {
                    if !keys.is_empty() && keys.binary_search(&cell).is_err() {
                        continue;
                    }
                    let height = drawn.line_height();
                    let (mut y, mut offset) = (drawn.layout.bounds().top(), 0);
                    for line in drawn.layout.line_layouts() {
                        // Lines typed that the parse leaves out, or below.
                        if offset > drawn.len || y > seen.bottom() {
                            break;
                        }
                        if y + height >= seen.top()
                            && let Some(at) = this
                                .parsed
                                .source_of(TextPos::new(ix, cell, offset), Side::After)
                        {
                            // A `<br>` starts no line of the source.
                            let number = this.source.line_of(at);
                            if last.replace(number) != Some(number) {
                                this.paint(at, point(right, y), height, window, cx);
                            }
                        }
                        y += line.size(height).height;
                        offset += line.len() + 1;
                    }
                }
            },
        );
        Some(numbers.absolute().inset_0())
    }

    /// That of an empty line, which starts at byte `at`, over its box.
    pub(crate) fn of_empty_line(self: &Rc<Self>, at: usize) -> impl IntoElement + use<> {
        let this = self.clone();
        canvas(
            |_, _, _| {},
            move |bounds, _, window, cx| {
                this.paint(at, bounds.origin, bounds.size.height, window, cx)
            },
        )
        .absolute()
        .inset_0()
    }

    /// The number of the line of byte `at`, left of `place`, in the middle of
    /// a line `height` high.
    fn paint(
        &self,
        at: usize,
        place: Point<Pixels>,
        height: Pixels,
        window: &mut Window,
        cx: &mut App,
    ) {
        let number = self.source.line_of(at) + 1;
        let text = SharedString::from(number.to_string());
        let run = TextRun {
            len: text.len(),
            font: self.font.clone(),
            color: self.color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let line = window
            .text_system()
            .shape_line(text, self.size, &[run], None);
        let origin = point(place.x - px(GAP) - line.width(), place.y);
        line.paint(origin, height, TextAlign::Left, None, window, cx)
            .ok();
        #[cfg(test)]
        PAINTED_NUMBERS.with_borrow_mut(|all| all.push((number, place.y)));
    }
}

#[cfg(test)]
thread_local! {
    /// The numbers painted, and the top of their lines.
    pub(crate) static PAINTED_NUMBERS: std::cell::RefCell<Vec<(usize, Pixels)>> =
        const { std::cell::RefCell::new(Vec::new()) };
}
