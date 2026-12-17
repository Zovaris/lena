//! The tab bar while the sidebar is closed: the tabs beside the macOS window buttons, in the
//! sidebar's order, then a
//! button for a new one, and the top row's buttons at the end. The whole bar moves the window;
//! the tabs and buttons in it keep their presses.

use rune::{Cx, El, el, icon, row, text};

use super::{AFTER_LIGHTS, TOP, activity_mark, icons, kind_icon, label, preview, titlebar, ui};
use crate::State;
use crate::theme::{backdrop, color, p};

const TAB_H: f32 = 28.0;
const TAB_MAX: f32 = 200.0;

pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    let leading = cx.chrome_insets().leading + AFTER_LIGHTS;
    let surface = s.surface();
    let tabs = s.order().into_iter().map(|i| {
        let tab = &s.tabs[i];
        let active = i == s.active;
        let title = label(tab);
        let close = el()
            .key(format!("close-{i}"))
            .w(18.0)
            .h(18.0)
            .radius(4.0)
            .center()
            .hover(color(p().line))
            .group_opacity(0.0, 1.0)
            .label(format!("Close {title}"))
            .on_press(move |s: &mut State, tx: &mut rune::Tx| s.close_or_quit(i, tx))
            .child(icon(&icons::X, 11.0).color(color(p().dim)));
        let mut tab_el = row()
            .key(format!("tab-{i}"))
            .h(TAB_H)
            .max_w(TAB_MAX)
            .shrink()
            .pl(10.0)
            .pr(4.0)
            .gap(7.0)
            .radius(7.0)
            .center_y()
            .hover_group()
            .no_window_drag()
            .label(title.clone())
            .on_press(move |s: &mut State| s.active = i)
            .child(kind_icon(tab, 12.0, active))
            .child(
                text(title)
                    .font(ui(12.0, if active { 500.0 } else { 400.0 }))
                    .color(color(if active { p().fg } else { p().dim }))
                    .max_lines(1)
                    .shrink(),
            )
            .children(activity_mark(tab))
            .child(close);
        if let Some(lines) = preview(tab) {
            tab_el = tab_el.help(lines);
        }
        tab_el = if active {
            tab_el.fill(backdrop(surface))
        } else {
            tab_el.hover(color(p().hover))
        };
        tab_el
    });
    let new_tab = el()
        .key("new-tab")
        .w(24.0)
        .h(24.0)
        .radius(6.0)
        .center()
        .hover(color(p().hover))
        .no_window_drag()
        .label("New tab")
        .help("New tab (⌘T)")
        .on_press(|s: &mut State| s.open_tab())
        .child(icon(&icons::PLUS, 13.0).color(color(p().faint)));
    row()
        .key("tabbar")
        .w_full()
        .h(TOP)
        .fill(backdrop(p().bar))
        .border_sides([0.0, 0.0, 1.0, 0.0], color(p().line))
        .window_drag()
        .center_y()
        .pl(leading)
        .pr(8.0)
        .gap(2.0)
        .children(tabs)
        .child(new_tab)
        .child(el().grow(1.0))
        .child(titlebar::buttons(false))
}
