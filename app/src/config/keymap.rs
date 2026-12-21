//! The shortcuts in effect: the defaults from [`ACTIONS`] with the config's `keybind` lines on
//! top. A line binds a chord to an action by its id (`keybind = cmd+shift+e = split_right`) or
//! frees it (`keybind = cmd+k = none`). A binding replaces the action's default chord, and a
//! chord the user binds is taken from whatever had it, so the user's binding always wins; each
//! such takeover is reported. See `docs/keybindings.md`.

use std::sync::RwLock;

use crate::actions::{ACTIONS, Action, Chord, Entry, K, Platform};

/// One `keybind` line: a chord, and the action it runs or `None` to unbind it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Keybind {
    pub chord: Chord,
    pub action: Option<Action>,
}

/// Ids an action had in an earlier release, each with the one it has now, so a config written
/// for that release keeps its shortcuts.
const RENAMED: &[(&str, &str)] = &[("open_project", "recent_projects")];

/// The action `id` names, by its id or one it had before.
fn action_named(id: &str) -> Option<Action> {
    let id = RENAMED.iter().find(|(old, _)| *old == id).map_or(id, |(_, now)| now);
    ACTIONS.iter().find(|e| e.id == id).map(|e| e.action)
}

/// The value of a `keybind` line, `<chord> = <action id | none>`.
pub fn parse_line(value: &str) -> Result<Keybind, String> {
    let (chord, action) = value
        .rsplit_once('=')
        .ok_or("keybind takes `<chord> = <action>`, such as `cmd+shift+e = split_right`")?;
    let chord = parse_chord(chord.trim(), Platform::CURRENT)?;
    let action = match action.trim() {
        "none" | "unbind" => None,
        id => Some(action_named(id).ok_or_else(|| format!("unknown action `{id}`; see docs/keybindings.md"))?),
    };
    Ok(Keybind { chord, action })
}

/// A chord written as modifiers and a key joined by `+`: `cmd+shift+p`, `ctrl+alt+left`,
/// `primary+t`. `primary` is Cmd on macOS and Ctrl+Shift elsewhere.
pub fn parse_chord(text: &str, platform: Platform) -> Result<Chord, String> {
    let text = text.to_ascii_lowercase();
    // The last part is the key; `+` itself is written `plus`, and a trailing `+` (`cmd++`) also
    // means the plus key.
    let (mods, key) = match text.strip_suffix("++") {
        Some(rest) => (rest, "+"),
        None => text.rsplit_once('+').unwrap_or(("", text.as_str())),
    };
    let key = match key.trim() {
        "" => return Err(format!("`{text}` has no key")),
        "left" => K::Left,
        "right" => K::Right,
        "up" => K::Up,
        "down" => K::Down,
        "enter" | "return" => K::Enter,
        "backspace" => K::Backspace,
        "home" => K::Home,
        "end" => K::End,
        "pageup" | "page_up" => K::PageUp,
        "pagedown" | "page_down" => K::PageDown,
        "space" => K::Char(' '),
        "plus" => K::Char('+'),
        k => {
            let mut chars = k.chars();
            match (chars.next(), chars.next()) {
                (Some(c), None) if !c.is_control() => K::Char(c),
                _ => return Err(format!("unknown key `{k}`")),
            }
        }
    };
    let mut chord = Chord {
        key,
        cmd: false,
        shift: false,
        alt: false,
        ctrl: false,
    };
    for m in mods.split('+').map(str::trim).filter(|m| !m.is_empty()) {
        match m {
            "cmd" | "command" | "super" => chord.cmd = true,
            "shift" => chord.shift = true,
            "alt" | "opt" | "option" => chord.alt = true,
            "ctrl" | "control" => chord.ctrl = true,
            "primary" => {
                let p = Chord::primary_on(platform, key);
                chord.cmd |= p.cmd;
                chord.shift |= p.shift;
                chord.ctrl |= p.ctrl;
            }
            m => return Err(format!("unknown modifier `{m}`")),
        }
    }
    Ok(chord)
}

/// A chord the user took from the action that had it by default.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Conflict {
    pub chord: Chord,
    /// The action that had it.
    pub was: Action,
    /// The action it runs now, or `None` when the line unbound it.
    pub now: Option<Action>,
}

impl Conflict {
    /// What the toast and the log say.
    pub fn message(&self) -> String {
        let title = |a: Action| ACTIONS.iter().find(|e| e.action == a).map_or("?", |e| e.name());
        match self.now {
            Some(now) => crate::t!(
                "keybind.conflict.rebound",
                chord = self.chord.label(),
                was = title(self.was),
                now = title(now)
            ),
            None => crate::t!(
                "keybind.conflict.unbound",
                chord = self.chord.label(),
                was = title(self.was)
            ),
        }
    }
}

/// The chords in effect, each with its action, in table order with the user's bindings last.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Keymap {
    bindings: Vec<(Chord, Action)>,
}

impl Keymap {
    /// The defaults with `binds` applied in order, and the default chords the user took over
    /// for another action. A `none` line for a default chord is not a conflict: it says so.
    pub fn new(binds: &[Keybind]) -> (Self, Vec<Conflict>) {
        let mut bindings: Vec<(Chord, Action)> = crate::actions::default_chords().collect();
        let default_of = crate::actions::default_action;
        let mut rebound: Vec<Action> = Vec::new();
        let mut conflicts = Vec::new();
        for b in binds {
            if let Some(action) = b.action
                && !rebound.contains(&action)
            {
                rebound.push(action);
                // The user's chord replaces the default one.
                bindings.retain(|(c, a)| *a != action || default_of(*c) != Some(action));
            }
            if let Some(i) = bindings.iter().position(|(c, _)| *c == b.chord) {
                let (_, was) = bindings.remove(i);
                if b.action != Some(was) && b.action.is_some() {
                    conflicts.push(Conflict {
                        chord: b.chord,
                        was,
                        now: b.action,
                    });
                }
            }
            if let Some(action) = b.action {
                bindings.push((b.chord, action));
            }
        }
        (Keymap { bindings }, conflicts)
    }

    /// The action `chord` runs.
    pub fn action(&self, chord: Chord) -> Option<Action> {
        self.bindings.iter().rev().find(|(c, _)| *c == chord).map(|(_, a)| *a)
    }

    /// The chord that runs `action`, the first one when there are several.
    pub fn chord(&self, action: Action) -> Option<Chord> {
        self.bindings.iter().find(|(_, a)| *a == action).map(|(c, _)| *c)
    }
}

static CURRENT: RwLock<Option<Keymap>> = RwLock::new(None);

/// Puts the user's bindings in effect; the conflicts they caused, to report.
pub fn install(binds: &[Keybind]) -> Vec<Conflict> {
    let (map, conflicts) = Keymap::new(binds);
    if let Ok(mut current) = CURRENT.write() {
        *current = Some(map);
    }
    conflicts
}

/// The action `chord` runs with the bindings in effect.
pub fn action(chord: Chord) -> Option<Action> {
    match CURRENT.read().ok().as_deref() {
        Some(Some(map)) => map.action(chord),
        _ => crate::actions::default_action(chord),
    }
}

/// The chord that runs `entry`'s action with the bindings in effect.
pub fn chord(entry: &Entry) -> Option<Chord> {
    match CURRENT.read().ok().as_deref() {
        Some(Some(map)) => map.chord(entry.action),
        _ => entry.chord,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::panes::Split;

    fn bind(line: &str) -> Keybind {
        parse_line(line).unwrap()
    }

    fn chord(text: &str) -> Chord {
        parse_chord(text, Platform::Mac).unwrap()
    }

    #[test]
    fn chords_parse_as_written() {
        let c = chord("cmd+shift+p");
        assert_eq!(
            (c.key, c.cmd, c.shift, c.alt, c.ctrl),
            (K::Char('p'), true, true, false, false)
        );
        assert_eq!(chord("Ctrl+Alt+Left").label(), "⌃⌥←");
        assert_eq!(chord("cmd+space").label(), "⌘Space");
        assert_eq!(chord("cmd++").key, K::Char('+'));
        assert_eq!(chord("cmd+plus").key, K::Char('+'));
        assert_eq!(chord("cmd+=").key, K::Char('='));
        assert!(parse_chord("hyper+x", Platform::Mac).is_err());
        assert!(parse_chord("cmd+f13", Platform::Mac).is_err());
        assert!(parse_chord("cmd+", Platform::Mac).is_err());
    }

    #[test]
    fn primary_is_cmd_on_macos_and_ctrl_shift_elsewhere() {
        assert_eq!(parse_chord("primary+t", Platform::Mac).unwrap().label(), "⌘T");
        assert_eq!(parse_chord("primary+t", Platform::Other).unwrap().label(), "⌃⇧T");
    }

    #[test]
    fn lines_name_an_action_or_none() {
        assert_eq!(bind("cmd+e = split_right").action, Some(Action::Split(Split::Right)));
        assert_eq!(bind("cmd+= = new_tab").chord.key, K::Char('='));
        assert_eq!(bind("cmd+k = none").action, None);
        assert!(parse_line("cmd+e = make_coffee").is_err());
        assert!(parse_line("cmd+e").is_err());
    }

    #[test]
    fn an_old_id_binds_the_action_under_its_new_one() {
        assert_eq!(bind("cmd+e = open_project"), bind("cmd+e = recent_projects"));
        for (old, now) in RENAMED {
            assert!(ACTIONS.iter().any(|e| e.id == *now), "{old} leads to no action");
            assert!(ACTIONS.iter().all(|e| e.id != *old), "{old} is an action's id again");
        }
    }

    #[test]
    fn an_old_and_a_new_id_together_bind_both_chords() {
        let projects = Some(Action::RecentProjects);
        let (map, conflicts) = Keymap::new(&[bind("cmd+e = open_project"), bind("cmd+shift+e = recent_projects")]);
        assert!(conflicts.is_empty());
        assert_eq!(map.action(chord("cmd+e")), projects);
        assert_eq!(map.action(chord("cmd+shift+e")), projects);
        assert_eq!(map.action(chord("cmd+o")), None, "the defaults are replaced once");
        assert_eq!(map.action(chord("cmd+p")), None);

        let (map, conflicts) = Keymap::new(&[bind("cmd+e = open_project"), bind("cmd+e = recent_projects")]);
        assert!(conflicts.is_empty(), "one action under two names is no conflict");
        assert_eq!(map.action(chord("cmd+e")), projects);
    }

    #[test]
    fn a_binding_replaces_the_actions_default_chord() {
        let (map, conflicts) = Keymap::new(&[bind("cmd+e = split_right")]);
        assert!(conflicts.is_empty());
        assert_eq!(map.action(chord("cmd+e")), Some(Action::Split(Split::Right)));
        assert_eq!(map.action(chord("cmd+d")), None);
        assert_eq!(map.chord(Action::Split(Split::Right)), Some(chord("cmd+e")));
    }

    #[test]
    fn none_unbinds_without_a_conflict() {
        let (map, conflicts) = Keymap::new(&[bind("cmd+k = none")]);
        assert!(conflicts.is_empty());
        assert_eq!(map.action(chord("cmd+k")), None);
        assert_eq!(map.chord(Action::Clear), None);
    }

    #[test]
    fn the_user_binding_wins_a_conflict_and_it_is_reported() {
        let (map, conflicts) = Keymap::new(&[bind("cmd+d = new_tab")]);
        assert_eq!(map.action(chord("cmd+d")), Some(Action::NewTab));
        assert_eq!(map.action(chord("cmd+t")), None, "new_tab moved");
        assert_eq!(map.chord(Action::Split(Split::Right)), None);
        assert_eq!(
            conflicts,
            [Conflict {
                chord: chord("cmd+d"),
                was: Action::Split(Split::Right),
                now: Some(Action::NewTab)
            }]
        );
        assert_eq!(
            conflicts[0].message(),
            "⌘D was Split right; your keybind makes it New tab"
        );
    }

    #[test]
    fn two_lines_for_one_action_both_bind_it() {
        let (map, _) = Keymap::new(&[bind("cmd+e = split_right"), bind("cmd+shift+e = split_right")]);
        assert_eq!(map.action(chord("cmd+e")), Some(Action::Split(Split::Right)));
        assert_eq!(map.action(chord("cmd+shift+e")), Some(Action::Split(Split::Right)));
    }

    #[test]
    fn without_bindings_the_map_is_the_table() {
        let (map, conflicts) = Keymap::new(&[]);
        assert!(conflicts.is_empty());
        for e in ACTIONS {
            assert_eq!(map.chord(e.action), e.chord, "{}", e.title);
        }
    }

    #[test]
    fn the_docs_list_every_action_id() {
        let docs = include_str!("../../../docs/keybindings.md");
        for e in ACTIONS {
            assert!(
                docs.contains(&format!("| `{}` |", e.id)),
                "docs/keybindings.md lacks {}",
                e.id
            );
        }
    }

    #[test]
    fn every_action_id_is_snake_case_and_unique() {
        for (i, a) in ACTIONS.iter().enumerate() {
            assert!(
                !a.id.is_empty()
                    && a.id
                        .chars()
                        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_'),
                "{}",
                a.id
            );
            assert!(ACTIONS[i + 1..].iter().all(|b| b.id != a.id), "{} twice", a.id);
        }
    }
}
