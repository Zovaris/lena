//! The app's background services: work that runs beside the window rather than in a pane.
//! Each keeps its old crate-root path through a re-export in `main.rs`.

pub mod activity;
pub mod bundle;
pub mod frames;
pub mod notify;
pub mod pr;
pub mod probe;
pub mod process;
pub mod shell;
pub mod sound;
pub mod startup;
pub mod update;
