//! Drawing the Connect sheet (⇧⌘H): the search field, the source chips with their counts, the
//! hosts in two lines (name over `user@host:port`) and, beside them, a preview of what Lena knows
//! of the selected host. Return opens a tab, ⌘Return a split, Tab moves between the chips and
//! Escape closes.

use crate::chrome::tokens::{font, radius};
use rune::{Align, El, Side, col, el, icon, row, text};

use super::*;
use crate::chrome::{mono, ui};

/// Width of the sheet.
const SHEET_W: f32 = 720.0;
/// Width of the preview.
const PREVIEW_W: f32 = 250.0;
/// Height of a host's row.
const HOST_H: f32 = 44.0;
/// The most rows shown at once.
const HOST_ROWS: usize = 8;

/// The chrome's accent: the selection, the chosen chip and the focus.
fn accent() -> rune::Color {
    color(crate::theme::chrome().brand)
}

/// The sheet over a window `size` points big, centred over the terminal right of `left`.
pub fn sheet<S: Intents>(picker: &Picker, size: (f32, f32), left: f32, scrim: El) -> [El; 2] {
    let query = if picker.query.is_empty() {
        text(crate::t!("connect.search"))
            .font(ui(font::BODY, 400.0))
            .color(color(p().faint))
    } else {
        text(picker.query.as_str())
            .font(ui(font::BODY, 400.0))
            .color(color(p().fg))
    };
    let field = row()
        .key("picker-query")
        .h(42.0)
        .px(14.0)
        .gap(10.0)
        .center_y()
        .child(
            icon(&icons::SEARCH, 15.0)
                .color(color(p().faint))
                .icon_stroke_scale(0.875),
        )
        .child(row().center_y().child(query).child(el().size(1.0, 16.0).fill(accent())));
    let chips = row()
        .key("connect-chips")
        .px(12.0)
        .pb(10.0)
        .gap(6.0)
        .border_sides([0.0, 0.0, 1.0, 0.0], color(p().line))
        .children(Chip::ALL.iter().enumerate().map(|(i, &c)| chip::<S>(i, c, picker)));
    let matches = picker.matches();
    let selected = matches.get(picker.selected).copied();
    let first = picker.selected.saturating_sub(HOST_ROWS - 1);
    let mut list = col().key("picker-list").padding(6.0).gap(2.0).grow(1.0).min_w(0.0);
    for (i, item) in matches.iter().enumerate().skip(first).take(HOST_ROWS) {
        list = list.child(host_row::<S>(i, item, i == picker.selected));
    }
    if matches.is_empty() {
        let why = if picker.items.is_empty() {
            crate::t!("picker.no-hosts")
        } else {
            crate::t!("picker.no-matches")
        };
        list = list.child(
            row()
                .h(HOST_H)
                .px(10.0)
                .center_y()
                .child(text(why).font(ui(font::BODY, 400.0)).color(color(p().faint))),
        );
    }
    let body = row()
        .key("connect-body")
        .w_full()
        .min_h(HOST_H * 4.0 + 12.0)
        .child(list)
        .child(preview(selected));
    let room = size.0 - left;
    let x = left + ((room - SHEET_W) / 2.0).max(8.0);
    let panel = col()
        .key("picker")
        .transition(rune::Transition::scale(0.98))
        .transition_motion(crate::chrome::layer::motion::ENTER, crate::chrome::layer::motion::EXIT)
        .anchored_rect([x, crate::chrome::TOP + 48.0, 0.0, 0.0], Side::Right, Align::Start, 0.0)
        .w(SHEET_W.min(room - 16.0))
        .radius(radius::LG)
        .fill(color(p().bar))
        .border(1.0, color(p().line))
        .shadow(24.0, 64.0, color([0, 0, 0]).alpha(if p().light { 0.18 } else { 0.45 }))
        .clip_rounded(10.0)
        .role("dialog")
        .label(crate::t!("connect.title"))
        .child(field)
        .child(chips)
        .child(body)
        .child(footer());
    [scrim, panel]
}

/// Chip `i`: a source and how many hosts it holds; the chosen one is outlined in the accent.
fn chip<S: Intents>(i: usize, c: Chip, picker: &Picker) -> El {
    let on = picker.chip == c;
    let label = format!("{} {}", c.label(), picker.count(c));
    let chip = row()
        .key(format!("connect-chip-{i}"))
        .h(24.0)
        .px(10.0)
        .radius(radius::LG)
        .center_y()
        .role("tab")
        .checked(on)
        .label(label.clone())
        .hover(color(p().hover))
        .border(1.0, if on { accent() } else { color(p().line) })
        .child(
            text(label)
                .font(ui(font::LABEL, if on { 600.0 } else { 400.0 }))
                .color(color(if on { p().fg } else { p().dim })),
        )
        .on_press(move |s: &mut S| {
            if let Some(picker) = s.picker() {
                picker.chip = c;
                picker.selected = 0;
            }
        });
    if on { chip.fill(accent().alpha(0.14)) } else { chip }
}

/// Host row `i`: its source icon, name in bold with a pin and an online dot, and its
/// `user@host:port` in mono under it. The selected row is filled and ringed in the accent; a
/// press picks it.
fn host_row<S: Intents>(i: usize, item: &Item, selected: bool) -> El {
    let pinned = item.card.as_ref().is_some_and(|c| c.pinned);
    let online = item.online.map(|on| {
        let dot = el()
            .key(format!("picker-online-{i}"))
            .size(6.0, 6.0)
            .radius(radius::pill(6.0));
        if on {
            dot.fill(color(p().dim)).label(crate::t!("picker.online"))
        } else {
            dot.border(1.0, color(p().faint)).label(crate::t!("picker.offline"))
        }
    });
    let line = row()
        .key(format!("picker-item-{i}"))
        .h(HOST_H)
        .px(10.0)
        .gap(10.0)
        .center_y()
        .radius(radius::MD)
        .hover(color(p().hover))
        .role("option")
        .checked(selected)
        .label(item.title.clone())
        .children(item.source.map(|k| {
            icon(icons::host(k), 15.0)
                .color(color(if selected { p().dim } else { p().faint }))
                .icon_stroke_scale(0.875)
        }))
        .child(
            col()
                .gap(2.0)
                .min_w(0.0)
                .shrink()
                .child(
                    row()
                        .gap(6.0)
                        .center_y()
                        .child(
                            text(item.title.as_str())
                                .font(ui(font::BODY, 600.0))
                                .color(color(if selected { p().fg } else { p().dim }))
                                .max_lines(1),
                        )
                        .children(pinned.then(|| {
                            icon(&icons::PIN, 11.0)
                                .key(format!("picker-pinned-{i}"))
                                .color(accent())
                                .label(crate::t!("connect.pinned"))
                        }))
                        .children(online),
                )
                .child(
                    text(item.detail.as_str())
                        .font(mono(font::CAPTION, 400.0))
                        .color(color(p().faint))
                        .truncate_head()
                        .shrink(),
                ),
        )
        .on_press(move |s: &mut S, tx: &mut rune::Tx| {
            if let Some(picker) = s.picker() {
                picker.selected = i;
                let ev = KeyEvent {
                    key: Key::Enter,
                    mods: rune::Mods::default(),
                };
                let response = picker.on_key(&ev);
                s.respond(response, tx);
            }
        });
    if selected {
        line.fill(color(p().hover)).border(1.0, accent())
    } else {
        line
    }
}

/// What Lena knows of the selected host: its name and address, then each fact.
fn preview(item: Option<&Item>) -> El {
    let pane = col()
        .key("connect-preview")
        .w(PREVIEW_W)
        .padding(14.0)
        .gap(10.0)
        .border_sides([0.0, 0.0, 0.0, 1.0], color(p().line));
    let Some(item) = item else { return pane };
    let facts = item.card.as_ref().map(|c| c.facts.clone()).unwrap_or_default();
    pane.child(
        col()
            .gap(3.0)
            .child(
                text(item.title.as_str())
                    .font(ui(font::BODY, 600.0))
                    .color(color(p().fg))
                    .max_lines(1),
            )
            .child(
                text(item.detail.as_str())
                    .font(mono(font::CAPTION, 400.0))
                    .color(color(p().dim))
                    .truncate_head(),
            ),
    )
    .children(facts.into_iter().enumerate().map(|(i, (label, value))| {
        row()
            .key(format!("connect-fact-{i}"))
            .w_full()
            .gap(8.0)
            .child(
                text(label)
                    .font(ui(font::CAPTION, 400.0))
                    .color(color(p().faint))
                    .w(92.0),
            )
            .child(
                text(value)
                    .font(ui(font::CAPTION, 400.0))
                    .color(color(p().dim))
                    .truncate_head()
                    .shrink(),
            )
    }))
}

/// The keys the sheet answers.
fn footer() -> El {
    row()
        .key("picker-footer")
        .h(28.0)
        .px(14.0)
        .center_y()
        .border_sides([1.0, 0.0, 0.0, 0.0], color(p().line))
        .child(
            text(crate::t!("connect.footer"))
                .font(ui(font::CAPTION, 400.0))
                .color(color(p().faint)),
        )
}
