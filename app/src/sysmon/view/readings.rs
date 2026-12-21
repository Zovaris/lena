//! The four readings (CPU, memory, network, power) and how they draw: as the strip of columns or the rail.

use super::*;
use crate::chrome::tokens::font;

/// What one of the four readings shows, laid out in the strip or the rail.
pub(super) struct Reading {
    key: &'static str,
    glyph: &'static Icon,
    title: &'static str,
    /// Beside the title, in mono: "10 cores", "24G".
    sub: String,
    headline: String,
    chart: El,
    facts: Vec<Fact>,
}

pub(super) fn readings(m: &Monitor) -> [Reading; 4] {
    [cpu(m), memory(m), network(m), power(m)]
}

pub(super) fn cpu(m: &Monitor) -> Reading {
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
    let mut per = fact(crate::t!("sysmon.cpu.per-core"), String::new());
    per.custom = Some(per_core);
    let gpu = s.and_then(|s| s.gpu).map_or("–".into(), |g| format!("{g:.0}%"));
    Reading {
        key: "system-cpu",
        glyph: &icons::CPU,
        title: "CPU",
        sub: if cores > 0 {
            crate::tn!("sysmon.cpu.cores", cores)
        } else {
            String::new()
        },
        headline: s.map_or("–".into(), |s| format!("{:.0}%", s.cpu)),
        chart: columns(m.cpu.as_ref(), 100.0, CPU_INK),
        facts: vec![per, fact(crate::t!("sysmon.cpu.load"), load), fact("GPU", gpu)],
    }
}

pub(super) fn memory(m: &Monitor) -> Reading {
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
        Some(n) if n < 50 => (crate::t!("sysmon.memory.normal").into(), p().fg),
        Some(n) if n < 70 => (crate::t!("sysmon.memory.elevated").into(), p().fg),
        Some(_) => (crate::t!("sysmon.memory.high").into(), p().warn),
    };
    Reading {
        key: "system-memory",
        glyph: &icons::MEMORY_STICK,
        title: crate::t!("sysmon.memory.title"),
        sub: if mem.total > 0 { gib0(mem.total) } else { String::new() },
        headline: if mem.total > 0 { gib(mem.used) } else { "–".into() },
        chart: bar,
        facts: vec![
            fact(crate::t!("sysmon.memory.apps"), gib(mem.used)),
            fact(crate::t!("sysmon.memory.cached"), gib(mem.cached)),
            fact(
                crate::t!("sysmon.memory.swap"),
                crate::t!(
                    "sysmon.memory.swap-of",
                    used = gib(mem.swap_used),
                    total = gib(mem.swap_total)
                ),
            ),
            fact(crate::t!("sysmon.memory.pressure"), pressure).ink(ink),
        ],
    }
}

pub(super) fn network(m: &Monitor) -> Reading {
    let (rx, tx) = m.rates;
    let peak = m.rx.as_ref().map_or(0.0, Ring::max);
    Reading {
        key: "system-network",
        glyph: &icons::NETWORK,
        title: crate::t!("sysmon.network.title"),
        sub: String::new(),
        headline: per_second(rx).replace(' ', ""),
        chart: columns(m.rx.as_ref(), peak.max(1024.0), NET_INK),
        facts: vec![
            fact(crate::t!("sysmon.network.down"), per_second(rx)),
            fact(crate::t!("sysmon.network.up"), per_second(tx)),
            fact(crate::t!("sysmon.network.peak"), per_second(f64::from(peak))),
        ],
    }
}

pub(super) fn power(m: &Monitor) -> Reading {
    let s = m.sample.as_ref();
    let power = s.and_then(|s| s.power);
    let disk = s.and_then(|s| s.disk);
    let disk_text = disk.map_or("–".into(), |d| {
        crate::t!("sysmon.disk.free-of", free = gib0(d.free), total = gib0(d.total))
    });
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
        let state = if b.charging {
            crate::t!("sysmon.battery.charging", percent = b.percent)
        } else {
            crate::t!("sysmon.battery.on-battery", percent = b.percent)
        };
        facts.push(fact(crate::t!("sysmon.battery.title"), state).ink(if low { p().warn } else { p().fg }));
        facts.push(fact(
            crate::t!("sysmon.power"),
            b.watts.map_or("–".into(), |w| format!("{w:.1} W")),
        ));
    }
    facts.push(fact(crate::t!("sysmon.disk.title"), disk_text));
    Reading {
        key: "system-power",
        glyph: &icons::HARD_DRIVE,
        title: if power.is_some() {
            crate::t!("sysmon.disk.and-power")
        } else {
            crate::t!("sysmon.disk.title")
        },
        sub: String::new(),
        headline,
        chart: bar,
        facts,
    }
}

/// History as columns, newest at the right, scaled to `top`, on a baseline.
pub(super) fn columns(ring: Option<&Ring>, top: f32, ink: Rgb) -> El {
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
pub(super) fn strip(m: &Monitor, w: f32) -> El {
    let facts = if w >= WIDE { 4 } else { 3 };
    let cells: Vec<El> = readings(m)
        .into_iter()
        .map(|r| {
            let header = row()
                .w_full()
                .h(22.0)
                .gap(8.0)
                .center_y()
                .child(
                    text(r.title)
                        .font(ui(font::LABEL, 600.0))
                        .color(color(p().fg))
                        .max_lines(1)
                        .shrink(),
                )
                .child(
                    text(r.sub)
                        .font(mono(font::LABEL, 400.0))
                        .color(color(p().faint))
                        .max_lines(1),
                )
                .child(el().grow(1.0))
                .child(
                    text(r.headline)
                        .font(mono(font::TITLE, 700.0))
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
pub(super) fn rail_view(m: &Monitor) -> El {
    let sections = readings(m).into_iter().map(|r| {
        let header = row()
            .w_full()
            .h(22.0)
            .gap(8.0)
            .center_y()
            .child(icon(r.glyph, 14.0).color(color(p().faint)).icon_stroke_scale(0.875))
            .child(text(r.title).font(ui(font::BODY, 600.0)).color(color(p().fg)).grow(1.0))
            .child(
                text(r.headline)
                    .font(mono(font::LABEL, 400.0))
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
