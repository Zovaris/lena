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

/// The engines to install, under the state's head: one row each to pick from, the picked one's
/// Homebrew command to copy, and the button that gets it, on Return, which takes no press until
/// one is picked. Without Homebrew the button opens the engine's website instead.
fn installers(d: &Docker, mut block: El) -> El {
    if d.brew.is_none() {
        block = block.child(
            text(crate::t!("docker.missing.no-brew"))
                .key("docker-no-brew")
                .font(ui(font::LABEL, 400.0))
                .color(color(p().dim))
                .wrap()
                .w_full()
                .pb(6.0),
        );
    }
    let rows = Runtime::INSTALL.into_iter().map(|r| engine_row(r, d.choice == Some(r)));
    block = block.child(rune::col().w_full().gap(2.0).children(rows));
    if let Some(r) = d.choice.filter(|_| d.brew.is_some()) {
        block = block.child(
            rune::col()
                .w_full()
                .pt(8.0)
                .child(command(&format!("docker-install-{}", r.name()), r.install())),
        );
    }
    let label = match d.choice {
        None => crate::t!("docker.missing.choose").to_string(),
        Some(r) if d.brew.is_some() => crate::t!("docker.missing.install", name = r.name()),
        Some(r) => crate::t!("docker.missing.website", name = r.name()),
    };
    let mut get = controls::button("docker-get-engine", label)
        .primary()
        .disabled(d.choice.is_none());
    if d.choice.is_some() {
        get = get.keycap("⏎");
    }
    let get = get.build().on_press(crate::docker::get_engine);
    block.child(row().pt(10.0).gap(8.0).center_y().child(get).child(check_again()))
}

/// An engine to pick: its name and what it is.
fn engine_row(r: Runtime, picked: bool) -> El {
    use crate::chrome::list;
    let el = row()
        .key(format!("docker-runtime-{}", r.name()))
        .w_full()
        .h(ROW_H)
        .px(10.0)
        .gap(8.0)
        .center_y()
        .radius(radius::MD)
        .role("radio")
        .a11y_selected(picked)
        .label(r.name())
        .on_press(move |s: &mut State| crate::docker::choose(s, r))
        .child(text(r.name()).font(ui(font::LABEL, 600.0)).color(color(p().fg)))
        .child(label(r.note(), font::CAPTION, list::ink(picked, p().faint)).shrink());
    list::row_state(el, picked, ROW_H)
}

pub(super) fn missing(d: &Docker, size: (f32, f32)) -> El {
    let block = notice(
        &icons::CONTAINER,
        crate::t!("docker.missing.title"),
        crate::t!("docker.missing.body"),
    );
    centered(installers(d, block), size)
}

pub(super) fn stopped(d: &Docker, runtime: Option<Runtime>, host: &str, size: (f32, f32)) -> El {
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
            block = installers(
                d,
                block.child(label(crate::t!("docker.stopped.no-engine"), font::LABEL, p().dim).pt(6.0)),
            );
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
