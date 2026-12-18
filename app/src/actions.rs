//! Everything the app does from the keyboard, as one table: each action with its title and its
//! shortcut. Key presses are matched against it and the command palette lists it, so a
//! shortcut and its palette entry never disagree. `keybind` lines in the config change the
//! shortcuts on top of it (see `keymap.rs`).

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
    /// Shows the listening ports in the system monitor.
    Ports,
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
    const fn primary(key: K) -> Self {
        Chord::primary_on(Platform::CURRENT, key)
    }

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
    /// Its stable snake_case name, as `keybind` lines in the config name it.
    pub id: &'static str,
    pub title: &'static str,
    /// Its default shortcut; [`crate::keymap::chord`] gives the one in effect.
    pub chord: Option<Chord>,
}

const fn entry(action: Action, id: &'static str, title: &'static str, chord: Chord) -> Entry {
    Entry {
        action,
        id,
        title,
        chord: Some(chord),
    }
}

/// An action only the palette runs, unless the config binds it.
const fn unbound(action: Action, id: &'static str, title: &'static str) -> Entry {
    Entry {
        action,
        id,
        title,
        chord: None,
    }
}

use Action as A;
use K::{Backspace, Char, Down, End, Enter, Home, Left, PageDown, PageUp, Right, Up};

/// Every action, in the order the palette lists them with an empty query.
pub const ACTIONS: &[Entry] = &[
    entry(
        A::Palette,
        "command_palette",
        "Command palette",
        Chord::primary(Char('p')).shift(),
    ),
    entry(A::Projects, "open_project", "Open project", Chord::primary(Char('p'))),
    entry(A::NewTab, "new_tab", "New tab", Chord::primary(Char('t'))),
    entry(
        A::NewGroup,
        "new_tab_in_new_group",
        "New tab in new group",
        Chord::primary(Char('t')).shift(),
    ),
    unbound(A::MoveToGroup, "move_tab_to_group", "Move tab to group…"),
    unbound(A::RenameGroup, "rename_group", "Rename group"),
    unbound(A::CloseGroup, "close_group", "Close group"),
    entry(
        A::Connect,
        "connect_to_host",
        "Connect to host",
        Chord::primary(Char('h')).shift(),
    ),
    entry(A::ClosePane, "close_pane", "Close pane", Chord::primary(Char('w'))),
    entry(A::NextTab, "next_tab", "Next tab", Chord::primary(Char(']')).shift()),
    entry(
        A::PrevTab,
        "previous_tab",
        "Previous tab",
        Chord::primary(Char('[')).shift(),
    ),
    entry(
        A::MoveTab(-1),
        "move_tab_left",
        "Move tab left",
        Chord::shift_key(PageUp).ctrl(),
    ),
    entry(
        A::MoveTab(1),
        "move_tab_right",
        "Move tab right",
        Chord::shift_key(PageDown).ctrl(),
    ),
    entry(A::GoToTab(0), "go_to_tab_1", "Go to tab 1", Chord::primary(Char('1'))),
    entry(A::GoToTab(1), "go_to_tab_2", "Go to tab 2", Chord::primary(Char('2'))),
    entry(A::GoToTab(2), "go_to_tab_3", "Go to tab 3", Chord::primary(Char('3'))),
    entry(A::GoToTab(3), "go_to_tab_4", "Go to tab 4", Chord::primary(Char('4'))),
    entry(A::GoToTab(4), "go_to_tab_5", "Go to tab 5", Chord::primary(Char('5'))),
    entry(A::GoToTab(5), "go_to_tab_6", "Go to tab 6", Chord::primary(Char('6'))),
    entry(A::GoToTab(6), "go_to_tab_7", "Go to tab 7", Chord::primary(Char('7'))),
    entry(A::GoToTab(7), "go_to_tab_8", "Go to tab 8", Chord::primary(Char('8'))),
    entry(
        A::LastTab,
        "go_to_last_tab",
        "Go to last tab",
        Chord::primary(Char('9')),
    ),
    entry(
        A::Split(Split::Right),
        "split_right",
        "Split right",
        Chord::primary(Char('d')),
    ),
    entry(
        A::Split(Split::Down),
        "split_down",
        "Split down",
        Chord::primary(Char('d')).shift(),
    ),
    entry(A::Drawer, "toggle_drawer", "Toggle drawer", Chord::primary(Char('j'))),
    entry(A::Zoom, "zoom_pane", "Zoom pane", Chord::primary(Enter).shift()),
    unbound(A::RotatePanes, "rotate_panes", "Rotate panes"),
    entry(
        A::Focus(Dir::Left),
        "focus_pane_left",
        "Focus pane left",
        Chord::primary(Left).alt(),
    ),
    entry(
        A::Focus(Dir::Right),
        "focus_pane_right",
        "Focus pane right",
        Chord::primary(Right).alt(),
    ),
    entry(
        A::Focus(Dir::Up),
        "focus_pane_above",
        "Focus pane above",
        Chord::primary(Up).alt(),
    ),
    entry(
        A::Focus(Dir::Down),
        "focus_pane_below",
        "Focus pane below",
        Chord::primary(Down).alt(),
    ),
    entry(
        A::Resize(Dir::Left),
        "move_divider_left",
        "Move divider left",
        Chord::primary(Left).ctrl(),
    ),
    entry(
        A::Resize(Dir::Right),
        "move_divider_right",
        "Move divider right",
        Chord::primary(Right).ctrl(),
    ),
    entry(
        A::Resize(Dir::Up),
        "move_divider_up",
        "Move divider up",
        Chord::primary(Up).ctrl(),
    ),
    entry(
        A::Resize(Dir::Down),
        "move_divider_down",
        "Move divider down",
        Chord::primary(Down).ctrl(),
    ),
    entry(
        A::Tool(Tool::GitView),
        "toggle_git_view",
        "Toggle git view",
        Chord::primary(Char('l')).shift(),
    ),
    unbound(A::Tool(Tool::Git), "open_lazygit", "Open lazygit"),
    unbound(A::Tool(Tool::Diff), "review_diff", "Review diff"),
    unbound(A::Tool(Tool::PullRequests), "pull_requests", "Pull requests"),
    entry(
        A::Tool(Tool::Docker),
        "toggle_docker_panel",
        "Toggle docker panel",
        Chord::primary(Char('o')).shift(),
    ),
    unbound(A::Tool(Tool::Lazydocker), "open_lazydocker", "Open lazydocker"),
    entry(
        A::Tool(Tool::System),
        "toggle_system_panel",
        "Toggle system panel",
        Chord::primary(Char('m')).shift(),
    ),
    unbound(A::Tool(Tool::Btop), "open_btop", "Open btop"),
    unbound(A::Ports, "ports", "Ports"),
    entry(
        A::ToggleSidebar,
        "toggle_sidebar",
        "Toggle sidebar",
        Chord::primary(Char('b')),
    ),
    entry(
        A::ContextPanel,
        "toggle_context_panel",
        "Toggle context panel",
        Chord::primary(Char('b')).shift(),
    ),
    entry(
        A::StatusBar,
        "toggle_status_bar",
        "Toggle status bar",
        Chord::primary(Char('j')).shift(),
    ),
    entry(
        A::FocusMode,
        "toggle_terminal_only",
        "Toggle terminal only",
        Chord::primary(Char('.')),
    ),
    entry(A::Settings, "settings", "Settings", Chord::primary(Char(','))),
    entry(
        A::Help,
        "help",
        "Keyboard shortcuts and help",
        Chord::primary(Char('/')),
    ),
    unbound(A::CheckUpdates, "check_for_updates", "Check for updates"),
    unbound(A::Sessions, "sessions", "Sessions"),
    unbound(A::DetachTab, "detach_tab", "Detach tab"),
    entry(A::Find, "find", "Find", Chord::primary(Char('f'))),
    entry(A::FindNext, "find_next", "Find next", Chord::primary(Char('g'))),
    entry(
        A::FindPrev,
        "find_previous",
        "Find previous",
        Chord::primary(Char('g')).shift(),
    ),
    entry(A::Copy, "copy", "Copy", Chord::primary(Char('c'))),
    entry(A::Paste, "paste", "Paste", Chord::primary(Char('v'))),
    entry(
        A::PastePassword,
        "paste_password",
        "Paste password",
        Chord::primary(Char('k')).shift(),
    ),
    entry(A::CopyMode, "copy_mode", "Copy mode", Chord::primary(Char('c')).shift()),
    entry(
        A::QuickSelect,
        "quick_select",
        "Quick select",
        Chord::primary(Char(' ')).shift(),
    ),
    entry(
        A::ScrollPage(-1),
        "scroll_page_up",
        "Scroll up a page",
        Chord::shift_key(PageUp),
    ),
    entry(
        A::ScrollPage(1),
        "scroll_page_down",
        "Scroll down a page",
        Chord::shift_key(PageDown),
    ),
    entry(
        A::ScrollToEdge(false),
        "scroll_to_top",
        "Scroll to top",
        Chord::primary(Home),
    ),
    entry(
        A::ScrollToEdge(true),
        "scroll_to_bottom",
        "Scroll to bottom",
        Chord::primary(End),
    ),
    entry(
        A::PrevPrompt,
        "scroll_to_previous_prompt",
        "Scroll to previous prompt",
        Chord::primary(Up),
    ),
    entry(
        A::NextPrompt,
        "scroll_to_next_prompt",
        "Scroll to next prompt",
        Chord::primary(Down),
    ),
    entry(
        A::CopyOutput,
        "copy_last_command_output",
        "Copy last command output",
        Chord::primary(Char('u')).shift(),
    ),
    entry(
        A::CopyCommand,
        "copy_last_command",
        "Copy last command",
        Chord::primary(Char('y')).shift(),
    ),
    entry(
        A::Rerun,
        "rerun_last_command",
        "Re-run last command",
        Chord::primary(Char('r')).shift(),
    ),
    entry(
        A::PrevFailed,
        "previous_failed_command",
        "Jump to previous failed command",
        Chord::primary(Up).shift(),
    ),
    entry(
        A::NextFailed,
        "next_failed_command",
        "Jump to next failed command",
        Chord::primary(Down).shift(),
    ),
    entry(
        A::Clear,
        "clear_screen",
        "Clear screen and scrollback",
        Chord::primary(Char('k')),
    ),
    entry(
        A::Send("\x01"),
        "line_start",
        "Go to start of line",
        Chord::primary(Left),
    ),
    entry(A::Send("\x05"), "line_end", "Go to end of line", Chord::primary(Right)),
    entry(
        A::Send("\x1b[1;2H"),
        "select_to_line_start",
        "Select to start of line",
        Chord::primary(Left).shift(),
    ),
    entry(
        A::Send("\x1b[1;2F"),
        "select_to_line_end",
        "Select to end of line",
        Chord::primary(Right).shift(),
    ),
    entry(A::Send("\x1bb"), "word_back", "Go back one word", Chord::opt(Left)),
    entry(
        A::Send("\x1bf"),
        "word_forward",
        "Go forward one word",
        Chord::opt(Right),
    ),
    entry(A::Send("\x15"), "delete_line", "Delete line", Chord::primary(Backspace)),
    entry(A::Send("\x1f"), "undo", "Undo", Chord::primary(Char('z'))),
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
        A::ClosePane
        | A::Split(_)
        | A::Focus(_)
        | A::Resize(_)
        | A::Zoom
        | A::RotatePanes
        | A::Drawer
        | A::Tool(_)
        | A::Ports => C::Panes,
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

/// The action a key press is the shortcut for, if any, with the config's bindings in effect.
pub fn of(ev: &KeyEvent) -> Option<Action> {
    crate::keymap::action(Chord::of(ev)?)
}

#[cfg(test)]
mod tests;
