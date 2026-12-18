//! The git view's UI-free side: the `git` and `gh` runs, the parsing of what they print, the
//! patches that stage single lines, and the worker thread that does all of it off the UI thread.

pub mod gh;
pub mod git;
pub mod worker;
