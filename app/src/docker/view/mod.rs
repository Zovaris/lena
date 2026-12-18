//! How the Docker panel draws: the list by compose project on the left, the selected
//! container on the right (its actions, then its logs or details), and one key row at the
//! bottom. Without an engine it shows what to install or start instead.

use std::borrow::Cow;

use rune::{Color, El, Icon, ScrollSpec, el, icon, row, text};

use super::{Confirm, Container, Docker, Engine, Pane, Runtime, Status};
use crate::State;
use crate::chrome::{icons, mono, ui};
use crate::panes::{PaneId, Rect};
use crate::theme::{Rgb, color, p};
mod list;
mod notice;
use list::*;
use notice::*;

// Lucide icons (ISC License, see `chrome::icons`) only this panel uses.
macro_rules! lucide {
    ($name:literal, $body:literal) => {
        Icon::svg(
            $name,
            concat!(
                r#"<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">"#,
                $body,
                "</svg>"
            ),
        )
    };
}
static LAYERS: Icon = lucide!(
    "layers",
    r#"<path d="M12.83 2.18a2 2 0 0 0-1.66 0L2.6 6.08a1 1 0 0 0 0 1.83l8.58 3.91a2 2 0 0 0 1.66 0l8.58-3.9a1 1 0 0 0 0-1.83z"/><path d="M2 12a1 1 0 0 0 .58.91l8.6 3.91a2 2 0 0 0 1.65 0l8.58-3.9A1 1 0 0 0 22 12"/><path d="M2 17a1 1 0 0 0 .58.91l8.6 3.91a2 2 0 0 0 1.65 0l8.58-3.9A1 1 0 0 0 22 17"/>"#
);
static TRIANGLE_ALERT: Icon = lucide!(
    "triangle-alert",
    r#"<path d="m21.73 18-8-14a2 2 0 0 0-3.48 0l-8 14A2 2 0 0 0 4 21h16a2 2 0 0 0 1.73-3"/><path d="M12 9v4"/><path d="M12 17h.01"/>"#
);
static LOGS: Icon = lucide!(
    "logs",
    r#"<path d="M3 5h1"/><path d="M3 12h1"/><path d="M3 19h1"/><path d="M8 5h1"/><path d="M8 12h1"/><path d="M8 19h1"/><path d="M13 5h8"/><path d="M13 12h8"/><path d="M13 19h8"/>"#
);
static EXTERNAL: Icon = lucide!(
    "external-link",
    r#"<path d="M15 3h6v6"/><path d="M10 14 21 3"/><path d="M18 13v6a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h3"/>"#
);

/// Every button and field in the panel is this tall, its label centered.
const CONTROL_H: f32 = 26.0;
const ROW_H: f32 = 28.0;
const FOOTER_H: f32 = 28.0;
const LOG_H: f32 = 19.0;

/// The panel in pane `id` at `rect` of the body, dimmed with `dim` over it while another pane
/// has focus. A press focuses it.
pub fn view(d: &Docker, id: PaneId, rect: Rect, dim: Option<Rgb>) -> El {
    let focus = move |s: &mut State| s.tabs[s.active].layout.focus = id;
    let body = match &d.engine {
        Some(Engine::Ready { .. }) if d.containers.is_empty() => empty(),
        Some(Engine::Ready { .. }) => ready(d, id, rect[2]),
        Some(Engine::Missing) => missing(),
        Some(Engine::Stopped { runtime, host }) => stopped(*runtime, host),
        None => checking(),
    };
    let panel = rune::col()
        .w_full()
        .h_full()
        .child(body.grow(1.0).min_h(0.0))
        .children(confirm(d))
        .child(footer(d));
    let el = rune::el()
        .key(format!("pane-{id}"))
        .absolute(rect[0], rect[1])
        .size(rect[2], rect[3])
        .clip_rounded(0.0)
        .on_press(focus)
        .child(panel);
    match dim {
        Some(surface) => el.child(
            rune::el()
                .key(format!("dim-{id}"))
                .absolute(0.0, 0.0)
                .size(rect[2], rect[3])
                .inert()
                .fill(color(surface).alpha(0.4)),
        ),
        None => el,
    }
}

fn label(s: impl Into<String>, size: f32, ink: Rgb) -> El {
    text(s.into()).font(ui(size, 400.0)).color(color(ink)).max_lines(1)
}

fn code(s: impl Into<String>, size: f32, ink: Rgb) -> El {
    text(s.into()).font(mono(size, 400.0)).color(color(ink)).max_lines(1)
}

/// A key drawn as a small keycap.
fn keycap(k: &str) -> El {
    el().px(4.0)
        .min_w(16.0)
        .h(16.0)
        .center()
        .radius(4.0)
        .border(1.0, color(p().line2))
        .child(text(k.to_string()).font(mono(10.0, 400.0)).color(color(p().faint)))
}

/// A button: [`CONTROL_H`] tall, its label and key centered on it.
fn button(key: String, name: &str, k: Option<&str>, primary: bool) -> El {
    let b = row()
        .key(key)
        .h(CONTROL_H)
        .px(10.0)
        .gap(8.0)
        .radius(6.0)
        .center()
        .role("button")
        .label(name.to_string())
        .child(
            text(name.to_string())
                .font(ui(12.0, 500.0))
                .color(color(if primary { p().bg } else { p().fg })),
        )
        .children(k.map(keycap));
    if primary {
        b.fill(color(p().accent))
    } else {
        b.border(1.0, color(p().line2)).hover(color(p().hover))
    }
}

/// A dot for a state: filled in its color, hollow for a container that is not running.
fn dot(status: Status) -> El {
    let (ink, hollow) = state_ink(status);
    let d = el().w(7.0).h(7.0).radius(3.5);
    if hollow {
        d.border(1.0, color(ink))
    } else {
        d.fill(color(ink))
    }
}

fn state_ink(status: Status) -> (Rgb, bool) {
    match status {
        Status::Running | Status::Healthy => (p().green, false),
        Status::Unhealthy | Status::Starting | Status::Restarting | Status::Paused => (p().warn, false),
        Status::Exited(0) | Status::Created => (p().faint, true),
        Status::Exited(_) | Status::Dead => (p().ssh, false),
    }
}

fn confirm(d: &Docker) -> Option<El> {
    let question = match d.confirm.as_ref()? {
        Confirm::Remove { name, .. } => format!("Remove {name}? Return removes it, Escape keeps it."),
        Confirm::Down { project } => {
            format!("Take {project} down? Its containers and networks are removed. Return confirms, Escape keeps it.")
        }
    };
    Some(
        row()
            .key("docker-confirm")
            .w_full()
            .h(32.0)
            .px(14.0)
            .gap(8.0)
            .center_y()
            .fill(color(p().attn_bg))
            .border_sides([1.0, 0.0, 0.0, 0.0], color(p().warn))
            .child(icon(&TRIANGLE_ALERT, 13.0).color(color(p().warn)))
            .child(label(question, 12.0, p().fg).shrink()),
    )
}

fn footer(d: &Docker) -> El {
    let hints: &[(&str, &str)] = match &d.engine {
        Some(Engine::Ready { .. }) if !d.containers.is_empty() => &[
            ("j k", "move"),
            ("s", "start / stop"),
            ("r", "restart"),
            ("⏎", "shell"),
            ("/", "search"),
            ("U", "compose up"),
            ("D", "compose down"),
            ("x", "remove"),
        ],
        Some(Engine::Stopped { runtime: Some(_), .. }) => &[("⏎", "start the engine"), ("r", "check again")],
        _ => &[("r", "check again")],
    };
    let mut keys = row().gap(12.0).center_y().shrink().clip_rounded(0.0);
    for (k, what) in hints {
        keys = keys.child(
            row()
                .gap(5.0)
                .center_y()
                .child(keycap(k))
                .child(label(*what, 11.0, p().faint)),
        );
    }
    let right = match (&d.note, &d.engine) {
        (Some(note), _) => code(note.clone(), 11.0, p().dim),
        (None, Some(Engine::Ready { context })) => {
            let up = d.containers.iter().filter(|c| c.status.up()).count();
            let down = d.containers.len() - up;
            row()
                .gap(6.0)
                .center_y()
                .child(code(format!("context {context}"), 11.0, p().faint))
                .child(code("·", 11.0, p().faint))
                .child(code(
                    format!("{up} running"),
                    11.0,
                    if up > 0 { p().green } else { p().faint },
                ))
                .children((down > 0).then(|| code(format!("· {down} not running"), 11.0, p().faint)))
        }
        (None, Some(Engine::Stopped { .. })) => code("engine not running", 11.0, p().warn),
        _ => el(),
    };
    row()
        .key("docker-footer")
        .w_full()
        .h(FOOTER_H)
        .px(14.0)
        .gap(12.0)
        .center_y()
        .border_sides([1.0, 0.0, 0.0, 0.0], color(p().line))
        .child(keys)
        .child(el().grow(1.0))
        .child(right)
}

/// Bytes as `184M` or `1.2G`.
pub fn mem(bytes: u64) -> String {
    let mib = bytes as f64 / f64::from(1u32 << 20);
    if mib >= 1000.0 {
        format!("{:.1}G", mib / 1024.0)
    } else {
        format!("{mib:.0}M")
    }
}
