//! What the panel says without a ready engine: missing, stopped, checking or empty.

use super::*;
use crate::chrome::tokens::font;

/// A state's head in the shared empty-state template.
pub(super) fn notice(glyph: &'static Icon, title: &str, body: &str) -> El {
    crate::chrome::empty::head("docker-notice", glyph, title, body)
}

/// `block` centred in the panel `w` by `h`, as every empty state is.
pub(super) fn centered(block: El, (w, h): (f32, f32)) -> El {
    crate::chrome::empty::centered(block, w, h)
}

/// A command in the shared mono box, with Copy at its end.
pub(super) fn command(key: &str, cmd: &str) -> El {
    let copy = {
        let cmd = cmd.to_string();
        button(format!("{key}-copy"), crate::t!("docker.notice.copy"), None, false)
            .on_press(move |_: &mut State, tx: &mut rune::Tx| tx.copy(cmd.clone()))
    };
    crate::chrome::controls::command(format!("{key}-command"), cmd, copy)
}

/// The engines to install, under the state's head: the recommended one with the only primary
/// button (run its command in a new pane, on Return) beside "Check again", then the others with
/// Copy alone.
fn installers(block: El) -> El {
    let r = Runtime::RECOMMENDED;
    let run = {
        let cmd = r.install();
        button(
            "docker-install-run".into(),
            crate::t!("docker.notice.run"),
            Some("⏎"),
            true,
        )
        .on_press(move |s: &mut State| crate::docker::run_in_pane(s, cmd))
    };
    let mut block = block
        .child(runtime_name(r).pt(4.0))
        .child(command(&format!("docker-install-{}", r.name()), r.install()).mt(2.0))
        .child(row().pt(10.0).gap(8.0).center_y().child(run).child(check_again()))
        .child(label(crate::t!("docker.missing.others"), font::LABEL, p().dim).pt(14.0));
    for r in Runtime::INSTALL.into_iter().filter(|&r| r != Runtime::RECOMMENDED) {
        block = block.child(
            rune::col()
                .key(format!("docker-runtime-{}", r.name()))
                .w_full()
                .pt(8.0)
                .gap(6.0)
                .child(runtime_name(r))
                .child(command(&format!("docker-install-{}", r.name()), r.install())),
        );
    }
    block
}

/// An engine's name and what it is, over its command.
fn runtime_name(r: Runtime) -> El {
    row()
        .gap(8.0)
        .center_y()
        .child(text(r.name()).font(ui(font::LABEL, 600.0)).color(color(p().fg)))
        .child(label(r.note(), font::CAPTION, p().faint).shrink())
}

pub(super) fn missing(size: (f32, f32)) -> El {
    let block = notice(
        &icons::CONTAINER,
        crate::t!("docker.missing.title"),
        crate::t!("docker.missing.body"),
    );
    centered(installers(block), size)
}

pub(super) fn stopped(runtime: Option<Runtime>, host: &str, size: (f32, f32)) -> El {
    let at = if host.is_empty() {
        crate::t!("docker.stopped.socket").to_string()
    } else {
        host.trim_start_matches("unix://").to_string()
    };
    let body = crate::t!("docker.stopped.body", at = at);
    let mut block = notice(&TRIANGLE_ALERT, crate::t!("docker.stopped.title"), &body);
    match runtime {
        Some(r) => {
            block = block
                .child(rune::col().w_full().pt(6.0).child(command("docker-start", &r.start())))
                .child(
                    row()
                        .pt(6.0)
                        .gap(8.0)
                        .center_y()
                        .child(
                            button(
                                "docker-start-engine".into(),
                                &crate::t!("docker.stopped.start", name = r.name()),
                                Some("⏎"),
                                true,
                            )
                            .on_press(move |s: &mut State| crate::docker::start_engine(s, r)),
                        )
                        .child(check_again()),
                );
        }
        None => {
            block = installers(block.child(label(crate::t!("docker.stopped.no-engine"), font::LABEL, p().dim).pt(6.0)));
        }
    }
    centered(block, size)
}

pub(super) fn check_again() -> El {
    button(
        "docker-check".into(),
        crate::t!("docker.notice.check-again"),
        Some("r"),
        false,
    )
    .on_press(|s: &mut State| s.docker.check_again())
}

pub(super) fn empty(size: (f32, f32)) -> El {
    centered(
        notice(
            &icons::CONTAINER,
            crate::t!("docker.empty.title"),
            crate::t!("docker.empty.body"),
        )
        .child(row().pt(6.0).child(check_again())),
        size,
    )
}

pub(super) fn checking(size: (f32, f32)) -> El {
    centered(
        crate::chrome::empty::loading("docker-checking", crate::t!("docker.checking")),
        size,
    )
}
