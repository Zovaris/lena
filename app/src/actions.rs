//! Everything the app does from the keyboard, as one table: each action with its title and its
//! shortcut. Key presses are matched against it and the command palette lists it, so a
//! shortcut and its palette entry never disagree.

use rune::{Key, KeyEvent};

use crate::panes::{Dir, Split, Tool};

/// Something the app does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    NewTab,
    /// Opens a tab in a new group, after the current one.
    NewGroup,
    /// Lists the groups to move the active tab to.
    MoveToGroup,
    RenameGroup,
    /// Closes every tab in the active tab's group.
    CloseGroup,
    /// Closes the focused pane, and the tab with its last one.
    ClosePane,
    NextTab,
    PrevTab,
    /// Switches to the tab at this index, or the last one when there are fewer.
    GoToTab(usize),
    LastTab,
    /// Moves the active tab one place left (negative) or right in the shown order.
    MoveTab(isize),
    ToggleSidebar,
    /// Shows or hides the context panel on the right.
    ContextPanel,
    /// Shows or hides the status bar.
    StatusBar,
    /// Hides the sidebar, title bar and status bar, leaving the terminal; again restores them.
    FocusMode,
    Settings,
    /// Opens the keyboard shortcuts and about overlay, or closes it.
    Help,
    /// Asks GitHub whether a newer release is out.
    CheckUpdates,
    /// Lists the detached shells in the session server, to open or end them.
    Sessions,
    /// Closes the tab but leaves its shells running in the session server.
    DetachTab,
    Find,
    FindNext,
    FindPrev,
    Copy,
    Paste,
    Split(Split),
    Focus(Dir),
    Resize(Dir),
    Zoom,
    /// Moves every pane of the tab one place along, the last one taking the first's spot.
    RotatePanes,
    Tool(Tool),
    Projects,
    Palette,
    /// Lists the hosts to open an `ssh` tab (or split) to.
    Connect,
    /// Lists the saved passwords to paste one into the focused pane.
    PastePassword,
    Drawer,
    CopyMode,
    QuickSelect,
    /// Scrolls through history by screens, up (negative) or down.
    ScrollPage(isize),
    /// Scrolls to the top of history (false) or back to the bottom (true).
    ScrollToEdge(bool),
    PrevPrompt,
    NextPrompt,
    /// Copies the output of the picked command block, or of the last command.
    CopyOutput,
    /// Copies the command line of the picked block, or of the last command.
    CopyCommand,
    /// Runs the picked block's command, or the last one, again.
    Rerun,
    PrevFailed,
    NextFailed,
    /// Clears the screen and the scrollback, and asks the shell to draw its prompt again.
    Clear,
    /// Sends these bytes to the program, as the line-editing shortcuts do.
    Send(&'static str),
}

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

impl Chord {
    const fn cmd(key: K) -> Self {
        Chord {
            key,
            cmd: true,
            shift: false,
            alt: false,
            ctrl: false,
        }
    }

    const fn opt(key: K) -> Self {
        Chord {
            key,
            cmd: false,
            shift: false,
            alt: true,
            ctrl: false,
        }
    }

    const fn shift_key(key: K) -> Self {
        Chord {
            key,
            cmd: false,
            shift: true,
            alt: false,
            ctrl: false,
        }
    }

    const fn shift(self) -> Self {
        Chord { shift: true, ..self }
    }

    const fn alt(self) -> Self {
        Chord { alt: true, ..self }
    }

    const fn ctrl(self) -> Self {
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

/// An action, what the palette calls it and its shortcut, if it has one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Entry {
    pub action: Action,
    pub title: &'static str,
    pub chord: Option<Chord>,
}

const fn entry(action: Action, title: &'static str, chord: Chord) -> Entry {
    Entry {
        action,
        title,
        chord: Some(chord),
    }
}

/// An action only the palette runs.
const fn unbound(action: Action, title: &'static str) -> Entry {
    Entry {
        action,
        title,
        chord: None,
    }
}

use Action as A;
use K::{Backspace, Char, Down, End, Enter, Home, Left, PageDown, PageUp, Right, Up};

/// Every action, in the order the palette lists them with an empty query.
pub const ACTIONS: &[Entry] = &[
    entry(A::Palette, "Command palette", Chord::cmd(Char('p')).shift()),
    entry(A::Projects, "Open project", Chord::cmd(Char('p'))),
    entry(A::NewTab, "New tab", Chord::cmd(Char('t'))),
    entry(A::NewGroup, "New tab in new group", Chord::cmd(Char('t')).shift()),
    unbound(A::MoveToGroup, "Move tab to group…"),
    unbound(A::RenameGroup, "Rename group"),
    unbound(A::CloseGroup, "Close group"),
    entry(A::Connect, "Connect to host", Chord::cmd(Char('h')).shift()),
    entry(A::ClosePane, "Close pane", Chord::cmd(Char('w'))),
    entry(A::NextTab, "Next tab", Chord::cmd(Char(']')).shift()),
    entry(A::PrevTab, "Previous tab", Chord::cmd(Char('[')).shift()),
    entry(A::MoveTab(-1), "Move tab left", Chord::shift_key(PageUp).ctrl()),
    entry(A::MoveTab(1), "Move tab right", Chord::shift_key(PageDown).ctrl()),
    entry(A::GoToTab(0), "Go to tab 1", Chord::cmd(Char('1'))),
    entry(A::GoToTab(1), "Go to tab 2", Chord::cmd(Char('2'))),
    entry(A::GoToTab(2), "Go to tab 3", Chord::cmd(Char('3'))),
    entry(A::GoToTab(3), "Go to tab 4", Chord::cmd(Char('4'))),
    entry(A::GoToTab(4), "Go to tab 5", Chord::cmd(Char('5'))),
    entry(A::GoToTab(5), "Go to tab 6", Chord::cmd(Char('6'))),
    entry(A::GoToTab(6), "Go to tab 7", Chord::cmd(Char('7'))),
    entry(A::GoToTab(7), "Go to tab 8", Chord::cmd(Char('8'))),
    entry(A::LastTab, "Go to last tab", Chord::cmd(Char('9'))),
    entry(A::Split(Split::Right), "Split right", Chord::cmd(Char('d'))),
    entry(A::Split(Split::Down), "Split down", Chord::cmd(Char('d')).shift()),
    entry(A::Drawer, "Toggle drawer", Chord::cmd(Char('j'))),
    entry(A::Zoom, "Zoom pane", Chord::cmd(Enter).shift()),
    unbound(A::RotatePanes, "Rotate panes"),
    entry(A::Focus(Dir::Left), "Focus pane left", Chord::cmd(Left).alt()),
    entry(A::Focus(Dir::Right), "Focus pane right", Chord::cmd(Right).alt()),
    entry(A::Focus(Dir::Up), "Focus pane above", Chord::cmd(Up).alt()),
    entry(A::Focus(Dir::Down), "Focus pane below", Chord::cmd(Down).alt()),
    entry(A::Resize(Dir::Left), "Move divider left", Chord::cmd(Left).ctrl()),
    entry(A::Resize(Dir::Right), "Move divider right", Chord::cmd(Right).ctrl()),
    entry(A::Resize(Dir::Up), "Move divider up", Chord::cmd(Up).ctrl()),
    entry(A::Resize(Dir::Down), "Move divider down", Chord::cmd(Down).ctrl()),
    entry(A::Tool(Tool::GitView), "Toggle git view", Chord::cmd(Char('l')).shift()),
    unbound(A::Tool(Tool::Git), "Open lazygit"),
    unbound(A::Tool(Tool::Diff), "Review diff"),
    unbound(A::Tool(Tool::PullRequests), "Pull requests"),
    entry(
        A::Tool(Tool::Docker),
        "Toggle docker panel",
        Chord::cmd(Char('o')).shift(),
    ),
    entry(
        A::Tool(Tool::System),
        "Toggle system panel",
        Chord::cmd(Char('m')).shift(),
    ),
    unbound(A::Tool(Tool::Btop), "Open btop"),
    entry(A::ToggleSidebar, "Toggle sidebar", Chord::cmd(Char('b'))),
    entry(A::ContextPanel, "Toggle context panel", Chord::cmd(Char('b')).shift()),
    entry(A::StatusBar, "Toggle status bar", Chord::cmd(Char('j')).shift()),
    entry(A::FocusMode, "Toggle terminal only", Chord::cmd(Char('.'))),
    entry(A::Settings, "Settings", Chord::cmd(Char(','))),
    entry(A::Help, "Keyboard shortcuts and help", Chord::cmd(Char('/'))),
    unbound(A::CheckUpdates, "Check for updates"),
    unbound(A::Sessions, "Sessions"),
    unbound(A::DetachTab, "Detach tab"),
    entry(A::Find, "Find", Chord::cmd(Char('f'))),
    entry(A::FindNext, "Find next", Chord::cmd(Char('g'))),
    entry(A::FindPrev, "Find previous", Chord::cmd(Char('g')).shift()),
    entry(A::Copy, "Copy", Chord::cmd(Char('c'))),
    entry(A::Paste, "Paste", Chord::cmd(Char('v'))),
    entry(A::PastePassword, "Paste password", Chord::cmd(Char('k')).shift()),
    entry(A::CopyMode, "Copy mode", Chord::cmd(Char('c')).shift()),
    entry(A::QuickSelect, "Quick select", Chord::cmd(Char(' ')).shift()),
    entry(A::ScrollPage(-1), "Scroll up a page", Chord::shift_key(PageUp)),
    entry(A::ScrollPage(1), "Scroll down a page", Chord::shift_key(PageDown)),
    entry(A::ScrollToEdge(false), "Scroll to top", Chord::cmd(Home)),
    entry(A::ScrollToEdge(true), "Scroll to bottom", Chord::cmd(End)),
    entry(A::PrevPrompt, "Scroll to previous prompt", Chord::cmd(Up)),
    entry(A::NextPrompt, "Scroll to next prompt", Chord::cmd(Down)),
    entry(A::CopyOutput, "Copy last command output", Chord::cmd(Char('u')).shift()),
    entry(A::CopyCommand, "Copy last command", Chord::cmd(Char('y')).shift()),
    entry(A::Rerun, "Re-run last command", Chord::cmd(Char('r')).shift()),
    entry(A::PrevFailed, "Jump to previous failed command", Chord::cmd(Up).shift()),
    entry(A::NextFailed, "Jump to next failed command", Chord::cmd(Down).shift()),
    entry(A::Clear, "Clear screen and scrollback", Chord::cmd(Char('k'))),
    entry(A::Send("\x01"), "Go to start of line", Chord::cmd(Left)),
    entry(A::Send("\x05"), "Go to end of line", Chord::cmd(Right)),
    entry(
        A::Send("\x1b[1;2H"),
        "Select to start of line",
        Chord::cmd(Left).shift(),
    ),
    entry(A::Send("\x1b[1;2F"), "Select to end of line", Chord::cmd(Right).shift()),
    entry(A::Send("\x1bb"), "Go back one word", Chord::opt(Left)),
    entry(A::Send("\x1bf"), "Go forward one word", Chord::opt(Right)),
    entry(A::Send("\x15"), "Delete line", Chord::cmd(Backspace)),
    entry(A::Send("\x1f"), "Undo", Chord::cmd(Char('z'))),
];

/// A group of actions, as the help overlay lists them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Category {
    General,
    Tabs,
    Panes,
    Window,
    Search,
    Clipboard,
    Commands,
    LineEditing,
}

impl Category {
    /// The groups in the order the help overlay shows them.
    pub const ALL: [Category; 8] = [
        Category::General,
        Category::Tabs,
        Category::Panes,
        Category::Window,
        Category::Search,
        Category::Clipboard,
        Category::Commands,
        Category::LineEditing,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Category::General => "General",
            Category::Tabs => "Tabs",
            Category::Panes => "Panes",
            Category::Window => "Window",
            Category::Search => "Search",
            Category::Clipboard => "Clipboard",
            Category::Commands => "Commands",
            Category::LineEditing => "Line editing",
        }
    }
}

/// The group `action` belongs to.
pub fn category(action: Action) -> Category {
    use Category as C;
    match action {
        A::Palette | A::Projects | A::Settings | A::Help | A::CheckUpdates => C::General,
        A::NewTab
        | A::MoveTab(_)
        | A::NewGroup
        | A::MoveToGroup
        | A::RenameGroup
        | A::CloseGroup
        | A::Connect
        | A::NextTab
        | A::PrevTab
        | A::GoToTab(_)
        | A::LastTab
        | A::Sessions
        | A::DetachTab => C::Tabs,
        A::ClosePane | A::Split(_) | A::Focus(_) | A::Resize(_) | A::Zoom | A::RotatePanes | A::Drawer | A::Tool(_) => {
            C::Panes
        }
        A::ToggleSidebar | A::ContextPanel | A::StatusBar | A::FocusMode => C::Window,
        A::Find | A::FindNext | A::FindPrev => C::Search,
        A::Copy | A::Paste | A::PastePassword | A::CopyMode | A::QuickSelect => C::Clipboard,
        A::ScrollPage(_)
        | A::ScrollToEdge(_)
        | A::PrevPrompt
        | A::NextPrompt
        | A::CopyOutput
        | A::CopyCommand
        | A::Rerun
        | A::PrevFailed
        | A::NextFailed
        | A::Clear => C::Commands,
        A::Send(_) => C::LineEditing,
    }
}

/// The action a key press is the shortcut for, if any.
pub fn of(ev: &KeyEvent) -> Option<Action> {
    let chord = Chord::of(ev)?;
    ACTIONS.iter().find(|e| e.chord == Some(chord)).map(|e| e.action)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::Mods;

    fn press(key: Key, cmd: bool, shift: bool, alt: bool, ctrl: bool) -> Option<Action> {
        of(&KeyEvent {
            key,
            mods: Mods {
                shift,
                cmd,
                alt,
                ctrl,
                logo: false,
            },
        })
    }

    fn cmd(key: Key) -> Option<Action> {
        press(key, true, false, false, false)
    }

    #[test]
    fn every_chord_is_bound_once() {
        for (i, a) in ACTIONS.iter().enumerate() {
            for b in &ACTIONS[i + 1..] {
                if let Some(chord) = a.chord {
                    assert_ne!(
                        Some(chord),
                        b.chord,
                        "{} and {} share {}",
                        a.title,
                        b.title,
                        chord.label()
                    );
                }
                assert_ne!(a.action, b.action, "{} is listed twice", a.title);
            }
        }
    }

    #[test]
    fn pane_shortcuts() {
        assert_eq!(cmd(Key::Command('d')), Some(A::Split(Split::Right)));
        assert_eq!(cmd(Key::Command('D')), Some(A::Split(Split::Down)));
        assert_eq!(
            press(Key::Command('d'), true, true, false, false),
            Some(A::Split(Split::Down))
        );
        assert_eq!(press(Key::Left, true, false, true, false), Some(A::Focus(Dir::Left)));
        assert_eq!(press(Key::Up, true, false, false, true), Some(A::Resize(Dir::Up)));
        assert_eq!(press(Key::Enter, true, true, false, false), Some(A::Zoom));
        assert_eq!(cmd(Key::Command('L')), Some(A::Tool(Tool::GitView)));
        assert_eq!(cmd(Key::Command('O')), Some(A::Tool(Tool::Docker)));
        assert_eq!(cmd(Key::Command('M')), Some(A::Tool(Tool::System)));
        assert_eq!(cmd(Key::Command('G')), Some(A::FindPrev));
        assert_eq!(cmd(Key::Command('l')), None);
        assert_eq!(press(Key::Left, false, false, false, true), None);
    }

    #[test]
    fn tab_and_window_shortcuts() {
        assert_eq!(cmd(Key::Command('{')), Some(A::PrevTab));
        assert_eq!(press(Key::Command(']'), true, true, false, false), Some(A::NextTab));
        assert_eq!(press(Key::PageUp, false, true, false, true), Some(A::MoveTab(-1)));
        assert_eq!(press(Key::PageDown, false, true, false, true), Some(A::MoveTab(1)));
        assert_eq!(cmd(Key::Command('T')), Some(A::NewGroup));
        assert_eq!(cmd(Key::Command('o')), None, "⌘O stays free");
        assert_eq!(cmd(Key::Command('3')), Some(A::GoToTab(2)));
        assert_eq!(cmd(Key::Command('9')), Some(A::LastTab));
        assert_eq!(cmd(Key::Command('.')), Some(A::FocusMode));
        assert_eq!(cmd(Key::Command('B')), Some(A::ContextPanel));
        assert_eq!(cmd(Key::Command('J')), Some(A::StatusBar));
        assert_eq!(cmd(Key::Command('p')), Some(A::Projects));
        assert_eq!(cmd(Key::Command('P')), Some(A::Palette));
        assert_eq!(cmd(Key::Command('j')), Some(A::Drawer));
        assert_eq!(cmd(Key::Command('k')), Some(A::Clear));
        assert_eq!(cmd(Key::Command('C')), Some(A::CopyMode));
        assert_eq!(cmd(Key::Command('c')), Some(A::Copy));
        assert_eq!(cmd(Key::Up), Some(A::PrevPrompt));
        assert_eq!(cmd(Key::Command('/')), Some(A::Help));
        assert_eq!(cmd(Key::Down), Some(A::NextPrompt));
    }

    #[test]
    fn command_block_shortcuts() {
        assert_eq!(cmd(Key::Command('U')), Some(A::CopyOutput));
        assert_eq!(cmd(Key::Command('Y')), Some(A::CopyCommand));
        assert_eq!(cmd(Key::Command('H')), Some(A::Connect));
        assert_eq!(cmd(Key::Command('K')), Some(A::PastePassword));
        assert_eq!(cmd(Key::Command('R')), Some(A::Rerun));
        assert_eq!(press(Key::Up, true, true, false, false), Some(A::PrevFailed));
        assert_eq!(press(Key::Down, true, true, false, false), Some(A::NextFailed));
    }

    #[test]
    fn cmd_shift_space_arrives_either_way() {
        assert_eq!(
            press(Key::Text(" ".into()), true, true, false, false),
            Some(A::QuickSelect)
        );
        assert_eq!(press(Key::Command(' '), true, true, false, false), Some(A::QuickSelect));
        assert_eq!(press(Key::Text(" ".into()), false, true, false, false), None);
    }

    #[test]
    fn line_editing_sends_what_readline_and_zsh_expect() {
        let sent = |key, cmd, shift, alt| match press(key, cmd, shift, alt, false) {
            Some(A::Send(s)) => s,
            other => panic!("{other:?}"),
        };
        assert_eq!(sent(Key::Left, true, false, false), "\x01");
        assert_eq!(sent(Key::Right, true, false, false), "\x05");
        assert_eq!(sent(Key::Left, true, true, false), "\x1b[1;2H");
        assert_eq!(sent(Key::Right, true, true, false), "\x1b[1;2F");
        assert_eq!(sent(Key::Left, false, false, true), "\x1bb");
        assert_eq!(sent(Key::Right, false, false, true), "\x1bf");
        assert_eq!(sent(Key::Backspace, true, false, false), "\x15");
        assert_eq!(sent(Key::Command('z'), true, false, false), "\x1f");
        assert_eq!(
            press(Key::Left, false, false, false, false),
            None,
            "a plain arrow goes to the program"
        );
    }

    #[test]
    fn the_git_tools_are_in_the_palette_without_a_shortcut() {
        for (tool, title) in [
            (Tool::Git, "Open lazygit"),
            (Tool::Diff, "Review diff"),
            (Tool::PullRequests, "Pull requests"),
        ] {
            let e = ACTIONS.iter().find(|e| e.action == A::Tool(tool)).unwrap();
            assert_eq!((e.title, e.chord), (title, None));
        }
    }

    #[test]
    fn shift_page_keys_scroll_history() {
        assert_eq!(press(Key::PageUp, false, true, false, false), Some(A::ScrollPage(-1)));
        assert_eq!(press(Key::PageDown, false, true, false, false), Some(A::ScrollPage(1)));
        assert_eq!(press(Key::PageUp, false, false, false, false), None);
        assert_eq!(cmd(Key::Home), Some(A::ScrollToEdge(false)));
        assert_eq!(cmd(Key::End), Some(A::ScrollToEdge(true)));
        assert_eq!(
            press(Key::Home, false, false, false, false),
            None,
            "Home goes to the program"
        );
    }

    /// Shortcuts macOS terminals agree on (Terminal.app, iTerm2, Ghostty, WezTerm), kept so
    /// nobody has to relearn them.
    #[test]
    fn common_terminal_conventions_hold() {
        let common = [
            (Key::Command('t'), false, false, false, A::NewTab),
            (Key::Command('w'), false, false, false, A::ClosePane),
            (Key::Command(']'), true, false, false, A::NextTab),
            (Key::Command('['), true, false, false, A::PrevTab),
            (Key::Command('1'), false, false, false, A::GoToTab(0)),
            (Key::Command('9'), false, false, false, A::LastTab),
            (Key::Command('d'), false, false, false, A::Split(Split::Right)),
            (Key::Command('d'), true, false, false, A::Split(Split::Down)),
            (Key::Left, false, true, false, A::Focus(Dir::Left)),
            (Key::Down, false, true, false, A::Focus(Dir::Down)),
            (Key::Up, false, false, true, A::Resize(Dir::Up)),
            (Key::Enter, true, false, false, A::Zoom),
            (Key::Command('f'), false, false, false, A::Find),
            (Key::Command('g'), false, false, false, A::FindNext),
            (Key::Command('g'), true, false, false, A::FindPrev),
            (Key::Command('c'), false, false, false, A::Copy),
            (Key::Command('v'), false, false, false, A::Paste),
            (Key::Command('k'), false, false, false, A::Clear),
            (Key::Command('p'), true, false, false, A::Palette),
            (Key::Up, false, false, false, A::PrevPrompt),
            (Key::Down, false, false, false, A::NextPrompt),
            (Key::Home, false, false, false, A::ScrollToEdge(false)),
            (Key::End, false, false, false, A::ScrollToEdge(true)),
            (Key::Left, false, false, false, A::Send("\x01")),
            (Key::Right, false, false, false, A::Send("\x05")),
            (Key::Backspace, false, false, false, A::Send("\x15")),
        ];
        for (key, shift, alt, ctrl, action) in common {
            let label = format!("{key:?} shift={shift} alt={alt} ctrl={ctrl}");
            assert_eq!(press(key, true, shift, alt, ctrl), Some(action), "⌘ {label}");
        }
        assert_eq!(press(Key::PageUp, false, true, false, false), Some(A::ScrollPage(-1)));
        assert_eq!(press(Key::Left, false, false, true, false), Some(A::Send("\x1bb")));
        assert_eq!(press(Key::Right, false, false, true, false), Some(A::Send("\x1bf")));
    }

    #[test]
    fn font_size_shortcuts_stay_free() {
        for c in ['+', '=', '-', '0'] {
            assert_eq!(cmd(Key::Command(c)), None, "⌘{c}");
        }
    }

    #[test]
    fn labels_read_as_macos_menus_write_them() {
        let label = |a| ACTIONS.iter().find(|e| e.action == a).unwrap().chord.unwrap().label();
        assert_eq!(label(A::Palette), "⇧⌘P");
        assert_eq!(label(A::QuickSelect), "⇧⌘Space");
        assert_eq!(label(A::Send("\x1bb")), "⌥←");
        assert_eq!(label(A::Resize(Dir::Up)), "⌃⌘↑");
        assert_eq!(label(A::Zoom), "⇧⌘↩");
        assert_eq!(label(A::Send("\x15")), "⌘⌫");
    }
}
