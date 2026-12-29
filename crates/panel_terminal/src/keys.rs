//! What a key sends to the shell, as xterm does. Text is not here: it comes
//! through the input handler, with dead keys, `AltGr` and input methods.

use alacritty_terminal::term::TermMode;
use gpui_kit::Keystroke;

/// `None`: not a key for the shell, or one that types text.
pub fn bytes(key: &Keystroke, mode: TermMode) -> Option<String> {
    let mods = key.modifiers;
    if mods.platform || mods.function {
        return None;
    }
    let modifiers = 1 + mods.shift as u8 + 2 * mods.alt as u8 + 4 * mods.control as u8;
    let plain = modifiers == 1;
    // Arrows and the like: a letter, or a number and `~`.
    let letter = |c: char| {
        Some(match plain {
            true if mode.contains(TermMode::APP_CURSOR) => format!("\x1bO{c}"),
            true => format!("\x1b[{c}"),
            false => format!("\x1b[1;{modifiers}{c}"),
        })
    };
    let number = |n: u8| {
        Some(match plain {
            true => format!("\x1b[{n}~"),
            false => format!("\x1b[{n};{modifiers}~"),
        })
    };
    let function = |c: char| {
        Some(match plain {
            true => format!("\x1bO{c}"),
            false => format!("\x1b[1;{modifiers}{c}"),
        })
    };
    let alt = if mods.alt { "\x1b" } else { "" };
    // The kitty keyboard protocol, for programs that ask for it: tells apart
    // keys that are the same byte otherwise, such as `Shift+Enter`.
    let kitty = mode.contains(TermMode::DISAMBIGUATE_ESC_CODES);
    let coded = |code: u32| {
        Some(match plain {
            true => format!("\x1b[{code}u"),
            false => format!("\x1b[{code};{modifiers}u"),
        })
    };
    match key.key.as_str() {
        "enter" if kitty && !plain => return coded(13),
        "tab" if kitty && !plain => return coded(9),
        "backspace" if kitty && !plain => return coded(127),
        "escape" if kitty => return coded(27),
        "space" if kitty && (mods.control || mods.alt) => return coded(32),
        // Else it could be an answer about the cursor's place.
        "f3" if kitty => return number(13),
        "enter" => return Some(format!("{alt}\r")),
        "tab" if mods.shift => return Some("\x1b[Z".into()),
        "tab" => return Some(format!("{alt}\t")),
        "escape" => return Some(format!("{alt}\x1b")),
        "backspace" if mods.control => return Some(format!("{alt}\x08")),
        "backspace" => return Some(format!("{alt}\x7f")),
        "space" if mods.control => return Some(format!("{alt}\0")),
        "space" if mods.alt => return Some("\x1b ".into()),
        "up" => return letter('A'),
        "down" => return letter('B'),
        "right" => return letter('C'),
        "left" => return letter('D'),
        "home" => return letter('H'),
        "end" => return letter('F'),
        "insert" => return number(2),
        "delete" => return number(3),
        "pageup" => return number(5),
        "pagedown" => return number(6),
        "f1" => return function('P'),
        "f2" => return function('Q'),
        "f3" => return function('R'),
        "f4" => return function('S'),
        "f5" => return number(15),
        "f6" => return number(17),
        "f7" => return number(18),
        "f8" => return number(19),
        "f9" => return number(20),
        "f10" => return number(21),
        "f11" => return number(23),
        "f12" => return number(24),
        _ => {}
    }
    let mut chars = key.key.chars();
    let (Some(c), None) = (chars.next(), chars.next()) else {
        return None;
    };
    // `AltGr` on Windows is `Ctrl+Alt`; `Option` types characters on macOS.
    let types = key.key_char.as_ref().is_some_and(|t| !t.is_empty());
    if types && mods.alt && (mods.control || cfg!(target_os = "macos")) {
        return None;
    }
    if kitty && (mods.control || mods.alt) {
        return coded(c.to_lowercase().next().unwrap_or(c).into());
    }
    if mods.control {
        let code = match c.to_ascii_lowercase() {
            c @ ('a'..='z' | '[' | '\\' | ']' | '^' | '_') => c as u8 & 0x1f,
            '@' | '2' => 0,
            '/' | '-' => 0x1f,
            _ => return None,
        };
        return Some(format!("{alt}{}", code as char));
    }
    if mods.alt {
        let text = match &key.key_char {
            Some(text) if types => text.clone(),
            _ if mods.shift => c.to_uppercase().to_string(),
            _ => c.to_string(),
        };
        return Some(format!("\x1b{text}"));
    }
    None
}

/// Text pasted: `\n` as `Enter`; marked as pasted if the program asks for
/// it, so that a shell doesn't run it at once.
pub fn pasted(text: &str, mode: TermMode) -> String {
    match mode.contains(TermMode::BRACKETED_PASTE) {
        // No control character in it: an escape could end the marked part,
        // and a `^C` too, by stopping the program. The rest would be typed,
        // and run.
        true => {
            let safe = |c: &char| !c.is_control() || matches!(c, '\n' | '\r' | '\t');
            let text: String = text.chars().filter(safe).collect();
            format!("\x1b[200~{text}\x1b[201~")
        }
        false => text.replace("\r\n", "\r").replace('\n', "\r"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_as_xterm() {
        let sent = |key: &'static str, mode| bytes(&Keystroke::parse(key).unwrap(), mode);
        let none = TermMode::NONE;
        for (key, expected) in [
            ("enter", "\r"),
            ("ctrl-c", "\x03"),
            ("ctrl-r", "\x12"),
            ("ctrl-[", "\x1b"),
            ("ctrl-space", "\0"),
            ("ctrl-alt-e", "\x1b\x05"),
            ("alt-b", "\x1bb"),
            ("alt-backspace", "\x1b\x7f"),
            ("shift-tab", "\x1b[Z"),
            ("up", "\x1b[A"),
            ("ctrl-right", "\x1b[1;5C"),
            ("shift-end", "\x1b[1;2F"),
            ("delete", "\x1b[3~"),
            ("ctrl-delete", "\x1b[3;5~"),
            ("f1", "\x1bOP"),
            ("f12", "\x1b[24~"),
        ] {
            assert_eq!(sent(key, none).as_deref(), Some(expected), "{key}");
        }
        assert_eq!(sent("up", TermMode::APP_CURSOR).unwrap(), "\x1bOA");
        for text in ["a", "shift-a", "é", "space"] {
            assert_eq!(sent(text, none), None, "{text} is typed");
        }
    }

    #[test]
    fn keys_as_kitty() {
        let sent = |key: &'static str| {
            let mode = TermMode::DISAMBIGUATE_ESC_CODES;
            bytes(&Keystroke::parse(key).unwrap(), mode)
        };
        for (key, expected) in [
            ("enter", "\r"),
            ("shift-enter", "\x1b[13;2u"),
            ("ctrl-enter", "\x1b[13;5u"),
            ("tab", "\t"),
            ("shift-tab", "\x1b[9;2u"),
            ("backspace", "\x7f"),
            ("escape", "\x1b[27u"),
            ("ctrl-c", "\x1b[99;5u"),
            ("alt-b", "\x1b[98;3u"),
            ("ctrl-shift-a", "\x1b[97;6u"),
            ("up", "\x1b[A"),
        ] {
            assert_eq!(sent(key).as_deref(), Some(expected), "{key}");
        }
        assert_eq!(sent("shift-a"), None, "typed");
    }

    #[test]
    fn paste() {
        assert_eq!(pasted("a\r\nb\n", TermMode::NONE), "a\rb\r");
        let paste = "a\n\x1b[201~b\x03\x04\x1a\x7f\u{9b}\tc é";
        let marked = pasted(paste, TermMode::BRACKETED_PASTE);
        assert_eq!(marked, "\x1b[200~a\n[201~b\tc é\x1b[201~");
    }
}
