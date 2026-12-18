//! Split panes inside a tab: each pane is one terminal (a shell or a tool panel running a TUI)
//! on its own PTY and terminal thread, and the layout is a binary tree of side-by-side and
//! top/bottom splits over them.

mod layout;
mod pane;
pub mod rows;
mod tool;
mod tree;
mod types;
mod view;

pub use layout::Layout;
pub use pane::{Pane, PaneKind};
pub use tool::Tool;
pub use tree::cells;
use tree::{Node, find_pair};
pub use types::*;

#[cfg(test)]
mod tests;
