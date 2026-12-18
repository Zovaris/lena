//! How the system monitor draws. Its readings sit either in a strip of four columns over the
//! table (CPU, memory, network, disk and power, split by hairlines, each with one headline
//! number, a chart and a few rows) or in a rail down its left; the setting `system-layout` and
//! ⌃L choose. Under them, the processes or the listening ports, and one key row at the foot,
//! which turns into the question while a process waits to be ended. Charts are rows of 3-point
//! columns on a baseline, drawn from the history; color only marks what needs a look.

use std::time::Instant;

use rune::{El, Icon, Shape, el, icon, row, text};

use super::ports::{Port, PortSort};
use super::{Monitor, Page, Ring, Sort};
use crate::State;
use crate::chrome::{Kind, icons, mono, ui};
use crate::panes::{PaneId, Rect};
use crate::settings::SystemLayout;
use crate::theme::{Rgb, color, p};

/// The strip's chart height, and the history's column width and gap.
const CHART_H: f32 = 36.0;
const BAR_W: f32 = 3.0;
const BAR_GAP: f32 = 1.0;
/// A row of facts under a chart, and a row of the table.
const FACT_H: f32 = 22.0;
const ROW_H: f32 = 26.0;
/// The key row at the foot.
const KEYS_H: f32 = 28.0;
const RAIL_W: f32 = 304.0;
/// Narrower than this, the strip keeps three rows a column and the table drops its User and
/// CPU time columns.
const WIDE: f32 = 1150.0;
/// Narrower than this, the strip folds into two rows of two.
const NARROW: f32 = 700.0;
/// The table drops its User and CPU time columns under this width.
const TABLE_WIDE: f32 = 860.0;

/// Network history, a step greener than the greys.
const NET_INK: Rgb = [0x6f, 0x8a, 0x76];
/// History of the performance cores and the whole CPU.
const CPU_INK: Rgb = [0x5d, 0x74, 0x82];

/// The monitor in pane `id` at `rect` of the body, dimmed with `dim` over it while another pane
/// has focus. A press focuses it.
pub fn view(s: &State, id: PaneId, rect: Rect, dim: Option<Rgb>) -> El {
    let m = &s.monitor;
    let focus = move |s: &mut State| s.tabs[s.active].layout.focus = id;
    let w = rect[2];
    let rail = s.settings.system_layout == SystemLayout::Rail && w >= RAIL_W + 420.0;
    let table_w = if rail { w - RAIL_W } else { w };
    let table = match m.page {
        Page::Processes => processes(s, id, table_w),
        Page::Ports => ports(s, id, table_w),
    };
    let table = rune::col()
        .key("system-table")
        .grow(1.0)
        .h_full()
        .min_h(0.0)
        .child(toolbar(s, id, rail))
        .child(table);
    let main = if rail {
        row().w_full().grow(1.0).min_h(0.0).child(rail_view(m)).child(table)
    } else {
        rune::col()
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .child(strip(m, w))
            .child(table)
    };
    let body = rune::col()
        .w_full()
        .h_full()
        .fill(color(p().bg))
        .clip_rounded(0.0)
        .child(main)
        .child(foot(m));
    let el = rune::el()
        .key(format!("pane-{id}"))
        .absolute(rect[0], rect[1])
        .size(rect[2], rect[3])
        .clip_rounded(0.0)
        .on_press(focus)
        .child(body);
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

// ---- Readings ----

/// One reading: a label and its value, the value in mono.
struct Fact {
    label: &'static str,
    value: String,
    ink: Rgb,
    /// Drawn in place of the value, as the per-core columns are.
    custom: Option<El>,
}

fn fact(label: &'static str, value: String) -> Fact {
    Fact {
        label,
        value,
        ink: p().fg,
        custom: None,
    }
}

impl Fact {
    fn ink(mut self, ink: Rgb) -> Fact {
        self.ink = ink;
        self
    }

    fn el(self) -> El {
        let value = match self.custom {
            Some(el) => el,
            None => text(self.value)
                .font(mono(12.0, 400.0))
                .color(color(self.ink))
                .max_lines(1),
        };
        row()
            .w_full()
            .h(FACT_H)
            .gap(8.0)
            .center_y()
            .child(
                text(self.label)
                    .font(ui(12.0, 400.0))
                    .color(color(p().dim))
                    .max_lines(1)
                    .grow(1.0)
                    .shrink(),
            )
            .child(value)
    }
}

/// What one of the four readings shows, laid out in the strip or the rail.
struct Reading {
    key: &'static str,
    glyph: &'static Icon,
    title: &'static str,
    /// Beside the title, in mono: "10 cores", "24G".
    sub: String,
    headline: String,
    chart: El,
    facts: Vec<Fact>,
}

fn readings(m: &Monitor) -> [Reading; 4] {
    [cpu(m), memory(m), network(m), power(m)]
}

fn cpu(m: &Monitor) -> Reading {
    let s = m.sample.as_ref();
    let cores = m.cores.len();
    let load = s.map_or("–".into(), |s| {
        format!("{:.2} {:.2} {:.2}", s.load[0], s.load[1], s.load[2])
    });
    let now: Vec<f32> = s.map(|s| s.cores.clone()).unwrap_or_default();
    let per_core = el()
        .w((now.len() as f32 * 7.0).max(1.0))
        .h(14.0)
        .shape_with(move |[_, h], _| {
            let mut shape = Shape::new();
            for (i, v) in now.iter().enumerate() {
                let bh = ((v / 100.0).clamp(0.0, 1.0) * h).max(1.0);
                // The first cores are the performance cores; the rest one step dimmer.
                let ink = if i < now.len() * 4 / 5 { CPU_INK } else { p().focus };
                shape = shape.rect([i as f32 * 7.0, h - bh, 6.0, bh], color(ink));
            }
            shape
        });
    let mut per = fact("Per core", String::new());
    per.custom = Some(per_core);
    let gpu = s.and_then(|s| s.gpu).map_or("–".into(), |g| format!("{g:.0}%"));
    Reading {
        key: "system-cpu",
        glyph: &icons::CPU,
        title: "CPU",
        sub: if cores > 0 {
            format!("{cores} cores")
        } else {
            String::new()
        },
        headline: s.map_or("–".into(), |s| format!("{:.0}%", s.cpu)),
        chart: columns(m.cpu.as_ref(), 100.0, CPU_INK),
        facts: vec![per, fact("Load", load), fact("GPU", gpu)],
    }
}

fn memory(m: &Monitor) -> Reading {
    let mem = m.sample.as_ref().map(|s| s.memory).unwrap_or_default();
    let share = |n: u64| {
        if mem.total == 0 {
            0.0
        } else {
            (n as f32 / mem.total as f32).clamp(0.0, 1.0)
        }
    };
    let (used, cached) = (share(mem.used), share(mem.cached).min(1.0 - share(mem.used)));
    let bar = el()
        .w_full()
        .h(CHART_H)
        .center_y()
        .child(el().w_full().h(8.0).shape_with(move |[w, h], _| {
            Shape::new()
                .rounded_rect([0.0, 0.0, w, h], 2.0, color(p().line2))
                .rounded_rect([0.0, 0.0, w * used, h], 2.0, color(p().accent))
                .rect([w * used, 0.0, w * cached, h], color(p().focus))
        }));
    let (pressure, ink) = match mem.pressure {
        None => ("–".to_string(), p().fg),
        Some(n) if n < 50 => ("normal".into(), p().fg),
        Some(n) if n < 70 => ("elevated".into(), p().fg),
        Some(_) => ("high".into(), p().warn),
    };
    Reading {
        key: "system-memory",
        glyph: &icons::MEMORY_STICK,
        title: "Memory",
        sub: if mem.total > 0 { gib0(mem.total) } else { String::new() },
        headline: if mem.total > 0 { gib(mem.used) } else { "–".into() },
        chart: bar,
        facts: vec![
            fact("Apps", gib(mem.used)),
            fact("Cached", gib(mem.cached)),
            fact("Swap", format!("{} of {}", gib(mem.swap_used), gib(mem.swap_total))),
            fact("Pressure", pressure).ink(ink),
        ],
    }
}

fn network(m: &Monitor) -> Reading {
    let (rx, tx) = m.rates;
    let peak = m.rx.as_ref().map_or(0.0, Ring::max);
    Reading {
        key: "system-network",
        glyph: &icons::NETWORK,
        title: "Network",
        sub: String::new(),
        headline: per_second(rx).replace(' ', ""),
        chart: columns(m.rx.as_ref(), peak.max(1024.0), NET_INK),
        facts: vec![
            fact("Down", per_second(rx)),
            fact("Up", per_second(tx)),
            fact("Peak, last minute", per_second(f64::from(peak))),
        ],
    }
}

fn power(m: &Monitor) -> Reading {
    let s = m.sample.as_ref();
    let power = s.and_then(|s| s.power);
    let disk = s.and_then(|s| s.disk);
    let disk_text = disk.map_or("–".into(), |d| format!("{} free of {}", gib0(d.free), gib0(d.total)));
    // A Mac without a battery: the column is about the disk.
    let (headline, level, low) = match (power, disk) {
        (Some(b), _) => (
            format!("{}%", b.percent),
            f32::from(b.percent) / 100.0,
            b.percent <= 20 && !b.charging,
        ),
        (None, Some(d)) if d.total > 0 => (
            gib0(d.free),
            1.0 - d.free as f32 / d.total as f32,
            d.free * 10 < d.total,
        ),
        _ => ("–".into(), 0.0, false),
    };
    let ink = if low { p().warn } else { p().accent };
    let bar = el()
        .w_full()
        .h(CHART_H)
        .center_y()
        .child(el().w_full().h(8.0).shape_with(move |[w, h], _| {
            Shape::new()
                .rounded_rect([0.0, 0.0, w, h], 2.0, color(p().line2))
                .rounded_rect([0.0, 0.0, w * level.clamp(0.0, 1.0), h], 2.0, color(ink))
        }));
    let mut facts = Vec::new();
    if let Some(b) = power {
        let state = if b.charging { "charging" } else { "on battery" };
        facts.push(fact("Battery", format!("{}% · {state}", b.percent)).ink(if low { p().warn } else { p().fg }));
        facts.push(fact("Power", b.watts.map_or("–".into(), |w| format!("{w:.1} W"))));
    }
    facts.push(fact("Disk", disk_text));
    Reading {
        key: "system-power",
        glyph: &icons::HARD_DRIVE,
        title: if power.is_some() { "Disk and power" } else { "Disk" },
        sub: String::new(),
        headline,
        chart: bar,
        facts,
    }
}

/// History as columns, newest at the right, scaled to `top`, on a baseline.
fn columns(ring: Option<&Ring>, top: f32, ink: Rgb) -> El {
    let values: Vec<f32> = ring.map(|r| r.iter().collect()).unwrap_or_default();
    el().w_full().h(CHART_H).shape_with(move |[w, h], _| {
        let mut shape = Shape::new().rect([0.0, h - 1.0, w, 1.0], color(p().line2));
        if top <= 0.0 {
            return shape;
        }
        let step = BAR_W + BAR_GAP;
        let fits = ((w + BAR_GAP) / step).floor().max(0.0) as usize;
        let shown = &values[values.len().saturating_sub(fits)..];
        let x0 = w - shown.len() as f32 * step + BAR_GAP;
        for (i, v) in shown.iter().enumerate() {
            let bh = ((v / top).clamp(0.0, 1.0) * (h - 2.0)).max(1.0);
            shape = shape.rect([x0 + i as f32 * step, h - 1.0 - bh, BAR_W, bh], color(ink));
        }
        shape
    })
}

/// The four readings across the top, split by hairlines; two rows of two when narrow.
fn strip(m: &Monitor, w: f32) -> El {
    let facts = if w >= WIDE { 4 } else { 3 };
    let cells: Vec<El> = readings(m)
        .into_iter()
        .map(|r| {
            let header = row()
                .w_full()
                .h(22.0)
                .gap(8.0)
                .center_y()
                .child(text(r.title).font(ui(12.0, 600.0)).color(color(p().fg)).max_lines(1))
                .child(text(r.sub).font(mono(12.0, 400.0)).color(color(p().faint)).max_lines(1))
                .child(el().grow(1.0))
                .child(
                    text(r.headline)
                        .font(mono(17.0, 700.0))
                        .color(color(p().fg))
                        .max_lines(1),
                );
            rune::col()
                .key(r.key)
                .grow(1.0)
                .flex_basis(0.0)
                .min_w(0.0)
                .py(12.0)
                .px(16.0)
                .gap(6.0)
                .child(header)
                .child(r.chart)
                .child(
                    rune::col()
                        .w_full()
                        .children(r.facts.into_iter().take(facts).map(Fact::el)),
                )
        })
        .collect();
    let line = || el().w(1.0).h_full().fill(color(p().line));
    let pair = |a: El, b: El| row().w_full().child(a).child(line()).child(b);
    let mut cells = cells.into_iter();
    let (a, b, c, d) = (
        cells.next().unwrap_or_else(el),
        cells.next().unwrap_or_else(el),
        cells.next().unwrap_or_else(el),
        cells.next().unwrap_or_else(el),
    );
    let body = if w < NARROW {
        rune::col()
            .w_full()
            .child(pair(a, b))
            .child(el().w_full().h(1.0).fill(color(p().line)))
            .child(pair(c, d))
    } else {
        row()
            .w_full()
            .child(a)
            .child(line())
            .child(b)
            .child(line())
            .child(c)
            .child(line())
            .child(d)
    };
    rune::col()
        .key("system-strip")
        .w_full()
        .border_sides([0.0, 0.0, 1.0, 0.0], color(p().line))
        .child(body)
}

/// The four readings down a 304-point rail, in the context panel's grammar.
fn rail_view(m: &Monitor) -> El {
    let sections = readings(m).into_iter().map(|r| {
        let header = row()
            .w_full()
            .h(22.0)
            .gap(8.0)
            .center_y()
            .child(icon(r.glyph, 14.0).color(color(p().faint)).icon_stroke_scale(0.875))
            .child(text(r.title).font(ui(13.0, 600.0)).color(color(p().fg)).grow(1.0))
            .child(
                text(r.headline)
                    .font(mono(12.0, 400.0))
                    .color(color(p().fg))
                    .max_lines(1),
            );
        rune::col()
            .key(r.key)
            .w_full()
            .gap(4.0)
            .child(header)
            .child(r.chart)
            .children(r.facts.into_iter().map(Fact::el))
    });
    rune::col()
        .key("system-rail")
        .w(RAIL_W)
        .h_full()
        .px(20.0)
        .py(16.0)
        .gap(22.0)
        .border_sides([0.0, 1.0, 0.0, 0.0], color(p().line))
        .scroll(rune::ScrollSpec::default())
        .children(sections)
}

// ---- The table ----

/// Over the table: the two pages, the layout's button and the filter.
fn toolbar(s: &State, id: PaneId, rail: bool) -> El {
    let m = &s.monitor;
    let count = m.sample.as_ref().map_or(0, |s| s.procs.len());
    let ports = match &m.ports {
        Some(Ok(list)) => list.len().to_string(),
        _ => String::new(),
    };
    let tab = |key: &'static str, label: &'static str, n: String, page: Page| {
        let on = m.page == page;
        let item = row()
            .key(key)
            .h(24.0)
            .px(9.0)
            .gap(6.0)
            .radius(6.0)
            .center_y()
            .role("tab")
            .a11y_selected(on)
            .label(label)
            .on_press(move |s: &mut State| {
                s.tabs[s.active].layout.focus = id;
                s.monitor.show(page);
            })
            .child(
                text(label)
                    .font(ui(12.5, if on { 500.0 } else { 400.0 }))
                    .color(color(if on { p().fg } else { p().dim })),
            )
            .children((!n.is_empty()).then(|| text(n).font(mono(12.0, 400.0)).color(color(p().faint))));
        if on {
            item.fill(color(p().raised))
        } else {
            item.hover(color(p().hover))
        }
    };
    let pages = row()
        .key("system-pages")
        .padding(2.0)
        .gap(2.0)
        .radius(8.0)
        .fill(color(p().bar))
        .border(1.0, color(p().line))
        .child(tab(
            "system-page-processes",
            "Processes",
            count.to_string(),
            Page::Processes,
        ))
        .child(tab("system-page-ports", "Ports", ports, Page::Ports));
    let (glyph, name) = if rail {
        (&icons::LAYOUT_PANEL_TOP, "Readings in a strip (⌃L)")
    } else {
        (&icons::LAYOUT_PANEL_LEFT, "Readings in a rail (⌃L)")
    };
    let layout = el()
        .key("system-layout")
        .w(26.0)
        .h(26.0)
        .radius(6.0)
        .center()
        .hover(color(p().hover))
        .label(name)
        .help(name)
        .on_press(super::toggle_layout)
        .child(icon(glyph, 14.0).color(color(p().dim)).icon_stroke_scale(0.875));
    let filter = if m.filter.is_empty() {
        text("Type to filter").font(ui(12.5, 400.0)).color(color(p().faint))
    } else {
        text(m.filter.clone()).font(mono(12.0, 400.0)).color(color(p().fg))
    };
    row()
        .key("system-toolbar")
        .w_full()
        .h(40.0)
        .px(14.0)
        .gap(8.0)
        .center_y()
        .child(pages)
        .child(el().grow(1.0))
        .child(layout)
        .child(
            row()
                .key("system-filter")
                .w(240.0)
                .h(26.0)
                .px(8.0)
                .gap(6.0)
                .radius(6.0)
                .fill(color(p().bar))
                .border(1.0, color(if m.filter.is_empty() { p().line2 } else { p().focus }))
                .center_y()
                .child(icon(&icons::SEARCH, 13.0).color(color(p().faint)))
                .child(filter.max_lines(1).grow(1.0).shrink()),
        )
}

/// A column header: its label, bold with an arrow while the table sorts by it.
fn header(key: &'static str, label: &'static str, on: bool, w: Option<f32>, right: bool) -> El {
    let label_el = text(if on { format!("{label} ↓") } else { label.to_string() })
        .font(ui(12.0, if on { 600.0 } else { 400.0 }))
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
fn number(v: String, w: f32, ink: Rgb) -> El {
    row()
        .w(w)
        .justify_end()
        .child(text(v).font(mono(12.0, 400.0)).color(color(ink)).max_lines(1))
}

/// The tab that started a process: its icon and title.
fn tab_cell(s: &State, tab: Option<usize>, ink: Rgb) -> El {
    let cell = row().grow(1.0).flex_basis(0.0).min_w(0.0).gap(6.0).center_y();
    let Some(t) = tab.and_then(|i| s.tabs.get(i)) else {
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
    cell.child(icon(glyph, 13.0).color(color(p().faint)).icon_stroke_scale(0.875))
        .child(
            text(crate::chrome::label(t))
                .font(ui(12.5, 400.0))
                .color(color(ink))
                .truncate()
                .shrink(),
        )
}

/// A line in place of rows: why there are none.
fn empty(key: &'static str, says: String) -> El {
    row()
        .key(key)
        .w_full()
        .h(40.0)
        .px(14.0)
        .center_y()
        .child(text(says).font(ui(12.5, 400.0)).color(color(p().dim)))
}

fn processes(s: &State, id: PaneId, w: f32) -> El {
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
        .px(14.0)
        .gap(12.0)
        .center_y()
        .border_sides([0.0, 0.0, 1.0, 0.0], color(p().line))
        .child(header("sort-pid", "PID", m.sort == Sort::Pid, Some(60.0), true).on_press(sort(Sort::Pid)))
        .child(
            header("sort-name", "Name", m.sort == Sort::Name, None, false)
                .grow(1.2)
                .on_press(sort(Sort::Name)),
        )
        .child(header("col-tab", "Tab", false, None, false))
        .children(wide.then(|| header("col-user", "User", false, Some(84.0), false)))
        .child(header("sort-cpu", "CPU %", m.sort == Sort::Cpu, Some(56.0), true).on_press(sort(Sort::Cpu)))
        .child(el().w(64.0))
        .child(header("sort-mem", "Memory", m.sort == Sort::Mem, Some(72.0), true).on_press(sort(Sort::Mem)))
        .children(wide.then(|| header("col-time", "CPU time", false, Some(72.0), true)));
    let rows: Vec<El> = m
        .rows()
        .into_iter()
        .map(|proc| {
            let pid = proc.pid;
            let selected = m.selected == Some(pid);
            let owner = m.owners.get(&pid).copied();
            let (strong, soft, faint) = if selected {
                (p().fg, p().fg, p().dim)
            } else {
                (p().fg, p().dim, p().faint)
            };
            let hot = proc.cpu > 90.0;
            let share = (proc.cpu / 100.0).clamp(0.0, 1.0);
            let track = if selected { p().line2 } else { p().line };
            let meter = el().w(64.0).h(4.0).shape_with(move |[w, h], _| {
                Shape::new()
                    .rounded_rect([0.0, 0.0, w, h], 2.0, color(track))
                    .rounded_rect([0.0, 0.0, (w * share).max(1.0), h], 2.0, color(p().dim))
            });
            let r = row()
                .key(format!("proc-{pid}"))
                .w_full()
                .h(ROW_H)
                .px(14.0)
                .gap(12.0)
                .center_y()
                .on_press(move |s: &mut State| {
                    s.tabs[s.active].layout.focus = id;
                    s.monitor.selected = Some(pid);
                })
                .on_double_press(move |s: &mut State| {
                    s.monitor.selected = Some(pid);
                    super::go_to_owner(s);
                })
                .child(number(pid.to_string(), 60.0, faint))
                .child(
                    row().grow(1.2).flex_basis(0.0).min_w(0.0).child(
                        text(proc.name.clone())
                            .font(mono(12.5, 400.0))
                            .color(color(strong))
                            .truncate()
                            .shrink(),
                    ),
                )
                .child(tab_cell(s, owner, soft))
                .children(wide.then(|| {
                    row().w(84.0).child(
                        text(proc.user.clone())
                            .font(mono(12.0, 400.0))
                            .color(color(soft))
                            .truncate()
                            .shrink(),
                    )
                }))
                .child(number(
                    format!("{:.1}", proc.cpu),
                    56.0,
                    if hot { p().warn } else { strong },
                ))
                .child(meter)
                .child(number(mib(proc.mem), 72.0, strong))
                .children(wide.then(|| number(cpu_time(proc.time), 72.0, soft)));
            if selected {
                r.fill(color(p().raised))
            } else {
                r.hover(color(p().hover))
            }
        })
        .collect();
    let list = if rows.is_empty() {
        vec![if m.sample.is_none() {
            empty("system-empty", "Sampling…".into())
        } else {
            empty("system-empty", format!("No process matches “{}”.", m.filter))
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

fn ports(s: &State, id: PaneId, w: f32) -> El {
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
        .px(14.0)
        .gap(12.0)
        .center_y()
        .border_sides([0.0, 0.0, 1.0, 0.0], color(p().line))
        .child(
            header("sort-port", "Port", m.port_sort == PortSort::Port, Some(60.0), true).on_press(sort(PortSort::Port)),
        )
        .child(header("col-proto", "", false, Some(32.0), false))
        .children(wide.then(|| header("col-addr", "Address", false, Some(120.0), false)))
        .child(
            header("sort-process", "Process", m.port_sort == PortSort::Name, None, false)
                .grow(1.2)
                .on_press(sort(PortSort::Name)),
        )
        .child(header("col-tab", "Tab", false, None, false))
        .child(
            header("sort-ram", "Memory", m.port_sort == PortSort::Mem, Some(72.0), true).on_press(sort(PortSort::Mem)),
        )
        .child(el().w(26.0));
    let rows: Vec<El> = m
        .port_rows()
        .into_iter()
        .map(|port| port_row(s, id, port, wide))
        .collect();
    let list = match &m.ports {
        None => vec![empty("ports-empty", "Listing ports…".into())],
        Some(Err(why)) => vec![empty("ports-empty", why.clone())],
        Some(Ok(all)) if all.is_empty() => vec![empty("ports-empty", "Nothing is listening.".into())],
        Some(Ok(_)) if rows.is_empty() => vec![empty("ports-empty", format!("No port matches “{}”.", m.filter))],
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

fn port_row(s: &State, id: PaneId, port: &Port, wide: bool) -> El {
    let m = &s.monitor;
    let key = port.id();
    let selected = m.port_selected == Some(key);
    let (strong, soft, faint) = if selected {
        (p().fg, p().fg, p().dim)
    } else {
        (p().fg, p().dim, p().faint)
    };
    let owner = m.owners.get(&port.pid).copied();
    let url = port.url();
    let web = port.web();
    let number_el = {
        let n = row().w(60.0).justify_end().child(
            text(port.port.to_string())
                .font(mono(12.5, 600.0))
                .color(color(strong))
                .max_lines(1),
        );
        if web {
            let url = url.clone();
            n.label(format!("Open {url}")).help(format!("Open {url}")).on_press(
                move |_: &mut State, tx: &mut rune::Tx| {
                    let _ = tx.open_url(&url);
                },
            )
        } else {
            n
        }
    };
    let open = web.then(|| {
        let url = url.clone();
        el().key(format!("port-open-{}-{}", port.pid, port.port))
            .w(26.0)
            .h(22.0)
            .radius(6.0)
            .center()
            .hover(color(p().hover))
            .label(format!("Open {url}"))
            .help(format!("Open {url}"))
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
        .w_full()
        .h(ROW_H)
        .px(14.0)
        .gap(12.0)
        .center_y()
        .on_press(move |s: &mut State| {
            s.tabs[s.active].layout.focus = id;
            s.monitor.port_selected = Some(key);
        })
        .child(number_el)
        .child(
            row()
                .w(32.0)
                .child(text(port.proto.label()).font(mono(11.5, 400.0)).color(color(faint))),
        )
        .children(wide.then(|| {
            row().w(120.0).child(
                text(port.addr.clone())
                    .font(mono(12.0, 400.0))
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
                        .font(mono(12.5, 400.0))
                        .color(color(strong))
                        .truncate()
                        .shrink(),
                )
                .child(text(port.pid.to_string()).font(mono(12.0, 400.0)).color(color(faint))),
        )
        .child(tab_cell(s, owner, soft))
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
    if selected {
        r.fill(color(p().raised))
    } else {
        r.hover(color(p().hover))
    }
}

// ---- The foot ----

/// A key cap, mono 11, inside the key row and the buttons.
fn cap(keys: &str, ink: Rgb, fill: Rgb) -> El {
    el().px(5.0)
        .min_w(18.0)
        .h(16.0)
        .center()
        .radius(4.0)
        .fill(color(fill))
        .border(1.0, color(p().line2))
        .child(text(keys.to_string()).font(mono(11.0, 400.0)).color(color(ink)))
}

/// A button: 26 high, its label centred with its key cap after it; the primary one filled.
fn button(key: &'static str, label: &str, keys: &str, primary: bool) -> El {
    let (fill, ink, weight) = if primary {
        (p().accent, p().bar, 600.0)
    } else {
        (p().hover, p().fg, 400.0)
    };
    let b = row()
        .key(key)
        .h(26.0)
        .px(10.0)
        .gap(6.0)
        .radius(6.0)
        .center()
        .fill(color(fill))
        .role("button")
        .label(label.to_string())
        .child(
            text(label.to_string())
                .font(ui(12.5, weight))
                .color(color(ink))
                .max_lines(1),
        )
        .child(cap(keys, if primary { p().bar } else { p().dim }, fill));
    if primary { b } else { b.border(1.0, color(p().line2)) }
}

/// The key row, or, while a process waits to be ended, the question with its buttons.
fn foot(m: &Monitor) -> El {
    let bar = row()
        .key("system-keys")
        .w_full()
        .px(14.0)
        .gap(14.0)
        .center_y()
        .border_sides([1.0, 0.0, 0.0, 0.0], color(p().line));
    if let Some(ending) = &m.confirm {
        let (question, yes) = if ending.force {
            (
                format!("{} ({}) is still running. Force it to quit?", ending.name, ending.pid),
                "Force quit",
            )
        } else {
            (format!("Quit {} ({})?", ending.name, ending.pid), "Quit")
        };
        return bar
            .key("system-confirm")
            .h(40.0)
            .gap(8.0)
            .fill(color(p().attn_bg))
            .child(
                icon(&icons::CIRCLE_X, 14.0)
                    .color(color(p().warn))
                    .icon_stroke_scale(0.875),
            )
            .child(
                text(question)
                    .font(ui(12.5, 500.0))
                    .color(color(p().fg))
                    .truncate()
                    .grow(1.0)
                    .shrink(),
            )
            .child(button("system-keep", "Keep", "esc", false).on_press(|s: &mut State| s.monitor.confirm = None))
            .child(button("system-end", yes, "⏎", true).on_press(|s: &mut State| {
                if let Some((pid, signal)) = s.monitor.confirmed(Instant::now()) {
                    super::end(pid, signal);
                }
            }));
    }
    let hint = |keys: &'static str, label: &'static str| {
        row()
            .gap(6.0)
            .center_y()
            .child(cap(keys, p().dim, p().hover))
            .child(text(label).font(ui(12.0, 400.0)).color(color(p().dim)).max_lines(1))
    };
    let (hints, note) = match m.page {
        Page::Processes => (
            vec![
                hint("↑↓", "move"),
                hint("type", "filter"),
                hint("tab", "sort"),
                hint("⏎", "go to its tab"),
                hint("⌘⌫", "quit process"),
                hint("⌃P", "ports"),
                hint("⌃L", "layout"),
            ],
            "Updates every second",
        ),
        Page::Ports => (
            vec![
                hint("↑↓", "move"),
                hint("type", "filter"),
                hint("tab", "sort"),
                hint("⏎", "open in browser"),
                hint("⌘⌫", "quit its process"),
                hint("⌃P", "processes"),
                hint("⌃L", "layout"),
            ],
            "Your processes, every 2 seconds",
        ),
    };
    bar.h(KEYS_H)
        .clip_rounded(0.0)
        .children(hints)
        .child(el().grow(1.0))
        .child(text(note).font(ui(12.0, 400.0)).color(color(p().faint)).max_lines(1))
}

// ---- Units ----

/// Bytes in GiB with one decimal, as `11.2G`.
pub fn gib(bytes: u64) -> String {
    format!("{:.1}G", bytes as f64 / f64::from(1u32 << 30))
}

/// Bytes in whole GiB, as `994G`.
fn gib0(bytes: u64) -> String {
    format!("{}G", bytes >> 30)
}

/// Bytes in MiB, or GiB past a thousand.
pub fn mib(bytes: u64) -> String {
    let mib = bytes as f64 / f64::from(1u32 << 20);
    if mib >= 1000.0 {
        format!("{:.1}G", mib / 1024.0)
    } else {
        format!("{mib:.0}M")
    }
}

/// CPU time from milliseconds, as `0:42`, `12:31` or `3:12:40`.
pub fn cpu_time(ms: u64) -> String {
    let secs = ms / 1000;
    let (h, m, s) = (secs / 3600, secs / 60 % 60, secs % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

/// A rate in bytes a second, in the largest unit that keeps it under a thousand.
pub fn per_second(rate: f64) -> String {
    let units = ["B/s", "KB/s", "MB/s", "GB/s"];
    let mut v = rate.max(0.0);
    let mut i = 0;
    while v >= 1000.0 && i < units.len() - 1 {
        v /= 1000.0;
        i += 1;
    }
    if i == 0 {
        format!("{v:.0} {}", units[i])
    } else {
        format!("{v:.1} {}", units[i])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_and_rates_read_in_their_largest_unit() {
        assert_eq!(per_second(0.0), "0 B/s");
        assert_eq!(per_second(999.0), "999 B/s");
        assert_eq!(per_second(1_500.0), "1.5 KB/s");
        assert_eq!(per_second(12_300_000.0), "12.3 MB/s");
        assert_eq!(mib(300 << 20), "300M");
        assert_eq!(mib(1450 << 20), "1.4G");
        assert_eq!(gib(24 << 30), "24.0G");
        assert_eq!(gib0(994 << 30), "994G");
    }

    #[test]
    fn cpu_time_reads_as_a_clock() {
        assert_eq!(cpu_time(42_000), "0:42");
        assert_eq!(cpu_time(751_000), "12:31");
        assert_eq!(cpu_time(11_560_000), "3:12:40");
    }
}
