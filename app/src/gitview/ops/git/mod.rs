//! The git side of the git view: reading `git status --porcelain=v2 -z` and unified diffs,
//! building the patches that stage, unstage or discard single hunks and lines, and running the
//! `git` commands. Everything here runs on the view's worker thread, never on the UI thread.
//!
//! It drives the `git` CLI rather than linking libgit2: the CLI is what the user already has
//! configured (hooks, credentials, signing, `core.fsmonitor`, attributes and filters), so a
//! commit, a push or a partial stage behaves exactly as it does in the shell next to it, and the
//! binary stays free of a C dependency.

mod cmd;
mod diff;
mod patch;
mod status;

pub use cmd::*;
pub use diff::*;
pub use patch::*;
pub use status::*;

/// Diffs longer than this many lines are cut, and say so.
pub const MAX_DIFF_LINES: usize = 20_000;
/// Diff lines longer than this many bytes are cut for display; the patch keeps them whole.
pub const MAX_LINE: usize = 1_000;

#[cfg(test)]
mod tests;
