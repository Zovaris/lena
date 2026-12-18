//! A shortcut: a key and its modifiers, matched against key presses and written as keycaps.

use rune::{Key, KeyEvent};

/// A key a shortcut is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum K {
    /// A character, lowercase; ' ' for Space.
    Char(char),
    Left,
    Right,
    Up,
    Down,
    Enter,
    Backspace,
    Home,
    End,
    PageUp,
    PageDown,
}

/// A key and the modifiers held with it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Chord {
    pub key: K,
    pub cmd: bool,
    pub shift: bool,
    pub alt: bool,
    pub ctrl: bool,
}

/// The platform a chord is for. Shortcuts are written with the primary modifier, which is
/// Cmd on macOS and Ctrl+Shift elsewhere (where Ctrl alone belongs to the shell).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Platform {
    Mac,
    Other,
}

impl Platform {
    /// The platform this build runs on.
    pub const CURRENT: Platform = if cfg!(target_os = "macos") {
        Platform::Mac
    } else {
        Platform::Other
    };
}

impl Chord {
    /// `key` with the primary modifier of `platform`.
    pub const fn primary_on(platform: Platform, key: K) -> Self {
        match platform {
            Platform::Mac => Chord::cmd(key),
            Platform::Other => Chord {
                key,
                cmd: false,
                shift: true,
                alt: false,
                ctrl: true,
            },
        }
    }

    /// `key` with the primary modifier of this build's platform.
    pub(super) const fn primary(key: K) -> Self {
        Chord::primary_on(Platform::CURRENT, key)
    }

    pub(super) const fn cmd(key: K) -> Self {
        Chord {
            key,
            cmd: true,
            shift: false,
            alt: false,
            ctrl: false,
        }
    }

    pub(super) const fn opt(key: K) -> Self {
        Chord {
            key,
            cmd: false,
            shift: false,
            alt: true,
            ctrl: false,
        }
    }

    pub(super) const fn shift_key(key: K) -> Self {
        Chord {
            key,
            cmd: false,
            shift: true,
            alt: false,
            ctrl: false,
        }
    }

    pub(super) const fn shift(self) -> Self {
        Chord { shift: true, ..self }
    }

    pub(super) const fn alt(self) -> Self {
        Chord { alt: true, ..self }
    }

    pub(super) const fn ctrl(self) -> Self {
        Chord { ctrl: true, ..self }
    }

    /// The chord a key event is, if it is one a shortcut can be on. Cmd with a shifted
    /// character arrives as the character (`{`, `D`) or as the key with Shift; both read as the
    /// key with Shift.
    pub fn of(ev: &KeyEvent) -> Option<Self> {
        let m = ev.mods;
        let mut shift = m.shift;
        let key = match &ev.key {
            Key::Command(c) => {
                let (base, shifted) = match c {
                    '{' => ('[', true),
                    '}' => (']', true),
                    c if c.is_ascii_uppercase() => (c.to_ascii_lowercase(), true),
                    c => (*c, false),
                };
                shift |= shifted;
                K::Char(base)
            }
            Key::Text(t) if m.cmd && t == " " => K::Char(' '),
            Key::Left => K::Left,
            Key::Right => K::Right,
            Key::Up => K::Up,
            Key::Down => K::Down,
            Key::Enter => K::Enter,
            Key::Backspace => K::Backspace,
            Key::Home => K::Home,
            Key::End => K::End,
            Key::PageUp => K::PageUp,
            Key::PageDown => K::PageDown,
            _ => return None,
        };
        Some(Chord {
            key,
            cmd: m.cmd,
            shift,
            alt: m.alt,
            ctrl: m.ctrl,
        })
    }

    /// The chord as macOS menus write it, such as `⌘⇧P` or `⌥←`.
    pub fn label(&self) -> String {
        let mut out = String::new();
        for (on, glyph) in [(self.ctrl, '⌃'), (self.alt, '⌥'), (self.shift, '⇧'), (self.cmd, '⌘')] {
            if on {
                out.push(glyph);
            }
        }
        match self.key {
            K::Char(' ') => out.push_str("Space"),
            K::Char(c) => out.push(c.to_ascii_uppercase()),
            K::Left => out.push('←'),
            K::Right => out.push('→'),
            K::Up => out.push('↑'),
            K::Down => out.push('↓'),
            K::Enter => out.push('↩'),
            K::Backspace => out.push('⌫'),
            K::Home => out.push('↖'),
            K::End => out.push('↘'),
            K::PageUp => out.push('⇞'),
            K::PageDown => out.push('⇟'),
        }
        out
    }
}
