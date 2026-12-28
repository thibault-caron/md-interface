//! What the mouse sends to a program that asks for it, as xterm does.

use alacritty_terminal::term::TermMode;
use gpui_kit::{Modifiers, MouseButton};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mouse {
    Press(MouseButton),
    Release(MouseButton),
    Move(Option<MouseButton>),
    WheelUp,
    WheelDown,
}

/// `at`: column and row on screen, from 0. `None`: not asked for.
pub fn bytes(mouse: Mouse, at: (usize, usize), mods: Modifiers, mode: TermMode) -> Option<Vec<u8>> {
    let asked = match mouse {
        Mouse::Move(None) => TermMode::MOUSE_MOTION,
        Mouse::Move(Some(_)) => TermMode::MOUSE_MOTION | TermMode::MOUSE_DRAG,
        _ => TermMode::MOUSE_MODE,
    };
    if !mode.intersects(asked) {
        return None;
    }
    let number = |button| match button {
        MouseButton::Left => Some(0),
        MouseButton::Middle => Some(1),
        MouseButton::Right => Some(2),
        MouseButton::Navigate(_) => None,
    };
    let sgr = mode.contains(TermMode::SGR_MOUSE);
    let release = matches!(mouse, Mouse::Release(_));
    let button: u8 = match mouse {
        Mouse::Press(button) => number(button)?,
        Mouse::Release(button) if sgr => number(button)?,
        // The older form doesn't say which.
        Mouse::Release(_) => 3,
        Mouse::Move(Some(button)) => 32 + number(button)?,
        Mouse::Move(None) => 32 + 3,
        Mouse::WheelUp => 64,
        Mouse::WheelDown => 65,
    };
    let button = button + 4 * mods.shift as u8 + 8 * mods.alt as u8 + 16 * mods.control as u8;
    let (column, row) = (at.0 + 1, at.1 + 1);
    if sgr {
        let end = if release { 'm' } else { 'M' };
        return Some(format!("\x1b[<{button};{column};{row}{end}").into_bytes());
    }
    // One byte each: no further than 223.
    let byte = |n: usize| u8::try_from(n + 32).ok();
    let place = [byte(column)?, byte(row)?];
    Some([b"\x1b[M", &[button + 32][..], &place].concat())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mouse_as_xterm() {
        let click = TermMode::MOUSE_REPORT_CLICK;
        let sgr = click | TermMode::SGR_MOUSE;
        let none = Modifiers::none();
        let left = MouseButton::Left;
        let sent = |mouse, mods, mode| bytes(mouse, (4, 9), mods, mode);
        assert_eq!(sent(Mouse::Press(left), none, TermMode::NONE), None);
        assert_eq!(
            sent(Mouse::Press(left), none, sgr).unwrap(),
            b"\x1b[<0;5;10M"
        );
        let release = Mouse::Release(MouseButton::Right);
        assert_eq!(sent(release, none, sgr).unwrap(), b"\x1b[<2;5;10m");
        assert_eq!(sent(release, none, click).unwrap(), b"\x1b[M#%*");
        let up = sent(Mouse::WheelUp, Modifiers::control(), sgr);
        assert_eq!(up.unwrap(), b"\x1b[<80;5;10M");
        assert_eq!(sent(Mouse::Move(Some(left)), none, sgr), None);
        let drag = sent(Mouse::Move(Some(left)), none, sgr | TermMode::MOUSE_DRAG);
        assert_eq!(drag.unwrap(), b"\x1b[<32;5;10M");
        assert_eq!(bytes(Mouse::Press(left), (300, 0), none, click), None);
    }
}
