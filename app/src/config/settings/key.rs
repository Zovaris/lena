//! The names of the settings in the config file, each listed once, so a misspelt key is a
//! compile error rather than a setting that silently never saves.

use super::Item;

macro_rules! keys {
    ($($variant:ident => $name:literal,)*) => {
        /// A setting's key in the config file (`key = value`).
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum Key {
            $($variant,)*
            /// `status-<name>`: one part of the status bar.
            Status(Item),
        }

        impl Key {
            /// Every key but the status bar's parts, which [`Key::all`] adds.
            const PLAIN: &[Key] = &[$(Key::$variant,)*];

            /// The key as the config file spells it.
            pub fn as_str(self) -> &'static str {
                match self {
                    $(Key::$variant => $name,)*
                    Key::Status(item) => item.key(),
                }
            }
        }
    };
}

keys! {
    Layout => "layout",
    ContextPanel => "context-panel",
    Theme => "theme",
    Appearance => "appearance",
    Language => "language",
    Font => "font",
    FontFamily => "font-family",
    FontSize => "font-size",
    Ligatures => "ligatures",
    StatusBar => "status-bar",
    GroupTabs => "group-tabs",
    PaneCaptions => "pane-captions",
    HideWindowButtons => "hide-window-buttons",
    TranslucentChrome => "translucent-chrome",
    Opacity => "opacity",
    Blur => "blur",
    ShowIp => "show-ip",
    SystemLayout => "system-layout",
    SshTint => "ssh-tint",
    Scrollback => "scrollback",
    ShellIntegration => "shell-integration",
    PersistSessions => "persist-sessions",
    IssueUrl => "issue-url",
    UpdateCheck => "update-check",
    Notifications => "notifications",
    Sounds => "sounds",
    LongCommand => "long-command",
    Keybind => "keybind",
}

impl Key {
    /// Every key, the status bar's parts last.
    pub fn all() -> impl Iterator<Item = Key> {
        Key::PLAIN.iter().copied().chain(Item::ALL.into_iter().map(Key::Status))
    }

    /// The key the config file spells `name`, if any.
    pub fn from_str(name: &str) -> Option<Key> {
        Key::all().find(|k| k.as_str() == name)
    }
}
