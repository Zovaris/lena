//! What the panel says without a ready engine: missing, stopped, checking or empty.

use super::*;

/// The block the empty states center: an icon, a title, then what to do.
pub(super) fn notice(glyph: &'static Icon, title: &str, body: &str) -> El {
    rune::col()
        .key("docker-notice")
        .w(520.0)
        .gap(8.0)
        .child(icon(glyph, 20.0).color(color(p().dim)).icon_stroke_scale(0.875))
        .child(text(title.to_string()).font(ui(14.0, 600.0)).color(color(p().fg)))
        .child(
            text(body.to_string())
                .font(ui(12.0, 400.0))
                .color(color(p().dim))
                .wrap()
                .w_full(),
        )
}

pub(super) fn centered(block: El) -> El {
    rune::col()
        .w_full()
        .h_full()
        .pt(80.0)
        .px(24.0)
        .items_center()
        .scroll(ScrollSpec::default())
        .child(block)
}

/// A command in a mono box with Copy, and a button that runs it in a new pane.
pub(super) fn command(key: &str, cmd: &str, run: Option<(&str, bool)>) -> El {
    let copy = {
        let cmd = cmd.to_string();
        button(format!("{key}-copy"), crate::t!("docker.notice.copy"), None, false)
            .on_press(move |_: &mut State, tx: &mut rune::Tx| tx.copy(cmd.clone()))
    };
    let mut r = row()
        .w_full()
        .gap(6.0)
        .center_y()
        .child(
            row()
                .key(format!("{key}-command"))
                .grow(1.0)
                .min_w(0.0)
                .h(CONTROL_H)
                .px(10.0)
                .gap(8.0)
                .radius(6.0)
                .center_y()
                .border(1.0, color(p().line2))
                .child(code("$", 12.0, p().faint))
                .child(code(cmd.to_string(), 12.0, p().fg).shrink()),
        )
        .child(copy);
    if let Some((name, primary)) = run {
        let cmd = cmd.to_string();
        r = r.child(
            button(format!("{key}-run"), name, None, primary)
                .on_press(move |s: &mut State| crate::docker::run_in_pane(s, &cmd)),
        );
    }
    r
}

pub(super) fn missing() -> El {
    let mut block = notice(
        &icons::CONTAINER,
        crate::t!("docker.missing.title"),
        crate::t!("docker.missing.body"),
    );
    for r in Runtime::INSTALL {
        block = block.child(
            rune::col()
                .key(format!("docker-runtime-{}", r.name()))
                .w_full()
                .pt(10.0)
                .gap(6.0)
                .child(
                    row()
                        .gap(8.0)
                        .center_y()
                        .child(text(r.name()).font(ui(12.5, 600.0)).color(color(p().fg)))
                        .child(label(r.note(), 11.5, p().faint).shrink()),
                )
                .child(command(
                    &format!("docker-install-{}", r.name()),
                    r.install(),
                    Some((crate::t!("docker.notice.run"), false)),
                )),
        );
    }
    centered(block)
}

pub(super) fn stopped(runtime: Option<Runtime>, host: &str) -> El {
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
                .child(
                    rune::col()
                        .w_full()
                        .pt(6.0)
                        .child(command("docker-start", &r.start(), None)),
                )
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
            block = block
                .child(label(crate::t!("docker.stopped.no-engine"), 12.0, p().dim).pt(6.0))
                .children(Runtime::INSTALL.into_iter().map(|r| {
                    command(
                        &format!("docker-install-{}", r.name()),
                        r.install(),
                        Some((crate::t!("docker.notice.run"), false)),
                    )
                }))
                .child(row().pt(6.0).child(check_again()));
        }
    }
    centered(block)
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

pub(super) fn empty() -> El {
    centered(
        notice(
            &icons::CONTAINER,
            crate::t!("docker.empty.title"),
            crate::t!("docker.empty.body"),
        )
        .child(row().pt(6.0).child(check_again())),
    )
}

pub(super) fn checking() -> El {
    centered(rune::col().child(label(crate::t!("docker.checking"), 12.0, p().faint)))
}
