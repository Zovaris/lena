//! The groups the help overlay lists the actions in.

use super::Action;
use Action as A;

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

    /// Its name, in the user's language.
    pub fn title(self) -> &'static str {
        match self {
            Category::General => crate::t!("category.general"),
            Category::Tabs => crate::t!("category.tabs"),
            Category::Panes => crate::t!("category.panes"),
            Category::Window => crate::t!("category.window"),
            Category::Search => crate::t!("category.search"),
            Category::Clipboard => crate::t!("category.clipboard"),
            Category::Commands => crate::t!("category.commands"),
            Category::LineEditing => crate::t!("category.line-editing"),
        }
    }

    /// A stable slug for element keys, whatever the language: `general`, `line-editing`.
    pub fn key(self) -> &'static str {
        match self {
            Category::General => "general",
            Category::Tabs => "tabs",
            Category::Panes => "panes",
            Category::Window => "window",
            Category::Search => "search",
            Category::Clipboard => "clipboard",
            Category::Commands => "commands",
            Category::LineEditing => "line-editing",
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
        | A::SendToAgent
        | A::PrevFailed
        | A::NextFailed
        | A::Clear => C::Commands,
        A::Send(_) => C::LineEditing,
    }
}
