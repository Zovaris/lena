//! The terminal thread. libghostty-vt handles are `!Send`, so the terminal, its key encoder and
//! the PTY writer live on one thread. It parses PTY output and hands the UI plain rows (text,
//! color spans, background fills), which are `Send`; the UI never parses.
//!
//! `types` is a leaf both this module and [`crate::mux`] build on; `crate::vt` re-exports the
//! public surface under its old paths.

mod cell;
mod deliver;
mod encode;
mod handle;
mod marks;
mod pty;
mod resize;
mod screen;
mod scroll;
mod search;
mod thread;
mod types;

pub use cell::{Cell, plain_row};
#[cfg(all(test, target_os = "macos"))]
pub(crate) use deliver::tests as deliver_tests;
pub use deliver::{Delivery, LONGEST, START, Sent};
pub use handle::Handle;
pub(crate) use handle::Parts;
pub use pty::{DEFAULT_SCALE, spawn, start_dir};
pub(crate) use types::ToVt;
pub use types::{
    Batch, BlockText, Find, Found, KeyInput, Mark, MouseInput, PlainRow, Scroll, TextSpan, Viewport, WheelInput,
};

#[cfg(test)]
mod tests;
