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
mod format;
mod readings;
mod table;
pub use format::*;
use readings::*;
use table::*;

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
