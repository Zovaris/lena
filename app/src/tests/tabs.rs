//! The top tabs and the tab shortcuts.

use super::*;

#[test]
fn many_top_tabs_keep_a_min_width_and_the_active_one_in_view() {
    let rt = frame(tabs_overflow_scene);
    let order = rt.state.order();
    let shown: Vec<usize> = order
        .iter()
        .copied()
        .filter(|i| rt.presented(&format!("tab-{i}")).is_some())
        .collect();
    assert!(shown.len() < order.len(), "some tabs go to the overflow list");
    assert!(shown.contains(&rt.state.active), "the active tab stays in view");
    for i in &shown {
        assert!(rect(&rt, &format!("tab-{i}"))[2] >= chrome::tabbar::TAB_MIN - 0.5);
    }
    let last = rect(&rt, &format!("tab-{}", shown.last().unwrap()));
    let overflow = rect(&rt, "tab-overflow");
    assert!(overflow[0] >= last[0] + last[2], "the overflow button follows the tabs");
    assert!(rect(&rt, "new-tab")[0] >= overflow[0] + overflow[2]);
    assert!(rect(&rt, "settings")[0] + rect(&rt, "settings")[2] <= SIZE.0);
    let zoom = zoom_button();
    let first = rect(&rt, &format!("tab-{}", shown[0]));
    assert!(first[0] >= zoom[0] + zoom[2] + 4.0);
}

#[test]
fn only_the_active_top_tab_keeps_room_for_its_close_button() {
    let rt = frame(tabs_overflow_scene);
    let active = rt.state.active;
    let other = rt
        .state
        .order()
        .into_iter()
        .filter(|&i| i != active && rt.presented(&format!("tab-{i}")).is_some())
        // The longest title, which runs to the end of its tab.
        .max_by_key(|&i| chrome::label(&rt.state.tabs[i]).len())
        .unwrap();
    for i in [active, other] {
        let tab = rect(&rt, &format!("tab-{i}"));
        let close = rect(&rt, &format!("close-{i}"));
        assert!(close[0] + close[2] <= tab[0] + tab[2] + 0.5, "tab {i}: inside its tab");
        assert!(close[0] >= tab[0], "tab {i}");
    }
    let title = |i: usize| {
        rt.elements()
            .into_iter()
            .find(|e| e.path.contains(&format!("tab-{i}")) && e.text.is_some())
            .map(|e| e.visible)
            .unwrap()
    };
    let tab = rect(&rt, &format!("tab-{other}"));
    assert!(
        // An elided title ends on a whole glyph, a few points short of where it may.
        title(other)[0] + title(other)[2] > rect(&rt, &format!("close-{other}"))[0] - 4.0,
        "an inactive title runs under its hidden close button"
    );
    assert!(title(other)[0] + title(other)[2] <= tab[0] + tab[2]);
}

#[test]
fn the_overflow_list_opens_and_picks_a_tab() {
    let mut rt = frame(tabs_overflow_scene);
    let [x, y, w, h] = rect(&rt, "tab-overflow");
    rt.pointer_down(x + w / 2.0, y + h / 2.0);
    rt.pointer_up(x + w / 2.0, y + h / 2.0);
    rt.frame(0.1);
    let first = format!("{:?}", rt.state.tabs[0].id);
    rt.resolve_popup(Some(&first)).expect("the list is open");
    rt.frame(0.2);
    assert_eq!(rt.state.active, 0);
    assert!(rt.presented("tab-0").is_some(), "the picked tab scrolls into view");
}

#[test]
fn a_hidden_close_button_takes_no_press() {
    let mut rt = frame(|s| {
        chrome_scene(s);
        s.sidebar = false;
    });
    let tabs = rt.state.tabs.len();
    let other = rt.state.order().into_iter().find(|&i| i != rt.state.active).unwrap();
    let tab = rect(&rt, &format!("tab-{other}"));
    let (x, y) = (tab[0] + tab[2] - 13.0, tab[1] + tab[3] / 2.0);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.016);
    assert_eq!(
        rt.state.tabs.len(),
        tabs,
        "a press where the hidden button sits keeps the tab"
    );
    assert_eq!(rt.state.active, other, "and picks it");
    let next = rt.state.order().into_iter().find(|&i| i != rt.state.active).unwrap();
    let tab = rect(&rt, &format!("tab-{next}"));
    let (x, y) = (tab[0] + tab[2] - 13.0, tab[1] + tab[3] / 2.0);
    rt.pointer_move(x, y);
    rt.frame(0.1);
    rt.pointer_move(x, y + 0.5);
    rt.frame(0.3);
    rt.frame(0.4);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.45);
    assert_eq!(rt.state.tabs.len(), tabs - 1, "once shown, it closes the tab");
}

#[test]
fn a_crowded_top_tab_shows_its_title_once_in_the_preview_card() {
    let mut rt = frame(tabs_overflow_scene);
    let tab = rect(&rt, &format!("tab-{}", rt.state.active));
    let (x, y) = (tab[0] + 30.0, tab[1] + tab[3] / 2.0);
    rt.pointer_move(x, y);
    rt.frame(0.1);
    for k in 1..30 {
        rt.pointer_move(x, y + (k % 2) as f32 * 0.5);
        rt.frame(0.1 + f64::from(k) * 0.1);
    }
    assert!(rt.presented("hover-card-title").is_some(), "the card shows the title");
    assert_eq!(
        rt.help_tooltip().map(|(tip, _)| tip.to_string()),
        None,
        "no tooltip repeats it"
    );
}

#[test]
fn the_top_tabs_fit_the_room_they_have() {
    use chrome::tabbar::{TAB_MIN, fit};
    assert_eq!(
        fit(&[120.0; 3], &[], 1, 1000.0),
        (0, 3, None),
        "all fit at their own width"
    );
    let (first, shown, widths) = fit(&[150.0; 20], &[], 0, 800.0);
    assert_eq!(first, 0);
    assert!(shown > 1 && shown < 20);
    assert!(widths.unwrap().iter().all(|&w| w >= TAB_MIN));
    let (first, shown, _) = fit(&[150.0; 20], &[], 15, 800.0);
    assert!(first <= 15 && 15 < first + shown, "the active tab is shown");
    let (first, shown, _) = fit(&[150.0; 20], &[], 19, 800.0);
    assert_eq!(first + shown, 20, "the run ends at the last tab");
    assert_eq!(fit(&[150.0; 5], &[], 3, 10.0).1, 1, "at least the active tab");
}

#[test]
fn the_active_tab_keeps_its_title_while_the_others_shrink() {
    use chrome::tabbar::{TAB_MAX, TAB_MIN, fit};
    // Six tabs that would each take 180 points share 800.
    let (first, shown, widths) = fit(&[180.0; 6], &[], 2, 800.0);
    let widths = widths.unwrap();
    assert_eq!((first, shown), (0, 6));
    assert_eq!(widths[2], 180.0, "the active tab is not cut");
    for (i, w) in widths.iter().enumerate().filter(|(i, _)| *i != 2) {
        assert!(*w < 180.0 && *w >= TAB_MIN, "tab {i} shrinks first: {w}");
    }
    // A short title takes no more than it needs, and leaves the rest to the long ones.
    let (_, _, widths) = fit(&[260.0, 100.0, 260.0, 260.0, 260.0], &[], 0, 800.0);
    let widths = widths.unwrap();
    assert_eq!(widths[0], TAB_MAX, "the active tab up to the most a tab takes");
    assert_eq!(widths[1], TAB_MIN);
    assert!(widths[2] > TAB_MIN && widths[2] == widths[4]);
    // Crowded past the overflow button, the active tab still keeps its width.
    let (first, shown, widths) = fit(&[190.0; 20], &[], 12, 800.0);
    assert!(first <= 12 && 12 < first + shown && shown < 20);
    assert_eq!(widths.unwrap()[12 - first], 190.0);
}

#[test]
fn an_agent_tab_keeps_its_title_before_the_active_tab_does() {
    use chrome::tabbar::{TAB_MIN, fit};
    // Four tabs, two of them agents that need 150 points to show their name beside their time.
    let natural = [180.0, 200.0, 200.0, 180.0];
    let mins = [TAB_MIN, 150.0, 150.0, TAB_MIN];
    let (first, shown, widths) = fit(&natural, &mins, 0, 560.0);
    let widths = widths.unwrap();
    assert_eq!((first, shown), (0, 4), "they all still fit");
    assert!(
        widths[1] >= 150.0 && widths[2] >= 150.0,
        "the agents keep their names: {widths:?}"
    );
    assert!(
        widths[0] < 180.0 && widths[0] >= TAB_MIN,
        "the active tab gave up its width: {widths:?}"
    );
    let total: f32 = widths.iter().sum::<f32>() + 3.0 * 2.0;
    assert!(total <= 560.0 + 0.01, "{total}");
}

#[test]
fn tabs_with_the_same_title_add_their_folder() {
    let mut s = init();
    tabs_overflow_scene(&mut s);
    let titles = chrome::tabbar::titles(&s);
    assert!(titles.contains(&"claude · terminal".to_string()), "{titles:?}");
    assert!(titles.contains(&"claude · api".to_string()), "{titles:?}");
    // Twins in the same folder (the two shells, whatever the shell is) have nothing to add.
    assert_eq!(titles[0], titles[titles.len() / 2], "{titles:?}");
    assert!(!titles[0].contains(" · "), "{titles:?}");
}

#[test]
fn shortcuts_switch_open_and_wrap_tabs() {
    let mut s = init();
    chrome_scene(&mut s);
    s.tabs.truncate(3);
    assert_eq!(s.run(Action::ToggleSidebar), Outcome::Done);
    assert!(!s.sidebar);
    s.run(Action::LastTab);
    assert_eq!(s.active, 2);
    s.run(Action::NextTab);
    assert_eq!(s.active, 0);
    s.run(Action::PrevTab);
    assert_eq!(s.active, 2);
    s.run(Action::GoToTab(1));
    assert_eq!(s.active, 1);
    s.run(Action::GoToTab(7));
    assert_eq!(s.active, 2, "a tab past the last goes to the last");
    s.run(Action::GoToTab(1));
    s.run(Action::NewTab);
    assert_eq!((s.tabs.len(), s.active), (4, 2));
    s.run(Action::ClosePane);
    assert_eq!((s.tabs.len(), s.active), (3, 2));
    assert_eq!(s.run(Action::Copy), Outcome::Unhandled, "nothing selected to copy");
    assert_eq!(s.run(Action::ClosePane), Outcome::Done);
    assert_eq!(s.run(Action::ClosePane), Outcome::Done);
    assert_eq!((s.tabs.len(), s.active), (1, 0));
    assert_eq!(s.run(Action::ClosePane), Outcome::Quit);
}

#[test]
fn tab_shortcuts_follow_the_shown_order() {
    let mut s = init();
    interleaved(&mut s);
    assert_eq!(s.order(), [0, 1, 2, 6, 3, 4, 5]);
    s.run(Action::GoToTab(3));
    assert_eq!(s.active, 6);
    s.run(Action::NextTab);
    assert_eq!(s.active, 3);
    s.run(Action::PrevTab);
    s.run(Action::PrevTab);
    assert_eq!(s.active, 2);
    s.run(Action::LastTab);
    assert_eq!(s.active, 5);
    s.run(Action::NextTab);
    assert_eq!(s.active, 0);
    s.settings.group_tabs = false;
    s.run(Action::GoToTab(3));
    assert_eq!(s.active, 3);
}

#[test]
fn the_top_tabs_show_the_sidebar_order() {
    let open = frame(interleaved);
    let closed = frame(|s| {
        interleaved(s);
        s.sidebar = false;
    });
    let order = open.state.order();
    for pair in order.windows(2) {
        let (a, b) = (format!("tab-{}", pair[0]), format!("tab-{}", pair[1]));
        assert!(rect(&open, &a)[1] < rect(&open, &b)[1], "{a} above {b}");
        // The row may leave its last tabs to the overflow menu.
        if let (Some(ra), Some(rb)) = (closed.presented(&a), closed.presented(&b)) {
            assert!(ra.0[0] < rb.0[0], "{a} left of {b}");
        }
    }
}
