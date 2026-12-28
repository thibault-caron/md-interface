//! Draws the terminal's cells: backgrounds, then the text, by runs of the
//! same style.

use alacritty_terminal::{
    index::Point as Cell,
    term::cell::Flags,
    vte::ansi::{Color, CursorShape, NamedColor},
};
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::*;

use crate::{
    colors::{Palette, dim},
    shell::{Screen, Shell},
    terminal::Terminal,
};

/// A frame ready to draw.
pub struct Frame {
    quads: Vec<PaintQuad>,
    lines: Vec<(Point<Pixels>, ShapedLine)>,
    height: Pixels,
}

pub fn cells(panel: Entity<Terminal>) -> Canvas<Option<Frame>> {
    let of_paint = panel.clone();
    canvas(
        move |bounds, window, cx| {
            let theme = cx.theme();
            let face = font(theme.mono_font_family.clone());
            let size = theme.mono_font_size;
            let cell = cell_size(&face, size, cx);
            let count = |all: Pixels, one: Pixels| (all / one).floor().clamp(2., 1000.) as u16;
            let screen = Screen {
                columns: count(bounds.size.width, cell.width),
                lines: count(bounds.size.height, cell.height),
                cell: (cell.width.as_f32() as u16, cell.height.as_f32() as u16),
            };
            panel.update(cx, |panel, cx| {
                panel.grid = Some((bounds, cell));
                panel.fit(screen, cx);
            });
            let panel = panel.read(cx);
            let focused = panel.focus.is_focused(window) && window.is_window_active();
            let painter = Painter {
                origin: bounds.origin,
                cell,
                face,
                size,
                palette: Palette::new(cx),
                link: panel.link_shown(),
            };
            let shell = panel.shell()?;
            Some(painter.frame(shell, focused, &panel.composed, window))
        },
        move |bounds, frame, window, cx| {
            let focus = of_paint.read(cx).focus.clone();
            let input = ElementInputHandler::new(bounds, of_paint);
            window.handle_input(&focus, input, cx);
            let Some(frame) = frame else { return };
            window.with_content_mask(Some(ContentMask { bounds }), |window| {
                for quad in frame.quads {
                    window.paint_quad(quad);
                }
                for (at, line) in frame.lines {
                    line.paint(at, frame.height, TextAlign::Left, None, window, cx)
                        .ok();
                }
            });
        },
    )
}

/// As high as the font itself: the lines of boxes then join.
fn cell_size(face: &Font, size: Pixels, cx: &App) -> Size<Pixels> {
    let text = cx.text_system();
    let id = text.resolve_font(face);
    let width = text.ch_advance(id, size).unwrap_or(size * 0.6);
    // Below zero with some text engines.
    let height = text.ascent(id, size) + text.descent(id, size).abs();
    gpui_kit::size(width.max(px(1.)), height.ceil().max(px(1.)))
}

struct Painter {
    origin: Point<Pixels>,
    cell: Size<Pixels>,
    face: Font,
    size: Pixels,
    palette: Palette,
    /// The cells of a link to underline.
    link: Option<(Cell, Cell)>,
}

#[derive(Clone, PartialEq)]
struct Style {
    color: Hsla,
    flags: Flags,
}

/// Cells side by side, drawn at once.
struct Run {
    row: usize,
    column: usize,
    /// The columns it covers.
    width: usize,
    text: String,
    style: Style,
    /// Alone: a wide character, or one with marks over it.
    alone: bool,
}

impl Painter {
    fn at(&self, row: usize, column: usize) -> Point<Pixels> {
        let (width, height) = (self.cell.width, self.cell.height);
        self.origin + point(width * column as f32, height * row as f32)
    }

    fn block(&self, row: usize, column: usize, width: usize) -> Bounds<Pixels> {
        let size = size(self.cell.width * width as f32, self.cell.height);
        Bounds::new(self.at(row, column), size)
    }

    fn frame(&self, shell: &Shell, focused: bool, composed: &str, window: &mut Window) -> Frame {
        let mut quads = Vec::new();
        let mut runs: Vec<Run> = Vec::new();
        // Row, columns, color of the last background.
        let mut back: Option<(usize, usize, usize, Hsla)> = None;
        let term = shell.term.lock();
        let content = term.renderable_content();
        let offset = content.display_offset as i32;
        let row_of = |cell: Cell| usize::try_from(cell.line.0 + offset).ok();
        let cursor = content.cursor;
        let block = cursor.shape == CursorShape::Block && focused && composed.is_empty();
        for indexed in content.display_iter {
            let (at, cell) = (indexed.point, indexed.cell);
            let Some(row) = row_of(at) else { continue };
            let (column, mut flags) = (at.column.0, cell.flags);
            if self
                .link
                .is_some_and(|(first, last)| first <= at && at <= last)
            {
                flags |= Flags::UNDERLINE;
            }
            let set = content.colors;
            let mut color = self.palette.color(cell.fg, set);
            let mut under = self.palette.color(cell.bg, set);
            let mut plain = cell.bg == Color::Named(NamedColor::Background);
            if flags.contains(Flags::INVERSE) {
                std::mem::swap(&mut color, &mut under);
                plain = false;
            }
            if flags.contains(Flags::DIM) {
                color = dim(color);
            }
            if content.selection.is_some_and(|s| s.contains(at)) {
                under = self.palette.selection;
                plain = false;
            }
            if block && at == cursor.point {
                color = self.palette.background;
            }
            if !plain {
                match &mut back {
                    Some((r, _, end, c)) if *r == row && *end == column && *c == under => *end += 1,
                    _ => {
                        let next = (row, column, column + 1, under);
                        if let Some((row, start, end, color)) = back.replace(next) {
                            quads.push(fill(self.block(row, start, end - start), color));
                        }
                    }
                }
            }
            let spacer = Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER;
            if flags.intersects(spacer | Flags::HIDDEN) {
                continue;
            }
            let lines = Flags::ALL_UNDERLINES | Flags::STRIKEOUT;
            let blank = cell.c == ' ' || cell.c.is_control();
            if blank && !flags.intersects(lines) {
                continue;
            }
            let marks = cell.zerowidth().unwrap_or_default();
            let wide = flags.contains(Flags::WIDE_CHAR);
            let style = Style {
                color,
                flags: flags & (Flags::BOLD_ITALIC | lines),
            };
            let c = if blank { ' ' } else { cell.c };
            let alone = wide || !marks.is_empty();
            match runs.last_mut() {
                Some(run)
                    if !alone
                        && !run.alone
                        && run.row == row
                        && run.column + run.width == column
                        && run.style == style =>
                {
                    run.text.push(c);
                    run.width += 1;
                }
                _ => runs.push(Run {
                    row,
                    column,
                    width: 1 + wide as usize,
                    text: std::iter::once(c).chain(marks.iter().copied()).collect(),
                    style,
                    alone,
                }),
            }
        }
        if let Some((row, start, end, color)) = back {
            quads.push(fill(self.block(row, start, end - start), color));
        }
        let wide = term.grid()[cursor.point].flags.contains(Flags::WIDE_CHAR);
        drop(term);

        let mut lines: Vec<_> = runs.into_iter().map(|run| self.line(run, window)).collect();
        if let Some(row) = row_of(cursor.point)
            && row < usize::from(shell.screen.lines)
        {
            let column = cursor.point.column.0;
            let bounds = self.block(row, column, 1 + wide as usize);
            if composed.is_empty() {
                quads.extend(self.cursor(cursor.shape, bounds, focused));
            } else {
                // Over the cells: drawn last.
                let style = Style {
                    color: self.palette.text,
                    flags: Flags::UNDERLINE,
                };
                let run = Run {
                    row,
                    column,
                    width: composed.chars().count(),
                    text: composed.replace('\n', " "),
                    style,
                    alone: true,
                };
                let (at, line) = self.line(run, window);
                let covered = (line.width() / self.cell.width).ceil() as usize;
                let covered = self.block(row, column, covered);
                lines.retain(|(p, _)| !covered.contains(p));
                quads.push(fill(covered, self.palette.background));
                lines.push((at, line));
            }
        }
        Frame {
            quads,
            lines,
            height: self.cell.height,
        }
    }

    fn cursor(&self, shape: CursorShape, at: Bounds<Pixels>, focused: bool) -> Option<PaintQuad> {
        let color = self.palette.cursor;
        let line = px(2.);
        Some(match shape {
            CursorShape::Hidden => return None,
            _ if !focused => outline(at, color, BorderStyle::Solid),
            CursorShape::HollowBlock => outline(at, color, BorderStyle::Solid),
            CursorShape::Block => fill(at, color),
            CursorShape::Beam => fill(Bounds::new(at.origin, size(line, at.size.height)), color),
            CursorShape::Underline => {
                let origin = at.origin + point(px(0.), at.size.height - line);
                fill(Bounds::new(origin, size(at.size.width, line)), color)
            }
        })
    }

    fn line(&self, run: Run, window: &Window) -> (Point<Pixels>, ShapedLine) {
        let Style { color, flags } = run.style;
        let mut face = self.face.clone();
        if flags.contains(Flags::BOLD) {
            face = face.bold();
        }
        if flags.contains(Flags::ITALIC) {
            face = face.italic();
        }
        let style = TextRun {
            len: run.text.len(),
            font: face,
            color,
            background_color: None,
            underline: flags
                .intersects(Flags::ALL_UNDERLINES)
                .then(|| UnderlineStyle {
                    thickness: px(1.),
                    color: Some(color),
                    wavy: flags.contains(Flags::UNDERCURL),
                }),
            strikethrough: flags
                .contains(Flags::STRIKEOUT)
                .then(|| StrikethroughStyle {
                    thickness: px(1.),
                    color: Some(color),
                }),
        };
        // Each character in its cell, also from another font.
        let width = (!run.alone).then_some(self.cell.width);
        let text = SharedString::from(run.text);
        let line = window
            .text_system()
            .shape_line(text, self.size, &[style], width);
        (self.at(run.row, run.column), line)
    }
}
