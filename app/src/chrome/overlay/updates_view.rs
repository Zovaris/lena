//! Settings ▸ General ▸ Updates: the running version, when GitHub was last asked, the "Check for
//! Updates…" button and what the check found; for a newer release its notes and the "Install
//! and Restart" button, then the install's progress, why it failed, or what restarting into it
//! would end.

use crate::chrome::tokens::font;
use rune::{El, Tx, row, text};

use crate::State;
use crate::actions::Action;
use crate::chrome::controls::button;
use crate::chrome::form::{ROW_INSET, inset, section, switch_setting};
use crate::chrome::{ask, icons, intent, mono, ui};
use crate::intent::{Intent, Switch};
use crate::theme::{color, p};
use crate::update::{self, Status};

/// How tall the release notes grow before they scroll.
const NOTES_H: f32 = 200.0;

/// The Updates section of the General page.
pub fn section_view(s: &State) -> El {
    section("updates", crate::t!("settings.group.updates"), body(s))
}

/// The version row with the fix for a failed install right under its error, a newer release's
/// notes and the daily-check switch; the hub's Updates page shows it too.
pub fn body(s: &State) -> El {
    let u = &s.updater;
    let mut rows = vec![
        version_row(s),
        switch_setting(
            "update-check",
            crate::t!("settings.update-check"),
            Some(crate::t!("settings.update-check.about")),
            s.settings.update_check,
            Intent::Flip(Switch::UpdateCheck),
        ),
    ];
    if let Some(release) = u.status.release() {
        rows.insert(1, notes(release));
    }
    if let Some(cmd) = error_command(&u.status) {
        // In the version row's own box, so the fix reads as part of the error above it.
        let version = rows.remove(0);
        let fix = rune::col()
            .w_full()
            .px(ROW_INSET)
            .pb(10.0)
            .child(command("update-fix", cmd));
        rows.insert(0, rune::col().w_full().child(version).child(fix));
    }
    rune::col().w_full().gap(10.0).child(inset("updates-group", rows))
}

/// The version, the status or the time of the last check under it, and the button.
fn version_row(s: &State) -> El {
    let status = &s.updater.status;
    let (line, ink) = match status {
        Status::Idle | Status::UpToDate | Status::NoReleases => {
            let when = match s.updater.checked {
                Some(at) => crate::t!("settings.updates.checked", when = update::checked_label(at, now(s))),
                None => crate::t!("settings.updates.never").into(),
            };
            let line = match status {
                Status::Idle => when,
                _ => format!("{} · {when}", status.message()),
            };
            (line, p().faint)
        }
        Status::Available(_) => (status.message(), crate::theme::chrome().brand),
        Status::Ready { release, .. } => (
            format!(
                "{}. {}",
                crate::t!("update.ready", tag = release.version()),
                status.message()
            ),
            crate::theme::chrome().brand,
        ),
        Status::Failed(_) | Status::InstallFailed { .. } => (status.message(), p().warn),
        Status::Checking | Status::Installing { .. } | Status::Restarting => (status.message(), p().dim),
    };
    let end = match status {
        Status::Available(_) => button("update-install", crate::t!("update.install"))
            .primary()
            .build()
            .on_press(ask(Intent::InstallUpdate)),
        Status::InstallFailed { .. } => button("update-install", crate::t!("update.retry"))
            .icon(&icons::REFRESH_CW)
            .build()
            .on_press(ask(Intent::InstallUpdate)),
        Status::Ready { ending, .. } => restart_button("update-restart", ending, !ending.is_empty()),
        Status::Installing { .. } | Status::Restarting => rune::el(),
        _ => {
            let busy = status.busy();
            let b = button("update-check-now", crate::t!("settings.updates.check"))
                .icon(&icons::REFRESH_CW)
                .disabled(busy)
                .build();
            if busy {
                b
            } else {
                b.on_press(intent(Action::CheckUpdates))
            }
        }
    };
    let log = match status {
        Status::Installing { log, .. } => log.clone(),
        _ => Vec::new(),
    };
    row()
        .key("update-version")
        .w_full()
        .min_h(52.0)
        .px(ROW_INSET)
        .py(8.0)
        .gap(16.0)
        .center_y()
        .child(
            rune::col()
                .grow(1.0)
                .shrink()
                .gap(2.0)
                .child(
                    text(crate::t!("settings.updates.version", version = update::VERSION))
                        .font(ui(font::BODY, 400.0))
                        .color(color(p().fg)),
                )
                .child(
                    text(line)
                        .key("update-status")
                        .font(ui(font::CAPTION, 400.0))
                        .color(color(ink))
                        .max_lines(3),
                )
                .children(log.into_iter().enumerate().map(|(i, l)| {
                    text(l)
                        .key(format!("update-log-{i}"))
                        .font(mono(font::CAPTION, 400.0))
                        .color(color(p().faint))
                        .max_lines(1)
                })),
        )
        .child(end)
}

/// Now, as the page counts the time since the last check from.
fn now(_s: &State) -> u64 {
    #[cfg(any(test, feature = "tooling"))]
    if let Some(at) = _s.updater.checked
        && crate::scenes::FIXED_CLOCK.load(std::sync::atomic::Ordering::Relaxed)
    {
        return at + 5 * 60;
    }
    update::now()
}

/// A newer release's notes as plain lines, scrolled past [`NOTES_H`].
pub fn notes(release: &update::Release) -> El {
    let lines = update::release::plain(&release.notes);
    let body = rune::col()
        .w_full()
        .gap(3.0)
        .children(lines.into_iter().enumerate().map(|(i, l)| {
            let (font, ink) = if l.heading {
                (ui(font::LABEL, 600.0), p().fg)
            } else {
                (ui(font::LABEL, 400.0), p().dim)
            };
            text(l.text)
                .key(format!("update-note-{i}"))
                .font(font)
                .color(color(ink))
        }));
    rune::col()
        .key("update-notes")
        .w_full()
        .px(ROW_INSET)
        .py(10.0)
        .gap(6.0)
        .child(
            text(crate::t!("update.notes.title", tag = release.version()))
                .font(ui(font::LABEL, 600.0))
                .color(color(p().fg)),
        )
        .child(
            rune::col()
                .w_full()
                .max_h(NOTES_H)
                .scroll(rune::ScrollSpec::default())
                .child(body),
        )
}

/// The button that restarts into the installed update, keyed `key`, beside a text that names
/// `ending` as what that ends; `anyway` when it ends something.
pub fn restart_button(key: &'static str, ending: &[update::Work], anyway: bool) -> El {
    let label = if anyway {
        crate::t!("update.restart-anyway")
    } else {
        crate::t!("update.restart")
    };
    button(key, label)
        .primary()
        .build()
        .on_press(ask(Intent::RestartUpdate {
            seen: ending.to_vec(),
            from: key,
        }))
}

/// The command that gets past a failed install, if one does.
pub fn error_command(status: &Status) -> Option<&'static str> {
    match status {
        Status::InstallFailed { error, .. } => error.command(),
        _ => None,
    }
}

/// A command to copy, keyed `key`.
pub fn command(key: &str, cmd: &'static str) -> El {
    let copy = button(format!("{key}-copy"), crate::t!("update.copy"))
        .build()
        .on_press(move |_: &mut State, tx: &mut Tx| tx.copy(cmd.to_string()));
    crate::chrome::controls::command(key.to_string(), cmd, copy)
}

/// The icon a status shows with, in the banner.
pub fn glyph(status: &Status) -> (&'static rune::Icon, crate::theme::Rgb) {
    match status {
        Status::InstallFailed { .. } => (&icons::CIRCLE_X, p().warn),
        Status::Installing { .. } | Status::Restarting => (&icons::LOADER_CIRCLE, crate::theme::chrome().brand),
        Status::Ready { .. } => (&icons::REFRESH_CW, crate::theme::chrome().brand),
        _ => (&icons::ARROW_DOWN, crate::theme::chrome().brand),
    }
}
