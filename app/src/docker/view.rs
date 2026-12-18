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

fn ready(d: &Docker, id: PaneId, w: f32) -> El {
    let list_w = if w >= 900.0 {
        340.0
    } else {
        (w * 0.42).clamp(200.0, 340.0)
    };
    row().w_full().h_full().child(list(d, id, list_w)).child(detail(d, id))
}

fn list(d: &Docker, id: PaneId, w: f32) -> El {
    let num = |s: &str, w: f32| row().w(w).justify_end().child(label(s, 11.0, p().faint));
    let header = row()
        .w_full()
        .h(ROW_H)
        .px(14.0)
        .gap(6.0)
        .center_y()
        .child(label("Container", 11.0, p().faint).grow(1.0))
        .child(num("Port", 72.0))
        .child(num("CPU", 46.0))
        .child(num("Mem", 46.0));
    let mut rows = rune::col().w_full().px(6.0).pb(8.0);
    for g in d.groups() {
        let up = g.items.iter().filter(|&&i| d.containers[i].status.up()).count();
        let name = g.project.clone().unwrap_or_else(|| "No project".into());
        let head = row()
            .key(format!("docker-group-{name}"))
            .w_full()
            .h(ROW_H + 4.0)
            .px(8.0)
            .pt(4.0)
            .gap(8.0)
            .center_y()
            .child(icon(&LAYERS, 12.0).color(color(p().faint)))
            .child(
                text(name)
                    .font(ui(12.0, 600.0))
                    .color(color(p().fg))
                    .max_lines(1)
                    .shrink(),
            )
            .children(g.here.then(|| {
                el().h(18.0)
                    .px(6.0)
                    .center()
                    .radius(4.0)
                    .border(1.0, color(p().line2))
                    .child(label("this folder", 10.5, p().dim))
            }))
            .child(el().grow(1.0))
            .child(code(format!("{up}/{}", g.items.len()), 10.5, p().faint));
        rows = rows.child(head);
        for &i in &g.items {
            rows = rows.child(item(d, &d.containers[i], id));
        }
    }
    rune::col()
        .key("docker-list")
        .w(w)
        .h_full()
        .border_sides([0.0, 1.0, 0.0, 0.0], color(p().line))
        .child(header)
        .child(
            rune::col()
                .key("docker-list-rows")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(ScrollSpec::default())
                .child(rows),
        )
}

fn item(d: &Docker, c: &Container, pane: PaneId) -> El {
    let selected = d.selected.as_deref() == Some(c.id.as_str());
    let up = c.status.up();
    let cell = |s: String, w: f32, ink: Rgb| row().w(w).justify_end().child(code(s, 11.0, ink));
    let mut r = row()
        .key(format!("docker-row-{}", c.short_id()))
        .w_full()
        .h(ROW_H)
        .px(8.0)
        .gap(6.0)
        .radius(5.0)
        .center_y()
        .fill(if selected {
            color(p().raised)
        } else {
            Color::TRANSPARENT
        })
        .hover(color(p().hover))
        .on_press({
            let id = c.id.clone();
            move |s: &mut State| {
                s.tabs[s.active].layout.focus = pane;
                s.docker.click(&id);
            }
        })
        .child(dot(c.status))
        .child(
            text(c.label().to_string())
                .font(mono(12.0, if selected { 600.0 } else { 400.0 }))
                .color(color(if up { p().fg } else { p().faint }))
                .max_lines(1)
                .grow(1.0)
                .shrink(),
        );
    match d.stats_of(c) {
        Some(st) if !matches!(c.status, Status::Restarting | Status::Unhealthy) => {
            let port = c
                .ports
                .iter()
                .find_map(|p| p.host.clone())
                .map_or(String::new(), |h| format!(":{h}"));
            r = r
                .child(cell(port, 72.0, p().dim))
                .child(cell(format!("{:.1}%", st.cpu), 46.0, p().dim))
                .child(cell(mem(st.mem), 46.0, p().dim));
        }
        _ => {
            let (ink, _) = state_ink(c.status);
            r = r.child(code(c.status.word(), 11.0, ink));
        }
    }
    r
}

fn detail(d: &Docker, pane: PaneId) -> El {
    let Some(c) = d.current() else {
        return rune::col().grow(1.0).h_full();
    };
    let (ink, _) = state_ink(c.status);
    let up = c.status.up();
    let press = |f: fn(&mut State)| {
        move |s: &mut State| {
            s.tabs[s.active].layout.focus = pane;
            f(s);
        }
    };
    let actions = row()
        .gap(6.0)
        .center_y()
        .child(
            button("docker-restart".into(), "Restart", Some("r"), false).on_press(press(|s| {
                let op = s.docker.current().map(|c| super::Op::Restart(c.id.clone()));
                super::act(s, op);
            })),
        )
        .child(
            button(
                "docker-toggle".into(),
                if up { "Stop" } else { "Start" },
                Some("s"),
                false,
            )
            .on_press(press(|s| {
                let op = s.docker.toggle_op();
                super::act(s, op);
            })),
        )
        .children(up.then(|| button("docker-shell".into(), "Shell", Some("⏎"), false).on_press(press(super::shell))));
    let title = row()
        .w_full()
        .gap(8.0)
        .center_y()
        .child(
            text(c.label().to_string())
                .font(mono(13.0, 700.0))
                .color(color(p().fg))
                .max_lines(1),
        )
        .child(dot(c.status))
        .child(label(c.status.word(), 11.5, if up { p().dim } else { ink }).shrink())
        .child(el().grow(1.0))
        .child(actions);
    let sub = code(format!("{} · {} · {}", c.image, c.name, c.short_id()), 11.0, p().faint).truncate_head();
    let head = rune::col()
        .w_full()
        .px(14.0)
        .pt(10.0)
        .pb(10.0)
        .gap(4.0)
        .child(title)
        .child(sub);
    let tab = |key: &'static str, name: &'static str, which: Pane, glyph: &'static Icon| {
        let on = d.pane == which;
        row()
            .key(key)
            .h(CONTROL_H - 4.0)
            .px(10.0)
            .gap(6.0)
            .radius(5.0)
            .center()
            .role("tab")
            .label(name)
            .fill(if on { color(p().raised) } else { Color::TRANSPARENT })
            .on_press(move |s: &mut State| {
                s.tabs[s.active].layout.focus = pane;
                s.docker.pane = which;
            })
            .child(icon(glyph, 12.0).color(color(if on { p().fg } else { p().faint })))
            .child(
                text(name)
                    .font(ui(11.5, if on { 600.0 } else { 400.0 }))
                    .color(color(if on { p().fg } else { p().faint })),
            )
    };
    let tabs = row()
        .h(CONTROL_H)
        .padding(2.0)
        .gap(2.0)
        .radius(7.0)
        .center_y()
        .border(1.0, color(p().line))
        .child(tab("docker-tab-logs", "Logs", Pane::Logs, &LOGS))
        .child(tab("docker-tab-details", "Details", Pane::Details, &icons::INFO));
    let mut bar = row()
        .w_full()
        .h(ROW_H + 12.0)
        .px(14.0)
        .gap(10.0)
        .center_y()
        .border_sides([1.0, 0.0, 1.0, 0.0], color(p().line))
        .child(tabs)
        .child(el().grow(1.0));
    if d.pane == Pane::Logs {
        bar = bar.child(search(d, pane)).child(following(d));
    }
    let content = match d.pane {
        Pane::Logs => logs(d),
        Pane::Details => details(d, c),
    };
    rune::col()
        .key("docker-detail")
        .grow(1.0)
        .flex_basis(0.0)
        .min_w(0.0)
        .h_full()
        .child(head)
        .child(bar)
        .child(content.grow(1.0).min_h(0.0))
}

fn search(d: &Docker, pane: PaneId) -> El {
    let shown = if d.search.is_empty() && !d.searching {
        label("Search  /", 11.5, p().faint)
    } else {
        code(
            format!("{}{}", d.search, if d.searching { "▏" } else { "" }),
            11.5,
            p().fg,
        )
    };
    let count = (!d.search.is_empty()).then(|| code(format!("{}", d.shown.len()), 10.5, p().faint));
    row()
        .key("docker-search")
        .grow(1.0)
        .min_w(90.0)
        .max_w(220.0)
        .h(CONTROL_H)
        .px(8.0)
        .gap(6.0)
        .radius(6.0)
        .center_y()
        .border(1.0, color(if d.searching { p().focus } else { p().line2 }))
        .role("searchbox")
        .label("Search the logs")
        .on_press(move |s: &mut State| {
            s.tabs[s.active].layout.focus = pane;
            s.docker.searching = true;
        })
        .child(icon(&icons::SEARCH, 12.0).color(color(p().faint)))
        .child(shown.grow(1.0).shrink())
        .children(count)
}

fn following(d: &Docker) -> El {
    row()
        .key("docker-following")
        .gap(6.0)
        .center_y()
        .child(
            el().w(6.0)
                .h(6.0)
                .radius(3.0)
                .fill(color(if d.following { p().green } else { p().faint })),
        )
        .child(label(if d.following { "following" } else { "paused" }, 11.0, p().faint))
}

/// The log lines that match the search, in rows built only while in sight, kept to the end
/// until the user scrolls up.
fn logs(d: &Docker) -> El {
    if d.shown.is_empty() {
        let says = if d.search.is_empty() {
            "No output yet"
        } else {
            "No line matches"
        };
        return rune::col()
            .w_full()
            .px(14.0)
            .py(10.0)
            .child(label(says, 12.0, p().faint));
    }
    let lines = rune::col()
        .key("docker-log-lines")
        .w_full()
        .growth(rune::GrowthSpec::default())
        .px(14.0)
        .py(8.0)
        .virtual_rows(
            d.shown.len(),
            LOG_H,
            |s: &State, i| {
                let d = &s.docker;
                let n = d.shown.get(i).map_or(0, |&n| n as u64 + d.dropped);
                Cow::Owned(format!("log-{}-{n}", d.generation))
            },
            |s: &State, i| {
                let d = &s.docker;
                let line = d.shown.get(i).and_then(|&n| d.logs.get(n)).map_or("", String::as_str);
                log_line(line)
            },
        );
    rune::col()
        .key("docker-logs")
        .w_full()
        .scroll(ScrollSpec::stick_bottom())
        .on_at_bottom(|s: &mut State, at: bool| s.docker.following = at)
        .child(lines)
}

fn log_line(line: &str) -> El {
    let lower = line.to_ascii_lowercase();
    let ink = if lower.contains("error") || lower.contains("fatal") || lower.contains("panic") {
        p().ssh
    } else if lower.contains("warn") {
        p().warn
    } else {
        p().fg
    };
    row().w_full().h(LOG_H).center_y().child(
        text(line.to_string())
            .font(mono(12.0, 400.0))
            .color(color(ink))
            .max_lines(1),
    )
}

fn details(d: &Docker, c: &Container) -> El {
    let fact = |name: &str, value: El| {
        row()
            .w_full()
            .min_h(22.0)
            .gap(12.0)
            .center_y()
            .child(row().w(84.0).child(label(name, 11.5, p().faint)))
            .child(value.grow(1.0).shrink())
    };
    let detail = d.detail.as_ref().filter(|x| x.id == c.id);
    let stats = d.stats_of(c);
    let mut ports = rune::col().gap(2.0);
    if c.ports.is_empty() {
        ports = ports.child(code("none", 12.0, p().faint));
    }
    for (i, port) in c.ports.iter().enumerate() {
        let shown = match &port.host {
            Some(h) => format!("{h} → {}", port.target),
            None => format!("{} (not published)", port.target),
        };
        let mut r = row().key(format!("docker-port-{i}")).gap(6.0).center_y().child(code(
            shown,
            12.0,
            if port.open.is_some() { p().accent } else { p().dim },
        ));
        if let Some(open) = port.open {
            r = r
                .child(icon(&EXTERNAL, 11.0).color(color(p().faint)))
                .href(format!("http://localhost:{open}"))
                .hover(color(p().hover))
                .radius(4.0);
        }
        ports = ports.child(r);
    }
    let mounts = match detail {
        Some(x) if x.mounts.is_empty() => code("none", 12.0, p().faint),
        Some(x) => rune::col()
            .gap(2.0)
            .children(x.mounts.iter().map(|m| code(m.clone(), 12.0, p().dim).truncate_head())),
        None => code("…", 12.0, p().faint),
    };
    let dash = || code("–", 12.0, p().faint);
    rune::col()
        .key("docker-details")
        .w_full()
        .px(14.0)
        .py(10.0)
        .gap(4.0)
        .scroll(ScrollSpec::default())
        .child(fact("Image", code(c.image.clone(), 12.0, p().fg)))
        .child(fact(
            "Container",
            code(format!("{} · {}", c.name, c.short_id()), 12.0, p().dim),
        ))
        .child(fact(
            "State",
            code(c.line.clone().max_or(c.status.word()), 12.0, p().dim),
        ))
        .child(fact(
            "CPU",
            stats.map_or_else(dash, |s| code(format!("{:.1}%", s.cpu), 12.0, p().fg)),
        ))
        .child(fact(
            "Memory",
            stats.map_or_else(dash, |s| {
                let of = if s.limit > 0 {
                    format!(" of {}", mem(s.limit))
                } else {
                    String::new()
                };
                code(format!("{}{of}", mem(s.mem)), 12.0, p().fg)
            }),
        ))
        .child(fact("Ports", ports))
        .child(fact(
            "Environment",
            detail.map_or_else(dash, |x| code(format!("{} variables", x.env), 12.0, p().dim)),
        ))
        .child(fact("Mounts", mounts))
        .children(
            c.project
                .as_ref()
                .map(|p_| fact("Project", code(p_.clone(), 12.0, p().dim))),
        )
}

trait OrWord {
    fn max_or(self, word: String) -> String;
}

impl OrWord for String {
    /// The string, or `word` when it is empty.
    fn max_or(self, word: String) -> String {
        if self.is_empty() { word } else { self }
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

/// The block the empty states center: an icon, a title, then what to do.
fn notice(glyph: &'static Icon, title: &str, body: &str) -> El {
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

fn centered(block: El) -> El {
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
fn command(key: &str, cmd: &str, run: Option<(&str, bool)>) -> El {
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
                .on_press(move |s: &mut State| super::run_in_pane(s, &cmd)),
        );
    }
    r
}

fn missing() -> El {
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

fn stopped(runtime: Option<Runtime>, host: &str) -> El {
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
                            .on_press(move |s: &mut State| super::start_engine(s, r)),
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

fn check_again() -> El {
    button("docker-check".into(), "Check again", Some("r"), false).on_press(|s: &mut State| s.docker.check_again())
}

fn empty() -> El {
    centered(
        notice(
            &icons::CONTAINER,
            "No containers",
            "The engine runs, with no containers yet. Start some with docker run or docker compose up and they appear here.",
        )
        .child(row().pt(6.0).child(check_again())),
    )
}

fn checking() -> El {
    centered(rune::col().child(label("Asking docker…", 12.0, p().faint)))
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
