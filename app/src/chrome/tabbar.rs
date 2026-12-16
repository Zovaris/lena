//! The tab bar: one tab per shell, then a button for a new one. The whole bar moves the window;
//! the tabs and buttons in it keep their presses.

use rune::{Cx, El, el, row, text};

use super::{AFTER_LIGHTS, TOP, font};
use crate::State;
use crate::theme::{BAR, DIM, FAINT, FG, HOVER, LINE, SSH, color};

const TAB_H: f32 = 28.0;
const TAB_MIN: f32 = 120.0;
const TAB_MAX: f32 = 220.0;
const BUTTON: f32 = 20.0;

pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    let leading = cx.chrome_insets().leading + AFTER_LIGHTS;
    let surface = s.surface();
    let tabs = s.tabs.iter().enumerate().map(|(i, tab)| {
        let active = i == s.active;
        let title = tab.title();
        let index = (i < 9).then(|| text(format!("⌘{}", i + 1)).font(font(11.0, 400.0)).color(color(FAINT)));
        let label = text(title.clone())
            .font(font(12.0, if active { 500.0 } else { 400.0 }))
            .color(color(if active { FG } else { DIM }))
            .max_lines(1)
            .grow(1.0)
            .shrink();
        let close = el()
            .key(format!("close-{i}"))
            .w(BUTTON)
            .h(BUTTON)
            .radius(4.0)
            .center()
            .hover(color(LINE))
            .group_opacity(if active { 1.0 } else { 0.0 }, 1.0)
            .label(format!("Close {title}"))
            .on_press(move |s: &mut State, tx: &mut rune::Tx| s.close_or_quit(i, tx))
            .child(text("×").font(font(13.0, 400.0)).color(color(DIM)));
        let mut tab = row()
            .key(format!("tab-{i}"))
            .h(TAB_H)
            .min_w(TAB_MIN)
            .max_w(TAB_MAX)
            .grow(1.0)
            .shrink()
            .pl(10.0)
            .pr(4.0)
            .gap(8.0)
            .radius(6.0)
            .center_y()
            .hover_group()
            .no_window_drag()
            .label(title)
            .on_press(move |s: &mut State| s.active = i)
            .children(index)
            .child(label)
            .child(close);
        tab = if active {
            tab.fill(color(surface))
        } else {
            tab.hover(color(HOVER))
        };
        if tab_on_ssh(s, i) {
            tab = tab.border_sides([2.0, 0.0, 0.0, 0.0], color(SSH));
        }
        tab
    });
    let new_tab = el()
        .key("new-tab")
        .w(24.0)
        .h(24.0)
        .radius(6.0)
        .center()
        .hover(color(HOVER))
        .no_window_drag()
        .label("New tab")
        .on_press(|s: &mut State| s.open_tab())
        .child(text("+").font(font(15.0, 400.0)).color(color(DIM)));
    row()
        .key("tabbar")
        .w_full()
        .h(TOP)
        .fill(color(BAR))
        .border_sides([0.0, 0.0, 1.0, 0.0], color(LINE))
        .window_drag()
        .center_y()
        .pl(leading)
        .pr(8.0)
        .gap(4.0)
        .children(tabs)
        .child(new_tab)
        .child(el().grow(1.0))
}

fn tab_on_ssh(s: &State, i: usize) -> bool {
    s.tabs[i].place.ssh.is_some()
}
