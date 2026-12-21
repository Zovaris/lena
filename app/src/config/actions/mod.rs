//! Everything the app does from the keyboard, as one table: each action with its title and its
//! shortcut. Key presses are matched against it and the command palette lists it, so a
//! shortcut and its palette entry never disagree. `keybind` lines in the config change the
//! shortcuts on top of it (see `keymap.rs`).

use rune::KeyEvent;

use crate::panes::{Dir, Split, Tool};

mod category;
mod chord;

pub use category::{Category, category};
pub use chord::{Chord, K, Platform};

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
    /// The hub's Projects page: recent folders to open in a new tab or a split.
    RecentProjects,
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
    /// Pastes the picked block, or the last command, with its output into an agent's pane.
    SendToAgent,
    PrevFailed,
    NextFailed,
    /// Clears the screen and the scrollback, and asks the shell to draw its prompt again.
    Clear,
    /// Sends these bytes to the program, as the line-editing shortcuts do.
    Send(&'static str),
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

impl Entry {
    /// What the palette and the hub call it, in the user's language ([`Self::title`]
    /// is the English one).
    pub fn name(&self) -> &'static str {
        match self.id {
            "command_palette" => crate::t!("action.command_palette"),
            "recent_projects" => crate::t!("action.recent_projects"),
            "new_tab" => crate::t!("action.new_tab"),
            "new_tab_in_new_group" => crate::t!("action.new_tab_in_new_group"),
            "move_tab_to_group" => crate::t!("action.move_tab_to_group"),
            "rename_group" => crate::t!("action.rename_group"),
            "close_group" => crate::t!("action.close_group"),
            "connect_to_host" => crate::t!("action.connect_to_host"),
            "close_pane" => crate::t!("action.close_pane"),
            "next_tab" => crate::t!("action.next_tab"),
            "previous_tab" => crate::t!("action.previous_tab"),
            "move_tab_left" => crate::t!("action.move_tab_left"),
            "move_tab_right" => crate::t!("action.move_tab_right"),
            "go_to_tab_1" => crate::t!("action.go_to_tab_1"),
            "go_to_tab_2" => crate::t!("action.go_to_tab_2"),
            "go_to_tab_3" => crate::t!("action.go_to_tab_3"),
            "go_to_tab_4" => crate::t!("action.go_to_tab_4"),
            "go_to_tab_5" => crate::t!("action.go_to_tab_5"),
            "go_to_tab_6" => crate::t!("action.go_to_tab_6"),
            "go_to_tab_7" => crate::t!("action.go_to_tab_7"),
            "go_to_tab_8" => crate::t!("action.go_to_tab_8"),
            "go_to_last_tab" => crate::t!("action.go_to_last_tab"),
            "split_right" => crate::t!("action.split_right"),
            "split_down" => crate::t!("action.split_down"),
            "toggle_drawer" => crate::t!("action.toggle_drawer"),
            "zoom_pane" => crate::t!("action.zoom_pane"),
            "rotate_panes" => crate::t!("action.rotate_panes"),
            "focus_pane_left" => crate::t!("action.focus_pane_left"),
            "focus_pane_right" => crate::t!("action.focus_pane_right"),
            "focus_pane_above" => crate::t!("action.focus_pane_above"),
            "focus_pane_below" => crate::t!("action.focus_pane_below"),
            "move_divider_left" => crate::t!("action.move_divider_left"),
            "move_divider_right" => crate::t!("action.move_divider_right"),
            "move_divider_up" => crate::t!("action.move_divider_up"),
            "move_divider_down" => crate::t!("action.move_divider_down"),
            "toggle_git_view" => crate::t!("action.toggle_git_view"),
            "open_lazygit" => crate::t!("action.open_lazygit"),
            "review_diff" => crate::t!("action.review_diff"),
            "pull_requests" => crate::t!("action.pull_requests"),
            "toggle_docker_panel" => crate::t!("action.toggle_docker_panel"),
            "open_lazydocker" => crate::t!("action.open_lazydocker"),
            "toggle_system_panel" => crate::t!("action.toggle_system_panel"),
            "open_btop" => crate::t!("action.open_btop"),
            "ports" => crate::t!("action.ports"),
            "toggle_sidebar" => crate::t!("action.toggle_sidebar"),
            "toggle_context_panel" => crate::t!("action.toggle_context_panel"),
            "toggle_status_bar" => crate::t!("action.toggle_status_bar"),
            "toggle_terminal_only" => crate::t!("action.toggle_terminal_only"),
            "settings" => crate::t!("action.settings"),
            "help" => crate::t!("action.help"),
            "check_for_updates" => crate::t!("action.check_for_updates"),
            "sessions" => crate::t!("action.sessions"),
            "detach_tab" => crate::t!("action.detach_tab"),
            "find" => crate::t!("action.find"),
            "find_next" => crate::t!("action.find_next"),
            "find_previous" => crate::t!("action.find_previous"),
            "copy" => crate::t!("action.copy"),
            "paste" => crate::t!("action.paste"),
            "paste_password" => crate::t!("action.paste_password"),
            "copy_mode" => crate::t!("action.copy_mode"),
            "quick_select" => crate::t!("action.quick_select"),
            "scroll_page_up" => crate::t!("action.scroll_page_up"),
            "scroll_page_down" => crate::t!("action.scroll_page_down"),
            "scroll_to_top" => crate::t!("action.scroll_to_top"),
            "scroll_to_bottom" => crate::t!("action.scroll_to_bottom"),
            "scroll_to_previous_prompt" => crate::t!("action.scroll_to_previous_prompt"),
            "scroll_to_next_prompt" => crate::t!("action.scroll_to_next_prompt"),
            "copy_last_command_output" => crate::t!("action.copy_last_command_output"),
            "copy_last_command" => crate::t!("action.copy_last_command"),
            "rerun_last_command" => crate::t!("action.rerun_last_command"),
            "send_to_agent" => crate::t!("action.send_to_agent"),
            "previous_failed_command" => crate::t!("action.previous_failed_command"),
            "next_failed_command" => crate::t!("action.next_failed_command"),
            "clear_screen" => crate::t!("action.clear_screen"),
            "line_start" => crate::t!("action.line_start"),
            "line_end" => crate::t!("action.line_end"),
            "select_to_line_start" => crate::t!("action.select_to_line_start"),
            "select_to_line_end" => crate::t!("action.select_to_line_end"),
            "word_back" => crate::t!("action.word_back"),
            "word_forward" => crate::t!("action.word_forward"),
            "delete_line" => crate::t!("action.delete_line"),
            "undo" => crate::t!("action.undo"),
            _ => self.title,
        }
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
    entry(
        A::RecentProjects,
        "recent_projects",
        "Recent projects",
        Chord::primary(Char('o')),
    ),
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
        A::SendToAgent,
        "send_to_agent",
        "Send to agent",
        Chord::primary(Enter).alt(),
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

/// The action a key press is the shortcut for, if any, with the config's bindings in effect.
/// Default chords beyond each action's own in [`ACTIONS`]: they run the action, while the palette
/// and the shortcut lists show its own chord. ⌘P opens the hub's Projects page, as ⌘O does.
pub const MORE_CHORDS: &[(Chord, Action)] = &[(Chord::primary(Char('p')), A::RecentProjects)];

/// Every default chord with its action: each action's own, then [`MORE_CHORDS`].
pub fn default_chords() -> impl Iterator<Item = (Chord, Action)> {
    ACTIONS
        .iter()
        .filter_map(|e| e.chord.map(|c| (c, e.action)))
        .chain(MORE_CHORDS.iter().copied())
}

/// The action `chord` runs by default.
pub fn default_action(chord: Chord) -> Option<Action> {
    default_chords().find(|(c, _)| *c == chord).map(|(_, a)| a)
}

pub fn of(ev: &KeyEvent) -> Option<Action> {
    crate::keymap::action(Chord::of(ev)?)
}

#[cfg(test)]
mod tests;
