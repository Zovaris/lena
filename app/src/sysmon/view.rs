//! How the system monitor draws: four cards (CPU with a sparkline per core, memory, network,
//! and the GPU, battery and disk) over the process table. Charts are shapes painted from the
//! history, in the palette's greys with the accent for what is current.

use rune::{Color, El, Icon, Shape, el, icon, row, text};

use super::{Monitor, Ring, Sort};
use crate::State;
use crate::chrome::{icons, mono, ui};
use crate::panes::{PaneId, Rect};
use crate::theme::{Rgb, color, p};

const CARD_H: f32 = 124.0;
const ROW_H: f32 = 20.0;
const GAP: f32 = 10.0;

/// The monitor in pane `id` at `rect` of the body, dimmed with `dim` over it while another pane
/// has focus. A press focuses it.
pub fn view(m: &Monitor, id: PaneId, rect: Rect, dim: Option<Rgb>) -> El {
    let focus = move |s: &mut State| s.tabs[s.active].layout.focus = id;
    let wide = rect[2] >= 620.0;
    let cards = [cpu(m), memory(m), network(m), machine(m)];
    let mut grid = rune::col().w_full().gap(GAP);
    let mut cards = cards.into_iter();
    while let Some(a) = cards.next() {
        grid = if wide {
            let b = cards.next().unwrap_or_else(|| el().grow(1.0));
            grid.child(row().w_full().gap(GAP).child(a).child(b))
        } else {
            grid.child(a)
        };
    }
    let body = rune::col()
        .w_full()
        .h_full()
        .padding(12.0)
        .gap(GAP)
        .clip_rounded(0.0)
        .child(grid)
        .child(table(m, id))
        .children(confirm(m));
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

fn card(key: &'static str, glyph: &'static Icon, title: &str, value: String) -> El {
    rune::col()
        .key(key)
        .grow(1.0)
        .flex_basis(0.0)
        .h(CARD_H)
        .padding(10.0)
        .gap(6.0)
        .radius(8.0)
        .border(1.0, color(p().line))
        .clip_rounded(8.0)
        .child(
            row()
                .w_full()
                .gap(6.0)
                .center_y()
                .child(icon(glyph, 13.0).color(color(p().faint)).icon_stroke_scale(0.875))
                .child(text(title).font(ui(11.0, 600.0)).color(color(p().dim)).grow(1.0))
                .child(text(value).font(mono(12.0, 500.0)).color(color(p().fg)).max_lines(1)),
        )
}

/// A label and its value on one line.
fn fact(glyph: &'static Icon, label: &str, value: String, ink: Rgb) -> El {
    row()
        .w_full()
        .h(16.0)
        .gap(6.0)
        .center_y()
        .child(icon(glyph, 11.0).color(color(p().faint)).icon_stroke_scale(0.875))
        .child(
            text(label)
                .font(ui(10.5, 400.0))
                .color(color(p().faint))
                .max_lines(1)
                .grow(1.0),
        )
        .child(text(value).font(mono(10.5, 400.0)).color(color(ink)).max_lines(1))
}

/// A filled line chart of `ring` scaled to `top`, in `ink`.
fn spark(ring: Option<&Ring>, top: f32, ink: Color) -> El {
    let values: Vec<f32> = ring.map(|r| r.iter().collect()).unwrap_or_default();
    let cap = ring.map_or(super::HISTORY, Ring::capacity);
    el().w_full().grow(1.0).min_h(12.0).shape_with(move |[w, h], _| {
        let mut shape = Shape::new().line([0.0, h - 0.5], [w, h - 0.5], 1.0, rune::LineCap::Butt, color(p().line));
        if values.len() < 2 || top <= 0.0 {
            return shape;
        }
        let step = w / (cap.max(2) - 1) as f32;
        let x0 = w - step * (values.len() - 1) as f32;
        let points: Vec<[f32; 2]> = values
            .iter()
            .enumerate()
            .map(|(i, v)| [x0 + step * i as f32, h - (v / top).clamp(0.0, 1.0) * (h - 1.0)])
            .collect();
        let mut area = points.clone();
        area.push([w, h]);
        area.push([x0, h]);
        shape = shape.fill(area, ink.alpha(0.18));
        shape.stroke(points, 1.25, ink)
    })
}

fn cpu(m: &Monitor) -> El {
    let value = m.sample.as_ref().map_or("–".into(), |s| format!("{:.0}%", s.cpu));
    let accent = color(p().accent);
    let cores = m.cores.iter().enumerate().map(|(i, r)| {
        el().key(format!("core-{i}"))
            .grow(1.0)
            .flex_basis(0.0)
            .h_full()
            .child(spark(Some(r), 100.0, color(p().dim)))
    });
    card("system-cpu", &icons::CPU, "CPU", value)
        .child(spark(m.cpu.as_ref(), 100.0, accent))
        .child(row().w_full().h(22.0).gap(3.0).children(cores))
}

fn memory(m: &Monitor) -> El {
    let mem = m.sample.as_ref().map(|s| s.memory).unwrap_or_default();
    let value = if mem.total > 0 {
        format!("{}/{}", gib(mem.used), gib(mem.total))
    } else {
        "–".into()
    };
    let share = |n: u64| {
        if mem.total == 0 {
            0.0
        } else {
            (n as f32 / mem.total as f32).clamp(0.0, 1.0)
        }
    };
    let (used, cached) = (share(mem.used), share(mem.cached).min(1.0 - share(mem.used)));
    let bar = el().w_full().h(8.0).shape_with(move |[w, h], _| {
        Shape::new()
            .rounded_rect([0.0, 0.0, w, h], 3.0, color(p().line))
            .rounded_rect([0.0, 0.0, w * used, h], 3.0, color(p().accent))
            .rect([w * used, 0.0, w * cached, h], color(p().dim).alpha(0.6))
    });
    let pressure = mem.pressure.map_or("–".into(), |n| format!("{n}%"));
    let ink = if mem.pressure.is_some_and(|n| n >= 70) {
        p().warn
    } else {
        p().dim
    };
    card("system-memory", &icons::MEMORY_STICK, "Memory", value)
        .child(bar)
        .child(fact(&icons::MEMORY_STICK, "Cached", gib(mem.cached), p().dim))
        .child(fact(
            &icons::HARD_DRIVE,
            "Swap",
            format!("{}/{}", gib(mem.swap_used), gib(mem.swap_total)),
            p().dim,
        ))
        .child(fact(&icons::GAUGE, "Pressure", pressure, ink))
}

fn network(m: &Monitor) -> El {
    let (rx, tx) = m.rates;
    let top =
        m.rx.as_ref()
            .map_or(0.0, Ring::max)
            .max(m.tx.as_ref().map_or(0.0, Ring::max))
            .max(1024.0);
    let charts = el()
        .w_full()
        .grow(1.0)
        .child(
            el().absolute(0.0, 0.0)
                .w_full()
                .h_full()
                .child(spark(m.rx.as_ref(), top, color(p().accent))),
        )
        .child(
            el().absolute(0.0, 0.0)
                .w_full()
                .h_full()
                .child(spark(m.tx.as_ref(), top, color(p().dim))),
        );
    card("system-network", &icons::NETWORK, "Network", String::new())
        .child(charts)
        .child(fact(&icons::ARROW_DOWN, "Down", per_second(rx), p().fg))
        .child(fact(&icons::ARROW_UP, "Up", per_second(tx), p().dim))
}

fn machine(m: &Monitor) -> El {
    let s = m.sample.as_ref();
    let gpu = s.and_then(|s| s.gpu).map_or("–".into(), |g| format!("{g:.0}%"));
    let power = s.and_then(|s| s.power);
    let battery = power.map_or("none".into(), |b| {
        format!("{}%{}", b.percent, if b.charging { " charging" } else { "" })
    });
    let low = power.is_some_and(|b| b.percent <= 20 && !b.charging);
    let watts = power.and_then(|b| b.watts).map_or("–".into(), |w| format!("{w:.1} W"));
    let disk = s
        .and_then(|s| s.disk)
        .map_or("–".into(), |d| format!("{} free of {}", gib(d.free), gib(d.total)));
    card("system-machine", &icons::MONITOR, "Machine", String::new())
        .child(fact(&icons::MONITOR, "GPU", gpu, p().dim))
        .child(fact(
            &icons::BATTERY_MEDIUM,
            "Battery",
            battery,
            if low { p().warn } else { p().dim },
        ))
        .child(fact(&icons::ZAP, "Power", watts, p().dim))
        .child(fact(&icons::HARD_DRIVE, "Disk", disk, p().dim))
}

/// Column widths: pid, CPU and memory; the name takes the rest.
const PID_W: f32 = 56.0;
const NUM_W: f32 = 64.0;

fn table(m: &Monitor, id: PaneId) -> El {
    let column = |key: &'static str, label: &'static str, sort: Sort, w: Option<f32>| {
        let on = m.sort == sort;
        let mut cell = row()
            .key(key)
            .h(ROW_H)
            .radius(4.0)
            .center_y()
            .hover(color(p().hover))
            .label(format!("Sort by {label}"))
            .on_press(move |s: &mut State| {
                s.tabs[s.active].layout.focus = id;
                s.monitor.sort = sort;
            })
            .child(
                text(label)
                    .font(ui(10.5, if on { 600.0 } else { 400.0 }))
                    .color(color(if on { p().fg } else { p().faint })),
            );
        cell = match w {
            Some(w) => cell.w(w).justify_end(),
            None => cell.grow(1.0),
        };
        cell
    };
    let filter = if m.filter.is_empty() {
        text("Type to filter").font(ui(10.5, 400.0)).color(color(p().faint))
    } else {
        text(m.filter.clone()).font(mono(10.5, 400.0)).color(color(p().fg))
    };
    let count = m.sample.as_ref().map_or(0, |s| s.procs.len());
    let bar = row()
        .w_full()
        .gap(8.0)
        .center_y()
        .child(text("Processes").font(ui(11.0, 600.0)).color(color(p().dim)))
        .child(text(count.to_string()).font(mono(10.5, 400.0)).color(color(p().faint)))
        .child(el().grow(1.0))
        .child(
            row()
                .key("system-filter")
                .w(200.0)
                .h(ROW_H + 2.0)
                .px(6.0)
                .gap(6.0)
                .radius(5.0)
                .border(1.0, color(p().line))
                .center_y()
                .child(icon(&icons::SEARCH, 11.0).color(color(p().faint)))
                .child(filter.max_lines(1).grow(1.0)),
        );
    let header = row()
        .w_full()
        .px(4.0)
        .gap(4.0)
        .center_y()
        .border_sides([0.0, 0.0, 1.0, 0.0], color(p().line))
        .child(el().w(6.0))
        .child(column("sort-pid", "PID", Sort::Pid, Some(PID_W - 10.0)))
        .child(column("sort-name", "Name", Sort::Name, None).pl(8.0))
        .child(column("sort-cpu", "CPU", Sort::Cpu, Some(NUM_W)))
        .child(column("sort-mem", "Memory", Sort::Mem, Some(NUM_W)));
    let rows = m.rows().into_iter().map(|proc| {
        let pid = proc.pid;
        let selected = m.selected == Some(pid);
        let ours = m.ours.contains(&pid);
        let ink = if ours { p().fg } else { p().dim };
        let mark = el()
            .w(6.0)
            .h(6.0)
            .radius(3.0)
            .fill(if ours { color(p().accent) } else { Color::TRANSPARENT });
        let cell = |s: String, w: f32| {
            row()
                .w(w)
                .justify_end()
                .child(text(s).font(mono(10.5, 400.0)).color(color(ink)))
        };
        row()
            .key(format!("proc-{pid}"))
            .w_full()
            .h(ROW_H)
            .px(4.0)
            .gap(4.0)
            .radius(4.0)
            .center_y()
            .fill(if selected {
                color(p().selection)
            } else {
                Color::TRANSPARENT
            })
            .hover(color(p().hover))
            .on_press(move |s: &mut State| {
                s.tabs[s.active].layout.focus = id;
                s.monitor.selected = Some(pid);
            })
            .child(mark)
            .child(cell(pid.to_string(), PID_W - 10.0))
            .child(
                text(proc.name.clone())
                    .font(ui(11.0, if ours { 500.0 } else { 400.0 }))
                    .color(color(ink))
                    .max_lines(1)
                    .grow(1.0)
                    .shrink()
                    .pl(8.0),
            )
            .child(cell(format!("{:.1}", proc.cpu), NUM_W))
            .child(cell(mib(proc.mem), NUM_W))
    });
    rune::col()
        .key("system-processes")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(6.0)
        .child(bar)
        .child(header)
        .child(
            rune::col()
                .key("system-rows")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(rune::ScrollSpec::default())
                .child(rune::col().w_full().children(rows)),
        )
}

fn confirm(m: &Monitor) -> Option<El> {
    let ending = m.confirm.as_ref()?;
    let (pid, name) = (ending.pid, &ending.name);
    let question = if ending.force {
        format!("{name} ({pid}) is still running. Force quit? Return forces it, Escape keeps it.")
    } else {
        format!("End {name} ({pid})? Return ends it, Escape keeps it.")
    };
    Some(
        row()
            .key("system-confirm")
            .w_full()
            .h(28.0)
            .px(10.0)
            .gap(8.0)
            .radius(6.0)
            .center_y()
            .border(1.0, color(p().warn))
            .child(icon(&icons::X, 12.0).color(color(p().warn)))
            .child(text(question).font(ui(11.0, 500.0)).color(color(p().fg)).max_lines(1)),
    )
}

/// Bytes in GiB with one decimal, as `11.2G`.
pub fn gib(bytes: u64) -> String {
    format!("{:.1}G", bytes as f64 / f64::from(1u32 << 30))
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
    }
}
