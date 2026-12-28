//! The terminal's colors: 16 of ours, for each theme, and the theme's own
//! text and background; a program can set others.

use alacritty_terminal::{
    term::color::Colors,
    vte::ansi::{Color, NamedColor, Rgb},
};
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::*;

/// Black, red, green, yellow, blue, magenta, cyan, white, then the same
/// bright. Readable on the theme's background.
const DARK: [u32; 16] = [
    0x3b4048, 0xe06c75, 0x98c379, 0xe5c07b, 0x61afef, 0xc678dd, 0x56b6c2, 0xc8ccd4, 0x737a87,
    0xf08a92, 0xb1d995, 0xf2d399, 0x84c3f7, 0xd896ea, 0x78cdd8, 0xffffff,
];
const LIGHT: [u32; 16] = [
    0x24292f, 0xb3261e, 0x1a7f37, 0x8a6100, 0x0958b3, 0x8033a8, 0x1b6f78, 0x6e7781, 0x57606a,
    0xc93c37, 0x2c8f46, 0x9a6d00, 0x1f6feb, 0x9a4cc2, 0x2a828c, 0x8c959f,
];

pub struct Palette {
    dark: bool,
    pub text: Hsla,
    pub background: Hsla,
    pub cursor: Hsla,
    pub selection: Hsla,
}

impl Palette {
    pub fn new(cx: &App) -> Self {
        let theme = cx.theme();
        Self {
            dark: theme.is_dark(),
            text: theme.foreground,
            background: theme.background,
            cursor: theme.caret,
            selection: theme.selection,
        }
    }

    /// `set`: the colors the program changed.
    pub fn color(&self, color: Color, set: &Colors) -> Hsla {
        match color {
            Color::Spec(rgb) => hsla_of(rgb),
            Color::Indexed(ix) => self.index(ix.into(), set),
            Color::Named(name) => self.index(name as usize, set),
        }
    }

    /// By number, as programs ask for them.
    pub fn index(&self, ix: usize, set: &Colors) -> Hsla {
        const DIM_FIRST: usize = NamedColor::DimBlack as usize;
        const DIM_LAST: usize = NamedColor::DimWhite as usize;
        if ix < alacritty_terminal::term::color::COUNT
            && let Some(rgb) = set[ix]
        {
            return hsla_of(rgb);
        }
        let ours = match self.dark {
            true => &DARK,
            false => &LIGHT,
        };
        match ix {
            0..16 => rgb(ours[ix]).into(),
            // A cube of 6 levels of each, then grays.
            16..232 => {
                let level = |n: usize| match n % 6 {
                    0 => 0,
                    n => (55 + 40 * n) as u8,
                };
                let ix = ix - 16;
                hsla_of(Rgb {
                    r: level(ix / 36),
                    g: level(ix / 6),
                    b: level(ix),
                })
            }
            232..256 => {
                let gray = (8 + 10 * (ix - 232)) as u8;
                hsla_of(Rgb {
                    r: gray,
                    g: gray,
                    b: gray,
                })
            }
            DIM_FIRST..=DIM_LAST => dim(rgb(ours[ix - DIM_FIRST]).into()),
            _ if ix == NamedColor::Background as usize => self.background,
            _ if ix == NamedColor::Cursor as usize => self.cursor,
            _ if ix == NamedColor::DimForeground as usize => dim(self.text),
            _ => self.text,
        }
    }
}

pub fn dim(color: Hsla) -> Hsla {
    color.opacity(0.65)
}

fn hsla_of(color: Rgb) -> Hsla {
    let [r, g, b] = [color.r, color.g, color.b].map(u32::from);
    rgb(r << 16 | g << 8 | b).into()
}

pub fn rgb_of(color: Hsla) -> Rgb {
    let color = Rgba::from(color);
    let [r, g, b] = [color.r, color.g, color.b].map(|c| (c * 255.).round() as u8);
    Rgb { r, g, b }
}
