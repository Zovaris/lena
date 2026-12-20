//! The chrome's presses reach the app as intents and change what they did before.

use super::*;

fn click(rt: &mut Runtime<State>, key: &str) {
    let [x, y, w, h] = rect(rt, key);
    rt.pointer_move(x + w / 2.0, y + h / 2.0);
    rt.pointer_down(x + w / 2.0, y + h / 2.0);
    rt.pointer_up(x + w / 2.0, y + h / 2.0);
    rt.frame(0.0);
}

#[test]
fn a_sidebar_row_selects_its_tab() {
    let mut rt = frame(|s| {
        groups_scene(s);
        s.active = 0;
    });
    click(&mut rt, "tab-1");
    assert_eq!(rt.state.active, 1);
}

#[test]
fn a_group_chevron_collapses_and_expands_it() {
    let mut rt = frame(groups_scene);
    let id = rt.state.tabs[0].group.id;
    let collapsed = |rt: &Runtime<State>| rt.state.groups.get(id).is_some_and(|g| g.collapsed);
    assert!(!collapsed(&rt));
    click(&mut rt, &format!("group-toggle-{id}"));
    assert!(collapsed(&rt));
    click(&mut rt, &format!("group-toggle-{id}"));
    assert!(!collapsed(&rt));
}

#[test]
fn settings_switches_flip_their_setting() {
    let mut state = init();
    state.overlay = crate::app::Overlay::Settings;
    state.section = chrome::settings_view::Section::General;
    let mut rt = frame_sized(state, (1200.0, 1200.0));
    let before = rt.state.settings.update_check;
    click(&mut rt, "update-check");
    assert_eq!(rt.state.settings.update_check, !before);
    click(&mut rt, "settings-nav-terminal");
    assert_eq!(rt.state.section, chrome::settings_view::Section::Terminal);
    let before = rt.state.settings.show_ip;
    click(&mut rt, "show-ip");
    assert_eq!(rt.state.settings.show_ip, !before);
}

#[test]
fn a_status_bar_part_switch_hides_the_part() {
    let mut state = init();
    state.overlay = crate::app::Overlay::Settings;
    state.section = chrome::settings_view::Section::StatusBar;
    let mut rt = frame_with(state);
    let item = crate::settings::Item::ALL[0];
    let before = rt.state.settings.status_items.shows(item);
    click(&mut rt, item.key());
    assert_eq!(rt.state.settings.status_items.shows(item), !before);
}
