//! Drawing the picker: the list over the terminal, its rows and the footer.

use crate::chrome::tokens::{font, radius};
use rune::{Align, El, Icon, Side, col, el, icon, row, text};

use super::*;
use crate::chrome::{list, ui};

/// The picker over a window `size` points big, centred over the terminal right of `left`, with a clear layer under the top row behind it
/// that closes it when pressed (the window buttons stay clear).
pub fn view<S: Intents>(picker: &Picker, size: (f32, f32), left: f32) -> [El; 2] {
    let scrim = el()
        .key("picker-scrim")
        .anchored_rect([0.0, 0.0, 0.0, 0.0], Side::Right, Align::Start, 0.0)
        .size(size.0, size.1)
        .anchored_margin(0.0)
        // A click outside closes the picker, but the scrim is not a control of its own.
        .role("none")
        .fill(crate::chrome::layer::scrim_color())
        .transition(rune::Transition::opacity())
        .transition_motion(crate::chrome::layer::motion::SCRIM, crate::chrome::layer::motion::EXIT)
        .on_press(|s: &mut S| s.close_picker());
    if picker.kind == Kind::Hosts {
        return super::connect::sheet::<S>(picker, size, left, scrim);
    }
    let (placeholder, glyph): (&str, &'static Icon) = match picker.kind {
        Kind::Projects => (crate::t!("picker.projects"), &icons::FOLDER),
        Kind::Palette => (crate::t!("picker.palette"), &icons::SEARCH),
        Kind::Hosts => (crate::t!("picker.hosts"), &icons::SERVER),
        Kind::Passwords => (crate::t!("picker.passwords"), &icons::KEY_ROUND),
        Kind::Groups => (crate::t!("picker.groups"), &icons::FOLDER),
        Kind::Agents => (crate::t!("picker.agents"), &icons::SPARKLES),
        Kind::Sessions => (crate::t!("picker.sessions"), &icons::SQUARE_TERMINAL),
    };
    let query = if picker.query.is_empty() {
        text(placeholder).font(ui(font::BODY, 400.0)).color(color(p().faint))
    } else {
        text(picker.query.as_str())
            .font(ui(font::BODY, 400.0))
            .color(color(p().fg))
    };
    let field = row()
        .key("picker-query")
        .h(40.0)
        .px(14.0)
        .gap(10.0)
        .center_y()
        .border_sides([0.0, 0.0, 1.0, 0.0], color(p().line))
        .child(
            icon(&icons::SEARCH, 15.0)
                .color(color(p().faint))
                .icon_stroke_scale(0.875),
        )
        .child(
            row()
                .center_y()
                .child(query)
                .child(el().size(1.0, 16.0).fill(color(p().fg))),
        );
    let matches = picker.matches();
    let first = picker.selected.saturating_sub(ROWS - 1);
    let mut list = col().key("picker-list").padding(4.0);
    for (i, item) in matches.iter().enumerate().skip(first).take(ROWS) {
        list = list.child(line::<S>(i, item, i == picker.selected, picker.kind, glyph));
    }
    if matches.is_empty() {
        list = list.child(
            row().h(ROW_H).px(10.0).center_y().child(
                text(match picker.kind {
                    _ if !picker.items.is_empty() => crate::t!("picker.no-matches").into(),
                    Kind::Projects => crate::t!("picker.no-folders", dir = tilde(&codes_dir())),
                    Kind::Hosts => crate::t!("picker.no-hosts").into(),
                    Kind::Passwords => crate::t!("picker.no-passwords").into(),
                    Kind::Sessions => crate::t!("picker.no-sessions").into(),
                    Kind::Groups | Kind::Agents => crate::t!("picker.no-matches").into(),
                    Kind::Palette => crate::t!("picker.no-matches").into(),
                })
                .font(ui(font::BODY, 400.0))
                .color(color(p().faint)),
            ),
        );
    }
    let room = size.0 - left;
    let x = left + ((room - W) / 2.0).max(8.0);
    let panel = col()
        .key("picker")
        .transition(rune::Transition::scale(0.98))
        .transition_motion(crate::chrome::layer::motion::ENTER, crate::chrome::layer::motion::EXIT)
        .anchored_rect([x, crate::chrome::TOP + 48.0, 0.0, 0.0], Side::Right, Align::Start, 0.0)
        .w(W.min(room - 16.0))
        .radius(radius::LG)
        .fill(color(p().bar))
        .border(1.0, color(p().line))
        .shadow(24.0, 64.0, color([0, 0, 0]).alpha(if p().light { 0.18 } else { 0.45 }))
        .clip_rounded(10.0)
        .child(field)
        .child(list)
        .children(footer(picker.kind));
    [scrim, panel]
}

/// What Return does, under the hosts and passwords.
fn footer(kind: Kind) -> Option<El> {
    let hint = match kind {
        Kind::Hosts => crate::t!("picker.hosts-footer"),
        Kind::Passwords => crate::t!("picker.passwords-footer"),
        Kind::Agents => crate::t!("picker.agents-footer"),
        Kind::Projects | Kind::Palette | Kind::Sessions | Kind::Groups => return None,
    };
    Some(
        row()
            .key("picker-footer")
            .h(28.0)
            .px(14.0)
            .center_y()
            .border_sides([1.0, 0.0, 0.0, 0.0], color(p().line))
            .child(text(hint).font(ui(font::CAPTION, 400.0)).color(color(p().faint))),
    )
}

/// Line `i` of the list: an icon but in the palette, the title (with a dot for an online or
/// offline peer), and the path, address or shortcut on the right. A press picks it.
fn line<S: Intents>(i: usize, item: &Item, selected: bool, kind: Kind, glyph: &'static Icon) -> El {
    let ink = if selected { p().fg } else { p().dim };
    let lead = (kind != Kind::Palette).then(|| {
        icon(item.source.map_or(glyph, icons::host), 14.0)
            .color(color(list::ink(selected, p().faint)))
            .icon_stroke_scale(0.875)
    });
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
    let detail = match kind {
        Kind::Projects | Kind::Hosts | Kind::Passwords | Kind::Sessions | Kind::Groups | Kind::Agents => {
            text(item.detail.as_str())
                .font(ui(font::LABEL, 400.0))
                .color(color(list::ink(selected, p().faint)))
                .truncate_head()
                .shrink()
        }
        Kind::Palette => text(item.detail.as_str())
            .font(ui(font::LABEL, 400.0))
            .color(color(list::ink(selected, p().faint))),
    };
    let line = row()
        .key(format!("picker-item-{i}"))
        .h(ROW_H)
        .px(10.0)
        .gap(10.0)
        .center_y()
        .radius(radius::MD)
        .children(lead)
        .child(
            text(item.title.as_str())
                .font(ui(font::BODY, 400.0))
                .color(color(ink))
                .max_lines(1),
        )
        .children(online)
        .child(el().grow(1.0))
        .child(detail)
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
    list::row_state(line, selected, ROW_H)
}
