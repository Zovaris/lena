//! Toasts: small cards at the bottom right of the window, over the status bar, for what a pane
//! out of sight asks for while the window has focus (a long command that finished or failed, an
//! agent waiting for you or done, a program's own notification). They never take the keyboard
//! from the terminal: each goes after [`SHOW_FOR`], the newest on top of at most [`MAX`]; the
//! pointer over them holds them, and while it is there Return goes to the newest one's tab and
//! Escape dismisses it. A press on one goes to its tab.

use crate::chrome::tokens::{font, radius};
use std::time::{Duration, Instant};

use rune::{El, Tx, icon, row, text};

use crate::State;
use crate::activity::{Notice, Reason};
use crate::chrome::layer::motion;
use crate::chrome::{icons, mono, ui};
use crate::panes::PaneId;
use crate::theme::{color, p};

/// The most toasts that show at once; a new one pushes the oldest out.
pub const MAX: usize = 3;
/// How long a toast stays while the pointer is not over it.
pub const SHOW_FOR: Duration = Duration::from_secs(5);
/// The longest title shown, in characters, before it is cut with an ellipsis.
const TITLE_CHARS: usize = 44;
/// A toast's size and the gap between two.
const W: f32 = 320.0;
const H: f32 = 52.0;
const GAP: f32 = 8.0;
/// Room between the stack and the window's edge (or the status bar).
const MARGIN: f32 = 12.0;

/// What a toast is about, for its icon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Done,
    Failed,
    Waiting,
    Requested,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Toast {
    pub id: u64,
    pub kind: Kind,
    /// The command, the agent or the program's title, cut to [`TITLE_CHARS`].
    pub title: String,
    /// What happened: "Finished in 12s", "Exit 2 after 40s", the agent's question.
    pub body: String,
    /// The name of the tab it came from.
    pub tab: String,
    /// The shell pid of the pane it came from, to go back to it.
    pub pid: Option<u32>,
    /// The tab's index and the pane's id when it posted, for a pane with no shell pid.
    pub at: (usize, PaneId),
    until: Instant,
}

/// A toast before it shows: what [`Toasts::push`] takes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Draft {
    pub kind: Kind,
    pub title: String,
    pub body: String,
    pub tab: String,
    pub pid: Option<u32>,
    /// The tab's index and the pane's id when it posted, for a pane with no shell pid.
    pub at: (usize, PaneId),
}

impl Draft {
    /// The toast for `notice` from the tab named `tab`, whose pane's shell is `pid`, at `at`.
    pub fn of(notice: &Notice, tab: String, pid: Option<u32>, at: (usize, PaneId)) -> Draft {
        let time = notice.took.map(crate::chrome::statusbar::duration).unwrap_or_default();
        let (kind, body) = match notice.reason {
            Reason::Finished(Some(code)) if code != 0 => {
                (Kind::Failed, crate::t!("toast.failed", code = code, time = time))
            }
            Reason::Finished(_) => (Kind::Done, crate::t!("toast.finished", time = time)),
            Reason::AgentDone => (Kind::Done, crate::t!("toast.agent-done", time = time)),
            Reason::Waiting => (Kind::Waiting, crate::t!("notify.waiting").to_string()),
            Reason::Requested => (
                Kind::Requested,
                match notice.body.as_deref() {
                    Some(b) if !b.is_empty() => b.to_string(),
                    _ => crate::t!("notify.notification").to_string(),
                },
            ),
        };
        Draft {
            kind,
            title: cut(&notice.title, TITLE_CHARS),
            body,
            tab,
            pid,
            at,
        }
    }
}

/// `s` cut to `n` characters, the last one an ellipsis when it was longer.
fn cut(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        return s.to_string();
    }
    let mut out: String = s.chars().take(n - 1).collect();
    out.push('…');
    out
}

/// The toasts showing, oldest first, and whether the pointer holds them.
#[derive(Debug, Default)]
pub struct Toasts {
    items: Vec<Toast>,
    next: u64,
    /// When the pointer came over the stack, while it stays there.
    held: Option<Instant>,
}

impl Toasts {
    pub fn items(&self) -> &[Toast] {
        &self.items
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Whether the pointer is over the stack.
    pub fn held(&self) -> bool {
        self.held.is_some()
    }

    /// Shows a toast; one from the same pane about the same kind of thing replaces it, and the
    /// oldest goes past [`MAX`].
    pub fn push(&mut self, draft: Draft, now: Instant) {
        let Draft {
            kind,
            title,
            body,
            tab,
            pid,
            at,
        } = draft;
        self.items
            .retain(|t| !(t.pid.is_some() && t.pid == pid && t.kind == kind));
        self.next += 1;
        self.items.push(Toast {
            id: self.next,
            kind,
            title,
            body,
            tab,
            pid,
            at,
            until: now + SHOW_FOR,
        });
        if self.items.len() > MAX {
            self.items.drain(..self.items.len() - MAX);
        }
    }

    /// Removes the toast `id`, returning it.
    pub fn dismiss(&mut self, id: u64) -> Option<Toast> {
        let i = self.items.iter().position(|t| t.id == id)?;
        let toast = self.items.remove(i);
        if self.items.is_empty() {
            self.held = None;
        }
        Some(toast)
    }

    /// Removes the newest toast, returning it.
    pub fn dismiss_newest(&mut self) -> Option<Toast> {
        let id = self.items.last()?.id;
        self.dismiss(id)
    }

    /// The pointer came over the stack (holding every toast) or left it (giving each the time
    /// it was held back).
    pub fn hold(&mut self, inside: bool, now: Instant) {
        match (inside, self.held) {
            (true, None) => self.held = Some(now),
            (false, Some(at)) => {
                let held = now.saturating_duration_since(at);
                for t in &mut self.items {
                    t.until += held;
                }
                self.held = None;
            }
            _ => {}
        }
    }

    /// Drops the toasts whose time is up, unless held; true when any went.
    pub fn tick(&mut self, now: Instant) -> bool {
        if self.held.is_some() {
            return false;
        }
        let before = self.items.len();
        self.items.retain(|t| t.until > now);
        self.items.len() != before
    }

    /// How long until the next toast goes, for the poll to wake then.
    pub fn next_due(&self, now: Instant) -> Option<Duration> {
        if self.held.is_some() {
            return None;
        }
        self.items.iter().map(|t| t.until.saturating_duration_since(now)).min()
    }
}

/// Goes to the pane that posted `toast`, if it is still open: by its shell's pid, or where it
/// was for a pane without one.
pub fn go(s: &mut State, toast: &Toast) {
    let found = match toast.pid {
        Some(pid) => s
            .tabs
            .iter()
            .enumerate()
            .find_map(|(i, t)| t.panes.iter().find(|p| p.pid() == Some(pid)).map(|p| (i, p.id))),
        None => {
            let (i, id) = toast.at;
            s.tabs.get(i).and_then(|t| t.pane(id)).map(|_| (i, id))
        }
    };
    if let Some((i, id)) = found {
        s.focus_pane(i, id);
    }
}

/// The stack at the bottom right of the window, above the status bar, newest at the bottom,
/// with the update banner under it while that shows. Pinned to the corner, so a toast coming or
/// going moves the others by its own height only, and the last one leaving fades out with it.
pub fn view(s: &State) -> Option<El> {
    let banner = super::update_banner::view(s);
    if banner.is_none() && s.toasts.is_empty() {
        return None;
    }
    Some(
        rune::col()
            .key("toasts-and-banner")
            .pin(None, None, Some(MARGIN), Some(s.insets().bottom + MARGIN))
            .items_end()
            .gap(GAP)
            .transition(rune::Transition::offset(0.0, 4.0))
            .transition_motion(motion::ENTER, motion::EXIT)
            .children((!s.toasts.is_empty()).then(|| stack(s)))
            .children(banner),
    )
}

/// The toasts, newest at the bottom; the pointer over them holds them.
fn stack(s: &State) -> El {
    let mut stack = rune::col()
        .key("toasts")
        .w(W)
        .gap(GAP)
        .transition(rune::Transition::offset(0.0, 4.0))
        .transition_motion(motion::ENTER, motion::EXIT)
        .on_hover_change(|s: &mut State, inside, _: &mut Tx| s.toasts.hold(inside, Instant::now()));
    for toast in s.toasts.items() {
        stack = stack.child(card(toast));
    }
    stack
}

fn card(toast: &Toast) -> El {
    let pal = p();
    let (glyph, tint) = match toast.kind {
        Kind::Done => (&icons::CIRCLE_CHECK, pal.accent),
        Kind::Failed => (&icons::CIRCLE_X, pal.ansi[1]),
        Kind::Waiting => (&icons::BELL, pal.warn),
        Kind::Requested => (&icons::INFO, pal.accent),
    };
    let id = toast.id;
    row()
        .key(format!("toast-{id}"))
        .w(W)
        .h(H)
        .px(12.0)
        .gap(10.0)
        .radius(radius::MD)
        .center_y()
        .fill(color(pal.raised))
        .border(1.0, color(pal.line2))
        .hover(color(pal.hover))
        .role("status")
        .label(format!("{} — {} — {}", toast.title, toast.body, toast.tab))
        .transition(rune::Transition::offset(0.0, 4.0))
        .transition_motion(motion::ENTER, motion::EXIT)
        .on_press(move |s: &mut State, _: &mut Tx| {
            if let Some(toast) = s.toasts.dismiss(id) {
                go(s, &toast);
            }
        })
        .child(icon(glyph, 16.0).color(color(tint)))
        .child(
            rune::col()
                .grow(1.0)
                .shrink()
                .gap(2.0)
                .child(
                    row()
                        .w_full()
                        .gap(8.0)
                        .center_y()
                        .child(
                            text(toast.title.clone())
                                .font(ui(font::BODY, 600.0))
                                .color(color(pal.fg))
                                .max_lines(1)
                                .grow(1.0)
                                .shrink(),
                        )
                        .child(
                            text(toast.tab.clone())
                                .font(mono(font::CAPTION, 400.0))
                                .color(color(pal.faint))
                                .max_lines(1)
                                .shrink(),
                        ),
                )
                .child(
                    text(toast.body.clone())
                        .font(ui(font::LABEL, 400.0))
                        .color(color(pal.dim))
                        .max_lines(1),
                ),
        )
}

#[cfg(test)]
mod tests;
