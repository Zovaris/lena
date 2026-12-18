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
        button(format!("{key}-copy"), "Copy", None, false)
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
        "Docker is not installed",
        "This panel lists containers through the docker program, and none is installed. Any of these \
         brings an engine and the docker command; install one and the list appears.",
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
                    Some(("Run in new pane", false)),
                )),
        );
    }
    centered(block)
}

pub(super) fn stopped(runtime: Option<Runtime>, host: &str) -> El {
    let at = if host.is_empty() {
        "the docker socket".to_string()
    } else {
        host.trim_start_matches("unix://").to_string()
    };
    let body = format!(
        "Nothing answers at {at}. Start the engine and the list appears by itself; this panel asks again every 5 seconds."
    );
    let mut block = notice(&TRIANGLE_ALERT, "Docker is installed but not running", &body);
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
                                &format!("Start {}", r.name()),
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
                .child(label("No engine was found to start. Install one:", 12.0, p().dim).pt(6.0))
                .children(Runtime::INSTALL.into_iter().map(|r| {
                    command(
                        &format!("docker-install-{}", r.name()),
                        r.install(),
                        Some(("Run in new pane", false)),
                    )
                }))
                .child(row().pt(6.0).child(check_again()));
        }
    }
    centered(block)
}

pub(super) fn check_again() -> El {
    button("docker-check".into(), "Check again", Some("r"), false).on_press(|s: &mut State| s.docker.check_again())
}

pub(super) fn empty() -> El {
    centered(
        notice(
            &icons::CONTAINER,
            "No containers",
            "The engine runs, with no containers yet. Start some with docker run or docker compose up and they appear here.",
        )
        .child(row().pt(6.0).child(check_again())),
    )
}

pub(super) fn checking() -> El {
    centered(rune::col().child(label("Asking docker…", 12.0, p().faint)))
}
