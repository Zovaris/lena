//! The container list on the left and the selected container's logs and details on the right.

use super::*;
use crate::chrome::tokens::{font, radius};

pub(super) fn ready(d: &Docker, id: PaneId, w: f32) -> El {
    let list_w = if w >= 900.0 {
        340.0
    } else {
        (w * 0.42).clamp(200.0, 340.0)
    };
    row().w_full().h_full().child(list(d, id, list_w)).child(detail(d, id))
}

pub(super) fn list(d: &Docker, id: PaneId, w: f32) -> El {
    let num = |s: &str, w: f32| row().w(w).justify_end().child(label(s, font::CAPTION, p().faint));
    let header = row()
        .w_full()
        .h(ROW_H)
        .px(14.0)
        .gap(6.0)
        .center_y()
        .child(label(crate::t!("docker.list.container"), font::CAPTION, p().faint).grow(1.0))
        .child(num(crate::t!("docker.list.port"), 72.0))
        .child(num("CPU", 46.0))
        .child(num(crate::t!("docker.list.mem"), 46.0));
    let mut rows = rune::col().w_full().px(6.0).pb(8.0);
    for g in d.groups() {
        let up = g.items.iter().filter(|&&i| d.containers[i].status.up()).count();
        let key = format!("docker-group-{}", g.project.as_deref().unwrap_or("No project"));
        let name = g
            .project
            .clone()
            .unwrap_or_else(|| crate::t!("docker.list.no-project").into());
        let head = row()
            .key(key)
            .w_full()
            .h(ROW_H + 4.0)
            .px(8.0)
            .pt(4.0)
            .gap(8.0)
            .center_y()
            .child(icon(&LAYERS, 12.0).color(color(p().faint)))
            .child(
                text(name)
                    .font(ui(font::LABEL, 600.0))
                    .color(color(p().fg))
                    .max_lines(1)
                    .shrink(),
            )
            .children(g.here.then(|| {
                el().h(18.0)
                    .px(6.0)
                    .center()
                    .radius(radius::SM)
                    .border(1.0, color(p().line2))
                    .child(label(crate::t!("docker.list.this-folder"), font::CAPTION, p().dim))
            }))
            .child(el().grow(1.0))
            .child(code(format!("{up}/{}", g.items.len()), font::CAPTION, p().faint));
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

pub(super) fn item(d: &Docker, c: &Container, pane: PaneId) -> El {
    let selected = d.selected.as_deref() == Some(c.id.as_str());
    let up = c.status.up();
    let cell = |s: String, w: f32, ink: Rgb| row().w(w).justify_end().child(code(s, font::CAPTION, ink));
    let mut r = row()
        .key(format!("docker-row-{}", c.short_id()))
        .w_full()
        .h(ROW_H)
        .px(8.0)
        .gap(6.0)
        .radius(radius::SM)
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
                .font(mono(font::LABEL, if selected { 600.0 } else { 400.0 }))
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
            r = r.child(code(c.status.word(), font::CAPTION, ink));
        }
    }
    r
}

pub(super) fn detail(d: &Docker, pane: PaneId) -> El {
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
            button(
                "docker-restart".into(),
                crate::t!("docker.action.restart"),
                Some("r"),
                false,
            )
            .on_press(press(|s| {
                let op = s.docker.current().map(|c| crate::docker::Op::Restart(c.id.clone()));
                crate::docker::act(s, op);
            })),
        )
        .child(
            button(
                "docker-toggle".into(),
                if up {
                    crate::t!("docker.action.stop")
                } else {
                    crate::t!("docker.action.start")
                },
                Some("s"),
                false,
            )
            .on_press(press(|s| {
                let op = s.docker.toggle_op();
                crate::docker::act(s, op);
            })),
        )
        .children(up.then(|| {
            button(
                "docker-shell".into(),
                crate::t!("docker.action.shell"),
                Some("⏎"),
                false,
            )
            .on_press(press(crate::docker::shell))
        }));
    let title = row()
        .w_full()
        .gap(8.0)
        .center_y()
        .child(
            text(c.label().to_string())
                .font(mono(font::BODY, 700.0))
                .color(color(p().fg))
                .max_lines(1),
        )
        .child(dot(c.status))
        .child(label(c.status.word(), font::CAPTION, if up { p().dim } else { ink }).shrink())
        .child(el().grow(1.0))
        .child(actions);
    let sub = code(
        format!("{} · {} · {}", c.image, c.name, c.short_id()),
        font::CAPTION,
        p().faint,
    )
    .truncate_head();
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
            .radius(radius::SM)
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
                    .font(ui(font::CAPTION, if on { 600.0 } else { 400.0 }))
                    .color(color(if on { p().fg } else { p().faint })),
            )
    };
    let tabs = row()
        .h(CONTROL_H)
        .padding(2.0)
        .gap(2.0)
        .radius(radius::MD)
        .center_y()
        .border(1.0, color(p().line))
        .child(tab("docker-tab-logs", crate::t!("docker.tab.logs"), Pane::Logs, &LOGS))
        .child(tab(
            "docker-tab-details",
            crate::t!("docker.tab.details"),
            Pane::Details,
            &icons::INFO,
        ));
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

pub(super) fn search(d: &Docker, pane: PaneId) -> El {
    let shown = if d.search.is_empty() && !d.searching {
        label(crate::t!("docker.search.placeholder"), font::CAPTION, p().faint)
    } else {
        code(
            format!("{}{}", d.search, if d.searching { "▏" } else { "" }),
            11.5,
            p().fg,
        )
    };
    let count = (!d.search.is_empty()).then(|| code(format!("{}", d.shown.len()), font::CAPTION, p().faint));
    row()
        .key("docker-search")
        .grow(1.0)
        .min_w(90.0)
        .max_w(220.0)
        .h(CONTROL_H)
        .px(8.0)
        .gap(6.0)
        .radius(radius::MD)
        .center_y()
        .border(1.0, color(if d.searching { p().focus } else { p().line2 }))
        .role("searchbox")
        .label(crate::t!("docker.search.label"))
        .on_press(move |s: &mut State| {
            s.tabs[s.active].layout.focus = pane;
            s.docker.searching = true;
        })
        .child(icon(&icons::SEARCH, 12.0).color(color(p().faint)))
        .child(shown.grow(1.0).shrink())
        .children(count)
}

pub(super) fn following(d: &Docker) -> El {
    row()
        .key("docker-following")
        .gap(6.0)
        .center_y()
        .child(
            el().w(6.0)
                .h(6.0)
                .radius(radius::SM)
                .fill(color(if d.following { p().green } else { p().faint })),
        )
        .child(label(
            if d.following {
                crate::t!("docker.logs.following")
            } else {
                crate::t!("docker.logs.paused")
            },
            11.0,
            p().faint,
        ))
}

/// The log lines that match the search, in rows built only while in sight, kept to the end
/// until the user scrolls up.
pub(super) fn logs(d: &Docker) -> El {
    if d.shown.is_empty() {
        let says = if d.search.is_empty() {
            crate::t!("docker.logs.empty")
        } else {
            crate::t!("docker.logs.no-match")
        };
        return rune::col()
            .w_full()
            .px(14.0)
            .py(10.0)
            .child(label(says, font::LABEL, p().faint));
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

pub(super) fn log_line(line: &str) -> El {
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
            .font(mono(font::LABEL, 400.0))
            .color(color(ink))
            .max_lines(1),
    )
}

pub(super) fn details(d: &Docker, c: &Container) -> El {
    let fact = |name: &str, value: El| {
        row()
            .w_full()
            .min_h(22.0)
            .gap(12.0)
            .center_y()
            .child(row().w(84.0).child(label(name, font::CAPTION, p().faint)))
            .child(value.grow(1.0).shrink())
    };
    let detail = d.detail.as_ref().filter(|x| x.id == c.id);
    let stats = d.stats_of(c);
    let mut ports = rune::col().gap(2.0);
    if c.ports.is_empty() {
        ports = ports.child(code(crate::t!("docker.details.none"), font::LABEL, p().faint));
    }
    for (i, port) in c.ports.iter().enumerate() {
        let shown = match &port.host {
            Some(h) => format!("{h} → {}", port.target),
            None => crate::t!("docker.details.not-published", port = port.target),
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
                .radius(radius::SM);
        }
        ports = ports.child(r);
    }
    let mounts = match detail {
        Some(x) if x.mounts.is_empty() => code(crate::t!("docker.details.none"), font::LABEL, p().faint),
        Some(x) => rune::col().gap(2.0).children(
            x.mounts
                .iter()
                .map(|m| code(m.clone(), font::LABEL, p().dim).truncate_head()),
        ),
        None => code("…", font::LABEL, p().faint),
    };
    let dash = || code("–", font::LABEL, p().faint);
    rune::col()
        .key("docker-details")
        .w_full()
        .px(14.0)
        .py(10.0)
        .gap(4.0)
        .scroll(ScrollSpec::default())
        .child(fact(
            crate::t!("docker.details.image"),
            code(c.image.clone(), font::LABEL, p().fg),
        ))
        .child(fact(
            crate::t!("docker.details.container"),
            code(format!("{} · {}", c.name, c.short_id()), font::LABEL, p().dim),
        ))
        .child(fact(
            crate::t!("docker.details.state"),
            code(c.line.clone().max_or(c.status.word()), font::LABEL, p().dim),
        ))
        .child(fact(
            "CPU",
            stats.map_or_else(dash, |s| code(format!("{:.1}%", s.cpu), font::LABEL, p().fg)),
        ))
        .child(fact(
            crate::t!("docker.details.memory"),
            stats.map_or_else(dash, |s| {
                let shown = if s.limit > 0 {
                    crate::t!("docker.details.memory-of", used = mem(s.mem), limit = mem(s.limit))
                } else {
                    mem(s.mem)
                };
                code(shown, font::LABEL, p().fg)
            }),
        ))
        .child(fact(crate::t!("docker.details.ports"), ports))
        .child(fact(
            crate::t!("docker.details.environment"),
            detail.map_or_else(dash, |x| {
                code(crate::tn!("docker.details.variables", x.env), font::LABEL, p().dim)
            }),
        ))
        .child(fact(crate::t!("docker.details.mounts"), mounts))
        .children(c.project.as_ref().map(|p_| {
            fact(
                crate::t!("docker.details.project"),
                code(p_.clone(), font::LABEL, p().dim),
            )
        }))
}

pub(super) trait OrWord {
    fn max_or(self, word: String) -> String;
}

impl OrWord for String {
    /// The string, or `word` when it is empty.
    fn max_or(self, word: String) -> String {
        if self.is_empty() { word } else { self }
    }
}
