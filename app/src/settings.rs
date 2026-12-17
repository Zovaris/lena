//! User settings, read once at startup from `$XDG_CONFIG_HOME/terminal/config` (or
//! `~/.config/terminal/config`): one `key = value` per line; lines starting with `#` are comments.
//!
//! - `ssh-tint = #3a3034` tints the window while the active tab is on SSH; `off` keeps the
//!   normal background.
//! - `ligatures = off` draws `->`, `!=` and the like as separate characters; on by default.

use std::path::PathBuf;

use crate::theme::{Rgb, SSH_TINT};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settings {
    /// Background while the active tab is on SSH; `None` keeps the normal one.
    pub ssh_tint: Option<Rgb>,
    /// Whether the grid draws ligatures.
    pub ligatures: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            ssh_tint: Some(SSH_TINT),
            ligatures: true,
        }
    }
}

impl Settings {
    /// The user's settings, or the defaults when there is no config file.
    pub fn load() -> Self {
        let Some(path) = path() else {
            return Self::default();
        };
        match std::fs::read_to_string(&path) {
            Ok(text) => Self::parse(&text, |line, msg| {
                eprintln!("terminal: {}:{line}: {msg}", path.display());
            }),
            Err(_) => Self::default(),
        }
    }

    /// Settings from config `text`; `warn` gets the line number and reason of each line it skips.
    pub fn parse(text: &str, mut warn: impl FnMut(usize, &str)) -> Self {
        let mut settings = Self::default();
        for (n, line) in text.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                warn(n + 1, "expected `key = value`");
                continue;
            };
            match (key.trim(), value.trim()) {
                ("ssh-tint", "off" | "none" | "false") => settings.ssh_tint = None,
                ("ssh-tint", value) => match hex(value) {
                    Some(c) => settings.ssh_tint = Some(c),
                    None => warn(n + 1, "ssh-tint takes a #rrggbb color or `off`"),
                },
                ("ligatures", value) => match flag(value) {
                    Some(on) => settings.ligatures = on,
                    None => warn(n + 1, "ligatures takes `on` or `off`"),
                },
                (key, _) => warn(n + 1, &format!("unknown setting `{key}`")),
            }
        }
        settings
    }
}

fn path() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
    Some(base.join("terminal").join("config"))
}

fn flag(value: &str) -> Option<bool> {
    match value {
        "on" | "true" | "yes" => Some(true),
        "off" | "false" | "no" | "none" => Some(false),
        _ => None,
    }
}

fn hex(value: &str) -> Option<Rgb> {
    let digits = value.strip_prefix('#')?;
    if digits.len() != 6 || !digits.is_ascii() {
        return None;
    }
    let byte = |i: usize| u8::from_str_radix(&digits[i..i + 2], 16).ok();
    Some([byte(0)?, byte(2)?, byte(4)?])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(text: &str) -> (Settings, Vec<usize>) {
        let mut warned = Vec::new();
        let settings = Settings::parse(text, |line, _| warned.push(line));
        (settings, warned)
    }

    #[test]
    fn the_ssh_tint_takes_a_color_or_off() {
        assert_eq!(parse("ssh-tint = #102030").0.ssh_tint, Some([0x10, 0x20, 0x30]));
        assert_eq!(parse("# plain\nssh-tint = off").0.ssh_tint, None);
        assert_eq!(parse("").0, Settings::default());
    }

    #[test]
    fn ligatures_turn_off() {
        assert!(parse("").0.ligatures);
        assert!(!parse("ligatures = off").0.ligatures);
        let (settings, warned) = parse("ligatures = maybe");
        assert!(settings.ligatures);
        assert_eq!(warned, vec![1]);
    }

    #[test]
    fn bad_lines_are_skipped_with_a_warning() {
        let (settings, warned) = parse("# comment\nssh-tint = red\nfont = x\nnonsense\n");
        assert_eq!(settings, Settings::default());
        assert_eq!(warned, vec![2, 3, 4]);
    }
}
