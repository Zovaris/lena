//! The update banner: a card at the bottom right, under the toasts, when the daily check finds a
//! newer release. It offers "Install and Restart", "Release notes" (Settings ▸ General) and
//! "Later", which hides it until the next newer release; it never installs on its own. Once
//! installing it shows the progress, and if the install fails, why, with "Try Again". An update
//! that waits to restart says what that would end; "Later" then folds the banner to one line with
//! its Restart button, so the update stays at hand.

use crate::chrome::tokens::{font, radius};
use rune::{El, icon, row, text};

use crate::State;
use crate::chrome::controls::button;
use crate::chrome::updates_view::{command, error_command, glyph, restart_button};
use crate::chrome::{ask, mono, ui};
use crate::intent::Intent;
use crate::theme::{color, p};
use crate::update::{self, Status};

/// The banner's narrowest width, the toasts' own; it grows to fit longer labels.
pub const W: f32 = 320.0;

/// The banner's widest width, so a long message wraps instead of stretching it.
const MAX_W: f32 = 440.0;

/// Whether the banner shows.
pub fn shown(s: &State) -> bool {
    let status = &s.updater.status;
    s.updater.banner && (status.release().is_some() || *status == Status::Restarting)
}

/// The banner, while it shows.
pub fn view(s: &State) -> Option<El> {
    if !shown(s) {
        return None;
    }
    let status = &s.updater.status;
    let pal = p();
    let tag = status.release().map(|r| r.version().to_string()).unwrap_or_default();
    let (title, body) = match status {
        Status::Installing { step, .. } => (
            crate::t!("update.banner.installing", tag = tag),
            step.label().to_string(),
        ),
        Status::Restarting => (crate::t!("update.banner.installing", tag = tag), status.message()),
        Status::InstallFailed { error, .. } => (crate::t!("update.banner.failed").to_string(), error.message()),
        Status::Ready { .. } => (crate::t!("update.ready", tag = tag), status.message()),
        _ => (
            crate::t!("update.available", tag = tag),
            crate::t!("update.banner.current", version = update::VERSION),
        ),
    };
    let log = match status {
        Status::Installing { log, .. } => log.last().cloned(),
        _ => None,
    };
    let (glyph, tint) = glyph(status);
    if let Status::Ready { .. } = status
        && s.updater.folded
    {
        // What runs is not on show here, so pressing it asks.
        return Some(
            card(format!("{title} — {body}")).child(
                row()
                    .w_full()
                    .gap(10.0)
                    .center_y()
                    .child(icon(glyph, 16.0).color(color(tint)))
                    .child(heading(title).grow(1.0))
                    .child(restart_button("update-banner-restart", &[], false)),
            ),
        );
    }
    let later = button("update-banner-later", crate::t!("update.later"))
        .build()
        .on_press(ask(Intent::UpdateLater));
    let notes = button("update-banner-notes", crate::t!("update.notes"))
        .build()
        .on_press(ask(Intent::ReleaseNotes));
    let buttons = match status {
        Status::Available(_) => Some(
            row()
                .w_full()
                .gap(6.0)
                .child(rune::el().grow(1.0))
                .child(later)
                .child(notes)
                .child(
                    button("update-banner-install", crate::t!("update.install"))
                        .primary()
                        .build()
                        .on_press(ask(Intent::InstallUpdate)),
                ),
        ),
        Status::Ready { ending, .. } => Some(
            row()
                .w_full()
                .gap(6.0)
                .child(rune::el().grow(1.0))
                .child(later)
                .child(restart_button("update-banner-restart", ending, !ending.is_empty())),
        ),
        Status::InstallFailed { .. } => Some(
            row().w_full().gap(6.0).child(rune::el().grow(1.0)).child(later).child(
                button("update-banner-retry", crate::t!("update.retry"))
                    .build()
                    .on_press(ask(Intent::InstallUpdate)),
            ),
        ),
        _ => None,
    };
    Some(
        // A set width for the longest text, so its height counts every line it wraps to.
        match status {
            Status::Ready { .. } => card(format!("{title} — {body}")).w(W),
            _ => card(format!("{title} — {body}")),
        }
        .child(
            row()
                .w_full()
                .gap(10.0)
                .child(icon(glyph, 16.0).color(color(tint)))
                .child(
                    rune::col()
                        .grow(1.0)
                        .shrink()
                        .gap(2.0)
                        .child(heading(title))
                        .child(
                            text(body)
                                .key("update-banner-body")
                                .font(ui(font::LABEL, 400.0))
                                .color(color(pal.dim))
                                .max_lines(4),
                        )
                        .children(log.map(|l| {
                            text(l)
                                .key("update-banner-log")
                                .font(mono(font::CAPTION, 400.0))
                                .color(color(pal.faint))
                                .max_lines(1)
                        })),
                ),
        )
        .children(error_command(status).map(|cmd| command("update-banner-fix", cmd)))
        .children(buttons),
    )
}

/// The banner's card, read out as `label`.
fn card(label: String) -> El {
    let pal = p();
    rune::col()
        .key("update-banner")
        .min_w(W)
        .max_w(MAX_W)
        .px(12.0)
        .py(10.0)
        .gap(10.0)
        .radius(radius::MD)
        .fill(color(pal.raised))
        .border(1.0, color(pal.line2))
        .role("status")
        .label(label)
        .transition(rune::Transition::offset(0.0, 4.0))
        .transition_motion(crate::chrome::layer::motion::ENTER, crate::chrome::layer::motion::EXIT)
}

fn heading(title: String) -> El {
    text(title)
        .key("update-banner-title")
        .font(ui(font::BODY, 600.0))
        .color(color(p().fg))
        .max_lines(1)
}
