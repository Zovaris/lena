//! The processes and the listening ports: the table's header, rows and empty states.

use super::*;
use crate::chrome::list;
use crate::chrome::tokens::{font, radius};
use crate::tab::TabId;

/// Where the tables' columns start and end, and how far in from the panel's edge a row's fill
/// sits, as in every other list.
const EDGE: f32 = 14.0;
const INSET: f32 = 6.0;

/// A column header: its label, bold with an arrow while the table sorts by it.
pub(super) fn header(key: &'static str, label: &'static str, on: bool, w: Option<f32>, right: bool) -> El {
    let label_el = text(if on { format!("{label} ↓") } else { label.to_string() })
        .font(ui(font::LABEL, if on { 600.0 } else { 400.0 }))
        .color(color(if on { p().fg } else { p().dim }))
        .max_lines(1);
    let cell = row().key(key).h(28.0).center_y().child(label_el);
    let cell = if right { cell.justify_end() } else { cell };
    match w {
        Some(w) => cell.w(w),
        None => cell.grow(1.0).flex_basis(0.0).min_w(0.0),
    }
}

/// A cell of fixed width with mono text, right-aligned.
pub(super) fn number(v: String, w: f32, ink: Rgb) -> El {
    row()
        .w(w)
        .justify_end()
        .child(text(v).font(mono(font::LABEL, 400.0)).color(color(ink)).max_lines(1))
}

/// The tab that started a process: its icon and title.
pub(super) fn tab_cell(s: &State, tab: Option<TabId>, [glyph_ink, ink]: [Rgb; 2]) -> El {
    let cell = row().grow(1.0).flex_basis(0.0).min_w(0.0).gap(6.0).center_y();
    let Some(t) = tab.and_then(|id| s.tabs.iter().find(|t| t.id == id)) else {
        return cell;
    };
    let glyph = match crate::chrome::kind(t.focused()) {
        Kind::Shell => &icons::SQUARE_TERMINAL,
        Kind::Editor => &icons::FILE_CODE,
        Kind::Agent => &icons::SPARKLES,
        Kind::Docker => &icons::CONTAINER,
        Kind::Ssh => &icons::SERVER,
        Kind::Git => &icons::GIT_BRANCH,
        Kind::System => &icons::GAUGE,
    };
    cell.child(icon(glyph, 13.0).color(color(glyph_ink)).icon_stroke_scale(0.875))
        .child(
            text(crate::chrome::label(t))
                .font(ui(font::LABEL, 400.0))
                .color(color(ink))
                .truncate()
                .shrink(),
        )
}

/// A line in place of rows: why there are none.
pub(super) fn empty(key: &'static str, says: String) -> El {
    row()
        .key(key)
        .w_full()
        .h(40.0)
        .px(14.0)
        .center_y()
        .child(text(says).font(ui(font::LABEL, 400.0)).color(color(p().dim)))
}

pub(super) fn processes(s: &State, id: PaneId, w: f32) -> El {
    let m = &s.monitor;
    let wide = w >= TABLE_WIDE;
    let sort = |sort: Sort| {
        move |s: &mut State| {
            s.tabs[s.active].layout.focus = id;
            s.monitor.sort = sort;
        }
    };
    let head = row()
        .key("system-header")
        .w_full()
        .h(28.0)
        .px(EDGE)
        .gap(12.0)
        .center_y()
        .border_sides([0.0, 0.0, 1.0, 0.0], color(p().line))
        .child(header("sort-pid", "PID", m.sort == Sort::Pid, Some(60.0), true).on_press(sort(Sort::Pid)))
        .child(
            header(
                "sort-name",
                crate::t!("sysmon.col.name"),
                m.sort == Sort::Name,
                None,
                false,
            )
            .grow(1.2)
            .on_press(sort(Sort::Name)),
        )
        .child(header("col-tab", crate::t!("sysmon.col.tab"), false, None, false))
        .children(wide.then(|| header("col-user", crate::t!("sysmon.col.user"), false, Some(84.0), false)))
        .child(header("sort-cpu", "CPU %", m.sort == Sort::Cpu, Some(56.0), true).on_press(sort(Sort::Cpu)))
        .child(el().w(64.0))
        .child(
            header(
                "sort-mem",
                crate::t!("sysmon.col.memory"),
                m.sort == Sort::Mem,
                Some(72.0),
                true,
            )
            .on_press(sort(Sort::Mem)),
        )
        .children(wide.then(|| header("col-time", crate::t!("sysmon.col.cpu-time"), false, Some(72.0), true)));
    let rows: Vec<El> = m
        .rows()
        .into_iter()
        .map(|proc| {
            let pid = proc.pid;
            let selected = m.selected == Some(pid);
            let owner = m.owners.get(&pid).copied();
            let [strong, soft, faint] = [p().fg, p().dim, p().faint].map(|ink| list::ink(selected, ink));
            let hot = proc.cpu > 90.0;
            let share = (proc.cpu / 100.0).clamp(0.0, 1.0);
            let track = if selected {
                color(p().edge).alpha(0.5)
            } else {
                color(p().line)
            };
            let meter = el().w(64.0).h(4.0).shape_with(move |[w, h], _| {
                Shape::new().rounded_rect([0.0, 0.0, w, h], 2.0, track).rounded_rect(
                    [0.0, 0.0, (w * share).max(1.0), h],
                    2.0,
                    color(p().dim),
                )
            });
            let r = row()
                .key(format!("proc-{pid}"))
                .h(ROW_H)
                .mx(INSET)
                .px(EDGE - INSET)
                .radius(radius::MD)
                .gap(12.0)
                .center_y()
                .on_press(move |s: &mut State| {
                    s.tabs[s.active].layout.focus = id;
                    s.monitor.selected = Some(pid);
                })
                .on_double_press(move |s: &mut State| {
                    s.monitor.selected = Some(pid);
                    crate::sysmon::go_to_owner(s);
                })
                .child(number(pid.to_string(), 60.0, faint))
                .child(
                    row().grow(1.2).flex_basis(0.0).min_w(0.0).child(
                        text(proc.name.clone())
                            .font(mono(font::LABEL, 400.0))
                            .color(color(strong))
                            .truncate()
                            .shrink(),
                    ),
                )
                .child(tab_cell(s, owner, [faint, soft]))
                .children(wide.then(|| {
                    row().w(84.0).child(
                        text(proc.user.clone())
                            .font(mono(font::LABEL, 400.0))
                            .color(color(soft))
                            .truncate()
                            .shrink(),
                    )
                }))
                .child(number(
                    format!("{:.1}", proc.cpu),
                    56.0,
                    if hot {
                        list::status_ink(selected, p().warn)
                    } else {
                        strong
                    },
                ))
                .child(meter)
                .child(number(mib(proc.mem), 72.0, strong))
                .children(wide.then(|| number(cpu_time(proc.time), 72.0, soft)));
            list::row_state(r, selected, ROW_H)
        })
        .collect();
    let list = if rows.is_empty() {
        vec![if m.sample.is_none() {
            empty("system-empty", crate::t!("sysmon.empty.sampling").into())
        } else {
            empty("system-empty", crate::t!("sysmon.empty.no-process", filter = m.filter))
        }]
    } else {
        rows
    };
    rune::col()
        .key("system-processes")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(head)
        .child(
            rune::col()
                .key("system-rows")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(rune::ScrollSpec::default())
                .child(rune::col().w_full().children(list)),
        )
}

pub(super) fn ports(s: &State, id: PaneId, w: f32) -> El {
    let m = &s.monitor;
    let wide = w >= TABLE_WIDE;
    let sort = |sort: PortSort| {
        move |s: &mut State| {
            s.tabs[s.active].layout.focus = id;
            s.monitor.port_sort = sort;
        }
    };
    let head = row()
        .key("ports-header")
        .w_full()
        .h(28.0)
        .px(EDGE)
        .gap(12.0)
        .center_y()
        .border_sides([0.0, 0.0, 1.0, 0.0], color(p().line))
        .child(
            header(
                "sort-port",
                crate::t!("sysmon.col.port"),
                m.port_sort == PortSort::Port,
                Some(60.0),
                true,
            )
            .on_press(sort(PortSort::Port)),
        )
        .child(header("col-proto", "", false, Some(32.0), false))
        .children(wide.then(|| header("col-addr", crate::t!("sysmon.col.address"), false, Some(120.0), false)))
        .child(
            header(
                "sort-process",
                crate::t!("sysmon.col.process"),
                m.port_sort == PortSort::Name,
                None,
                false,
            )
            .grow(1.2)
            .on_press(sort(PortSort::Name)),
        )
        .child(header("col-tab", crate::t!("sysmon.col.tab"), false, None, false))
        .child(
            header(
                "sort-ram",
                crate::t!("sysmon.col.memory"),
                m.port_sort == PortSort::Mem,
                Some(72.0),
                true,
            )
            .on_press(sort(PortSort::Mem)),
        )
        .child(el().w(26.0));
    let rows: Vec<El> = m
        .port_rows()
        .into_iter()
        .map(|port| port_row(s, id, port, wide))
        .collect();
    let list = match &m.ports {
        None => vec![empty("ports-empty", crate::t!("sysmon.empty.listing-ports").into())],
        Some(Err(why)) => vec![empty("ports-empty", why.clone())],
        Some(Ok(all)) if all.is_empty() => {
            vec![empty("ports-empty", crate::t!("sysmon.empty.nothing-listening").into())]
        }
        Some(Ok(_)) if rows.is_empty() => vec![empty(
            "ports-empty",
            crate::t!("sysmon.empty.no-port", filter = m.filter),
        )],
        Some(Ok(_)) => rows,
    };
    rune::col()
        .key("system-ports")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(head)
        .child(
            rune::col()
                .key("ports-rows")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(rune::ScrollSpec::default())
                .child(rune::col().w_full().children(list)),
        )
}

pub(super) fn port_row(s: &State, id: PaneId, port: &Port, wide: bool) -> El {
    let m = &s.monitor;
    let key = port.id();
    let selected = m.port_selected == Some(key);
    let [strong, soft, faint] = [p().fg, p().dim, p().faint].map(|ink| list::ink(selected, ink));
    let owner = m.owners.get(&port.pid).copied();
    let url = port.url();
    let web = port.web();
    let number_el = {
        let n = row().w(60.0).justify_end().child(
            text(port.port.to_string())
                .font(mono(font::LABEL, 600.0))
                .color(color(strong))
                .max_lines(1),
        );
        if web {
            let url = url.clone();
            n.label(crate::t!("sysmon.open-url", url = url))
                .help(crate::t!("sysmon.open-url", url = url))
                .on_press(move |_: &mut State, tx: &mut rune::Tx| {
                    let _ = tx.open_url(&url);
                })
        } else {
            n
        }
    };
    let open = web.then(|| {
        let url = url.clone();
        el().key(format!("port-open-{}-{}", port.pid, port.port))
            .w(26.0)
            .h(22.0)
            .radius(radius::MD)
            .center()
            .hover(color(p().hover))
            .label(crate::t!("sysmon.open-url", url = url))
            .help(crate::t!("sysmon.open-url", url = url))
            .on_press(move |_: &mut State, tx: &mut rune::Tx| {
                let _ = tx.open_url(&url);
            })
            .child(
                icon(&icons::EXTERNAL_LINK, 13.0)
                    .color(color(soft))
                    .icon_stroke_scale(0.875),
            )
    });
    let r = row()
        .key(format!("port-{}-{}-{}", port.pid, port.proto.label(), port.port))
        .h(ROW_H)
        .mx(INSET)
        .px(EDGE - INSET)
        .radius(radius::MD)
        .gap(12.0)
        .center_y()
        .on_press(move |s: &mut State| {
            s.tabs[s.active].layout.focus = id;
            s.monitor.port_selected = Some(key);
        })
        .child(number_el)
        .child(
            row().w(32.0).child(
                text(port.proto.label())
                    .font(mono(font::CAPTION, 400.0))
                    .color(color(faint)),
            ),
        )
        .children(wide.then(|| {
            row().w(120.0).child(
                text(port.addr.clone())
                    .font(mono(font::LABEL, 400.0))
                    .color(color(soft))
                    .truncate()
                    .shrink(),
            )
        }))
        .child(
            row()
                .grow(1.2)
                .flex_basis(0.0)
                .min_w(0.0)
                .gap(8.0)
                .center_y()
                .child(
                    text(port.name.clone())
                        .font(mono(font::LABEL, 400.0))
                        .color(color(strong))
                        .truncate()
                        .shrink(),
                )
                .child(
                    text(port.pid.to_string())
                        .font(mono(font::LABEL, 400.0))
                        .color(color(faint)),
                ),
        )
        .child(tab_cell(s, owner, [faint, soft]))
        .child(number(
            if m.sample.is_some() {
                mib(m.mem(port.pid))
            } else {
                "–".into()
            },
            72.0,
            strong,
        ))
        .child(open.unwrap_or_else(|| el().w(26.0)));
    list::row_state(r, selected, ROW_H)
}

// ---- The foot ----
