//! Rune key events to the plain key input the terminal thread encodes.

use ghostty_vt::key::{Key as Vk, Mods as VMods};
use rune::{Key, KeyEvent};

use crate::vt::KeyInput;

/// The key to send for `ev`, or `None` for keys the terminal leaves to the app (⌘ shortcuts).
pub fn input(ev: &KeyEvent) -> Option<KeyInput> {
    let mut mods = VMods::empty();
    mods.set(VMods::SHIFT, ev.mods.shift);
    mods.set(VMods::CTRL, ev.mods.ctrl);
    mods.set(VMods::ALT, ev.mods.alt);
    let named = |key| {
        Some(KeyInput {
            key,
            text: None,
            unshifted: '\0',
            mods,
        })
    };
    match &ev.key {
        Key::Text(t) => {
            let mut chars = t.chars();
            let (Some(c), None) = (chars.next(), chars.next()) else {
                return Some(KeyInput {
                    key: Vk::Unidentified,
                    text: Some(t.clone()),
                    unshifted: '\0',
                    mods,
                });
            };
            let (key, unshifted) = physical(c);
            Some(KeyInput {
                key,
                text: Some(t.clone()),
                unshifted,
                mods,
            })
        }
        Key::Command(_) if !ev.mods.ctrl => None,
        Key::Command(c) => {
            let (key, unshifted) = physical(*c);
            Some(KeyInput {
                key,
                text: Some(c.to_string()),
                unshifted,
                mods,
            })
        }
        Key::Enter => named(Vk::Enter),
        Key::Backspace => named(Vk::Backspace),
        Key::Delete => named(Vk::Delete),
        Key::Left => named(Vk::ArrowLeft),
        Key::Right => named(Vk::ArrowRight),
        Key::Up => named(Vk::ArrowUp),
        Key::Down => named(Vk::ArrowDown),
        Key::Home => named(Vk::Home),
        Key::End => named(Vk::End),
        Key::PageUp => named(Vk::PageUp),
        Key::PageDown => named(Vk::PageDown),
        Key::Insert => named(Vk::Insert),
        Key::Escape => named(Vk::Escape),
        Key::Tab => named(Vk::Tab),
        Key::Function(n @ 1..=24) => named(Vk::try_from(Vk::F1 as i32 + i32::from(*n) - 1).ok()?),
        _ => None,
    }
}

/// The US-layout key that types `c`, and the character it types without Shift.
fn physical(c: char) -> (Vk, char) {
    const SHIFTED: &str = ")!@#$%^&*(";
    let lower = c.to_ascii_lowercase();
    let base = match c {
        '~' => '`',
        '_' => '-',
        '+' => '=',
        '{' => '[',
        '}' => ']',
        '|' => '\\',
        ':' => ';',
        '"' => '\'',
        '<' => ',',
        '>' => '.',
        '?' => '/',
        _ => SHIFTED.find(c).map_or(lower, |d| char::from(b'0' + d as u8)),
    };
    let key = match base {
        'a'..='z' => Vk::try_from(Vk::A as i32 + (base as i32 - 'a' as i32)).unwrap_or(Vk::Unidentified),
        '0'..='9' => Vk::try_from(Vk::Digit0 as i32 + (base as i32 - '0' as i32)).unwrap_or(Vk::Unidentified),
        ' ' => Vk::Space,
        '`' => Vk::Backquote,
        '-' => Vk::Minus,
        '=' => Vk::Equal,
        '[' => Vk::BracketLeft,
        ']' => Vk::BracketRight,
        '\\' => Vk::Backslash,
        ';' => Vk::Semicolon,
        '\'' => Vk::Quote,
        ',' => Vk::Comma,
        '.' => Vk::Period,
        '/' => Vk::Slash,
        _ => return (Vk::Unidentified, c),
    };
    (key, base)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shifted_characters_map_to_their_us_key() {
        assert_eq!(physical('Q'), (Vk::Q, 'q'));
        assert_eq!(physical('!'), (Vk::Digit1, '1'));
        assert_eq!(physical(':'), (Vk::Semicolon, ';'));
        assert_eq!(physical('é'), (Vk::Unidentified, 'é'));
    }
}
