//! Key presses to `KeyId`, for the layout check.
//!
//! Two sources, in order of trust:
//! - **Physical** (`from_physical`): winit's `KeyCode`, the position of the key whatever the OS keyboard
//!   layout is. Exact for the telltale keys: `IntlBackslash` (ISO, left of Z), `IntlRo` / `IntlYen` (JIS),
//!   `Enter`, the split space bar. Used whenever the window runs on the winit backend, which is every real run.
//! - **Text** (`from_text`): what Slint reports as the key's text. It depends on the OS keyboard layout and on
//!   Shift, and can't tell the numpad from the digit row, a left key from a right one, or `Backslash` from
//!   `IntlBackslash` on a US-layout OS (both type `\`). It maps only `<` and `>` to `IntlBackslash`. It is the
//!   fallback when no winit window exists (and what the off-screen tests drive).

use led_core::KeyId;
use slint::platform::Key;
use slint::winit_030::winit::keyboard::KeyCode;

/// Same names as the W3C `code` table, so most arms are `Name => Name`; `Super*` is `Meta*` there.
macro_rules! same_names {
    ($code:expr; $($name:ident),* $(,)?) => {
        match $code {
            $(KeyCode::$name => Some(KeyId::$name),)*
            KeyCode::SuperLeft => Some(KeyId::MetaLeft),
            KeyCode::SuperRight => Some(KeyId::MetaRight),
            _ => None,
        }
    };
}

pub fn from_physical(code: KeyCode) -> Option<KeyId> {
    same_names!(code;
        Escape, F1, F2, F3, F4, F5, F6, F7, F8, F9, F10, F11, F12, PrintScreen, ScrollLock, Pause,
        Backquote, Digit1, Digit2, Digit3, Digit4, Digit5, Digit6, Digit7, Digit8, Digit9, Digit0,
        Minus, Equal, Backspace, Insert, Home, PageUp, Tab,
        KeyQ, KeyW, KeyE, KeyR, KeyT, KeyY, KeyU, KeyI, KeyO, KeyP,
        BracketLeft, BracketRight, Backslash, Delete, End, PageDown, CapsLock,
        KeyA, KeyS, KeyD, KeyF, KeyG, KeyH, KeyJ, KeyK, KeyL, Semicolon, Quote, Enter,
        ShiftLeft, IntlBackslash, KeyZ, KeyX, KeyC, KeyV, KeyB, KeyN, KeyM, Comma, Period, Slash, ShiftRight,
        ArrowUp, ArrowLeft, ArrowDown, ArrowRight, ControlLeft, AltLeft, Space,
        AltRight, ContextMenu, ControlRight, Fn, NumLock,
        Numpad0, Numpad1, Numpad2, Numpad3, Numpad4, Numpad5, Numpad6, Numpad7, Numpad8, Numpad9,
        NumpadDivide, NumpadMultiply, NumpadSubtract, NumpadAdd, NumpadEnter, NumpadDecimal,
        IntlRo, IntlYen, Convert, NonConvert, KanaMode,
        MediaPlayPause, MediaStop, MediaTrackNext, MediaTrackPrevious,
        AudioVolumeMute, AudioVolumeUp, AudioVolumeDown,
    )
}

fn special(text: &str) -> Option<KeyId> {
    let one = |k: Key| text == String::from(char::from(k));
    let table = [
        (Key::UpArrow, KeyId::ArrowUp),
        (Key::DownArrow, KeyId::ArrowDown),
        (Key::LeftArrow, KeyId::ArrowLeft),
        (Key::RightArrow, KeyId::ArrowRight),
        (Key::Home, KeyId::Home),
        (Key::End, KeyId::End),
        (Key::PageUp, KeyId::PageUp),
        (Key::PageDown, KeyId::PageDown),
        (Key::Insert, KeyId::Insert),
        (Key::Delete, KeyId::Delete),
        (Key::Backspace, KeyId::Backspace),
        (Key::Tab, KeyId::Tab),
        (Key::Return, KeyId::Enter),
        (Key::Escape, KeyId::Escape),
        (Key::CapsLock, KeyId::CapsLock),
        (Key::Shift, KeyId::ShiftLeft),
        (Key::ShiftR, KeyId::ShiftRight),
        (Key::Control, KeyId::ControlLeft),
        (Key::ControlR, KeyId::ControlRight),
        (Key::Alt, KeyId::AltLeft),
        (Key::AltGr, KeyId::AltRight),
        (Key::Meta, KeyId::MetaLeft),
        (Key::MetaR, KeyId::MetaRight),
        (Key::F1, KeyId::F1),
        (Key::F2, KeyId::F2),
        (Key::F3, KeyId::F3),
        (Key::F4, KeyId::F4),
        (Key::F5, KeyId::F5),
        (Key::F6, KeyId::F6),
        (Key::F7, KeyId::F7),
        (Key::F8, KeyId::F8),
        (Key::F9, KeyId::F9),
        (Key::F10, KeyId::F10),
        (Key::F11, KeyId::F11),
        (Key::F12, KeyId::F12),
    ];
    table.into_iter().find(|&(k, _)| one(k)).map(|(_, id)| id)
}

/// The key a Slint key event's text stands for, or `None` when it can't be told (see the module notes).
pub fn from_text(text: &str) -> Option<KeyId> {
    if let Some(key) = special(text) {
        return Some(key);
    }
    let mut chars = text.chars();
    let (c, None) = (chars.next()?, chars.next()) else {
        return None;
    };
    use KeyId::*;
    const LETTERS: [KeyId; 26] = [
        KeyA, KeyB, KeyC, KeyD, KeyE, KeyF, KeyG, KeyH, KeyI, KeyJ, KeyK, KeyL, KeyM, KeyN, KeyO,
        KeyP, KeyQ, KeyR, KeyS, KeyT, KeyU, KeyV, KeyW, KeyX, KeyY, KeyZ,
    ];
    const DIGITS: [KeyId; 10] = [
        Digit0, Digit1, Digit2, Digit3, Digit4, Digit5, Digit6, Digit7, Digit8, Digit9,
    ];
    Some(match c {
        'a'..='z' => LETTERS[(c as u8 - b'a') as usize],
        'A'..='Z' => LETTERS[(c as u8 - b'A') as usize],
        '0'..='9' => DIGITS[(c as u8 - b'0') as usize],
        ' ' => Space,
        '\n' | '\r' => Enter,
        '\t' => Tab,
        '\u{8}' => Backspace,
        '\u{7f}' => Delete,
        '`' | '~' => Backquote,
        '-' | '_' => Minus,
        '=' | '+' => Equal,
        '[' | '{' => BracketLeft,
        ']' | '}' => BracketRight,
        '\\' | '|' => Backslash,
        ';' | ':' => Semicolon,
        '\'' | '"' => Quote,
        ',' => Comma,
        '.' => Period,
        '/' | '?' => Slash,
        '<' | '>' => IntlBackslash,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn physical_keys_keep_the_telltale_positions() {
        assert_eq!(
            from_physical(KeyCode::IntlBackslash),
            Some(KeyId::IntlBackslash)
        );
        assert_eq!(from_physical(KeyCode::Backslash), Some(KeyId::Backslash));
        assert_eq!(from_physical(KeyCode::IntlRo), Some(KeyId::IntlRo));
        assert_eq!(from_physical(KeyCode::IntlYen), Some(KeyId::IntlYen));
        assert_eq!(from_physical(KeyCode::Enter), Some(KeyId::Enter));
        assert_eq!(
            from_physical(KeyCode::NumpadEnter),
            Some(KeyId::NumpadEnter)
        );
        assert_eq!(from_physical(KeyCode::SuperLeft), Some(KeyId::MetaLeft));
        assert_eq!(from_physical(KeyCode::KeyA), Some(KeyId::KeyA));
        assert_eq!(
            from_physical(KeyCode::Lang1),
            None,
            "keys we don't model are not answers"
        );
    }

    #[test]
    fn text_covers_letters_either_case_and_digits() {
        assert_eq!(from_text("a"), Some(KeyId::KeyA));
        assert_eq!(from_text("Z"), Some(KeyId::KeyZ));
        assert_eq!(from_text("0"), Some(KeyId::Digit0));
        assert_eq!(from_text("7"), Some(KeyId::Digit7));
    }

    #[test]
    fn text_specials() {
        assert_eq!(from_text("\n"), Some(KeyId::Enter));
        assert_eq!(from_text(" "), Some(KeyId::Space));
        assert_eq!(
            from_text(&String::from(char::from(Key::LeftArrow))),
            Some(KeyId::ArrowLeft)
        );
        assert_eq!(
            from_text(&String::from(char::from(Key::F5))),
            Some(KeyId::F5)
        );
    }

    #[test]
    fn text_limits() {
        // `\` is the right-hand Backslash key, never IntlBackslash: on a US layout both type it.
        assert_eq!(from_text("\\"), Some(KeyId::Backslash));
        assert_eq!(from_text("<"), Some(KeyId::IntlBackslash));
        assert_eq!(from_text("é"), None);
        assert_eq!(from_text(""), None);
        assert_eq!(from_text("ab"), None);
    }
}
