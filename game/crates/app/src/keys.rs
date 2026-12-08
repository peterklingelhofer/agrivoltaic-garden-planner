//! The keyboard's keys as the rules' `Key`, both rows of digits alike. What a key does, and the
//! screen it changes, are the rules' (`rules::screen`)

use bevy::prelude::KeyCode;
use rules::screen::Key;

/// The rules' key for a key on the keyboard, a digit from the top row or the numeric keypad, and
/// `None` for one the game doesn't read
pub fn key_of(code: KeyCode) -> Option<Key> {
    Some(match code {
        KeyCode::Digit1 | KeyCode::Numpad1 => Key::Digit(1),
        KeyCode::Digit2 | KeyCode::Numpad2 => Key::Digit(2),
        KeyCode::Digit3 | KeyCode::Numpad3 => Key::Digit(3),
        KeyCode::Digit4 | KeyCode::Numpad4 => Key::Digit(4),
        KeyCode::Digit5 | KeyCode::Numpad5 => Key::Digit(5),
        KeyCode::Digit6 | KeyCode::Numpad6 => Key::Digit(6),
        KeyCode::Digit7 | KeyCode::Numpad7 => Key::Digit(7),
        KeyCode::Digit8 | KeyCode::Numpad8 => Key::Digit(8),
        KeyCode::Digit9 | KeyCode::Numpad9 => Key::Digit(9),
        KeyCode::KeyP => Key::P,
        KeyCode::KeyW => Key::W,
        KeyCode::KeyH => Key::H,
        KeyCode::KeyD => Key::D,
        KeyCode::KeyI => Key::I,
        KeyCode::KeyB => Key::B,
        KeyCode::KeyG => Key::G,
        KeyCode::KeyN => Key::N,
        KeyCode::Space => Key::Space,
        KeyCode::Enter => Key::Enter,
        KeyCode::Escape => Key::Escape,
        KeyCode::ArrowLeft => Key::Left,
        KeyCode::ArrowRight => Key::Right,
        KeyCode::ArrowUp => Key::Up,
        KeyCode::ArrowDown => Key::Down,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_keypads_digits_read_as_the_top_rows_and_other_keys_as_none() {
        assert_eq!(key_of(KeyCode::Digit4), Some(Key::Digit(4)));
        assert_eq!(key_of(KeyCode::Numpad2), key_of(KeyCode::Digit2));
        assert_eq!(key_of(KeyCode::Numpad9), Some(Key::Digit(9)));
        assert_eq!(key_of(KeyCode::ArrowLeft), Some(Key::Left));
        assert_eq!(key_of(KeyCode::KeyD), Some(Key::D));
        assert_eq!(key_of(KeyCode::KeyI), Some(Key::I));
        assert_eq!(key_of(KeyCode::KeyB), Some(Key::B));
        assert_eq!(key_of(KeyCode::ArrowUp), Some(Key::Up));
        assert_eq!(key_of(KeyCode::ArrowDown), Some(Key::Down));
        for code in [
            KeyCode::Digit0,
            KeyCode::Numpad0,
            KeyCode::KeyX,
            KeyCode::Tab,
        ] {
            assert_eq!(key_of(code), None, "{code:?}");
        }
    }
}
