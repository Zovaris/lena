//! What the chrome and the pickers ask the app for. They emit intents through [`Intents`]
//! instead of calling the app's dispatch or changing its state, and the app decides how each is
//! carried out.

use rune::Tx;

use crate::actions::Action;
use crate::chrome::settings_view::Section;
use crate::groups::GroupId;
use crate::panes::PaneId;
use crate::picker::{Picker, Response};
use crate::settings::{Item, Layout, Notify};
use crate::theme::{Appearance, Theme};

/// A setting the settings page turns on or off.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Switch {
    PaneCaptions,
    GroupTabs,
    TranslucentChrome,
    /// The blur behind a translucent window.
    Blur,
    /// The once-a-day check for a newer release.
    UpdateCheck,
    /// The sounds that come with notifications.
    Sounds,
    HideWindowButtons,
    Ligatures,
    SshTint,
    ShowIp,
    ShellIntegration,
    /// A part of the status bar.
    Item(Item),
}

/// A request from the chrome that no shortcut stands for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Intent {
    /// Makes the tab at this index the active one.
    SelectTab(usize),
    /// Closes the tab at this index, and the window with the last one.
    CloseTab(usize),
    /// Makes a tab active and focuses one of its panes.
    FocusPane(usize, PaneId),
    /// Focuses a pane of the active tab and zooms it, or unzooms it.
    ZoomPane(PaneId),
    /// Lists a tab's panes under it in the sidebar (true) or folds them (false).
    ShowPanes(usize, bool),
    /// Collapses or expands a group.
    ToggleGroup(GroupId),
    /// Closes a group, asking first when one of its tabs is busy.
    CloseGroup(GroupId),
    StartRename(GroupId),
    /// Ends a rename, keeping the new name.
    FinishRename,
    /// Moves a tab into a group, before the tab at this index or at the group's end.
    MoveTab {
        tab: usize,
        to: GroupId,
        before: Option<usize>,
    },
    /// Shows a page of the settings.
    SettingsSection(Section),
    SetLayout(Layout),
    SetTheme(Theme),
    /// Light, dark or the system's palette of the theme.
    SetAppearance(Appearance),
    /// The chrome's language.
    SetLanguage(crate::i18n::Language),
    /// The terminal's font family.
    SetFont(String),
    /// Return in the font search: the first font found, if something was typed and matches.
    PickFoundFont,
    /// Where notifications go.
    SetNotify(Notify),
    /// How many seconds a command must run for its end to notify.
    SetLongCommand(u16),
    /// Changes the font size by this many points.
    StepFontSize(i8),
    /// Sets the window's opacity, in percent from 50 to 100.
    SetOpacity(u8),
    /// Changes the window's opacity by this many percent.
    StepOpacity(i8),
    Flip(Switch),
    /// Saves the host being typed in the settings.
    SaveHost,
    /// Drops the host being typed.
    CancelHost,
    /// Closes the settings and opens a tab running this `ssh` command line.
    Connect(Vec<String>),
    /// Loads a saved host into the form.
    EditHost(String),
    RemoveHost(String),
    /// Shows or hides, on the hosts page, the hosts and devices that cannot be connected to.
    ShowAllHosts,
    /// Pins the host with this name to the top of the hosts page and the Connect sheet, or unpins it.
    TogglePin(String),
    /// Saves the password being typed to the Keychain.
    SavePassword,
    /// Removes a saved password from the Keychain.
    ForgetPassword(String),
    /// Install the newer release and restart: only ever on a click.
    InstallUpdate,
    /// Restart into the installed update, ending `seen`, which the button showed; anything else
    /// that runs by then is asked about first, at the button keyed `from`.
    RestartUpdate {
        seen: Vec<crate::update::Work>,
        from: &'static str,
    },
    /// Hide the update banner until the next newer release, or fold it once the update is ready.
    UpdateLater,
    /// Show the newer release's notes, in Settings ▸ General.
    ReleaseNotes,
}

/// The app as the interface sees it.
pub trait Intents: 'static {
    /// Runs `action` as its shortcut would; false when it did not apply.
    fn act(&mut self, action: Action, tx: &mut Tx) -> bool;
    /// Does what the chrome asks for.
    fn ask(&mut self, intent: Intent, tx: &mut Tx);
    /// The open picker, if any.
    fn picker(&mut self) -> Option<&mut Picker>;
    /// Closes the open picker.
    fn close_picker(&mut self);
    /// Does what a picker's response asks: close it, open what was picked, and so on.
    fn respond(&mut self, response: Response, tx: &mut Tx);
}
