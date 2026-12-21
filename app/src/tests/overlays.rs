//! The hub, the palette and the one-modal rule.

use super::*;
use crate::chrome::hub::Page;

fn key(key: Key, cmd: bool, shift: bool) -> KeyEvent {
    KeyEvent {
        key,
        mods: rune::Mods {
            cmd,
            shift,
            ..rune::Mods::default()
        },
    }
}

#[test]
fn the_help_page_toggles_and_its_shortcuts_page_filters() {
    let mut s = init();
    chrome_scene(&mut s);
    assert_eq!(s.run(Action::Help), Outcome::Done);
    assert_eq!(s.hub().map(|h| h.page), Some(Page::Help));
    let rt = frame_with(s);
    assert!(rt.presented("hub").is_some());
    assert!(rt.presented("hub-topic-start").is_some());
    assert!(rt.presented("hub-topic-shell").is_some());
    assert!(rt.presented("hub-doc-keybindings").is_some());
    let mut s = rt.state;
    s.hub_mut().unwrap().query = "osc".into();
    let rt = frame_with(s);
    assert!(rt.presented("hub-topic-shell").is_some());
    assert!(
        rt.presented("hub-topic-start").is_none(),
        "the search keeps matching topics"
    );
    let mut s = rt.state;
    crate::chrome::hub::show(&mut s, Page::Shortcuts);
    let rt = frame_with(s);
    assert!(rt.presented("hub-group-tabs").is_some());
    let mut s = rt.state;
    s.hub_mut().unwrap().query = "check for updates".into();
    let rt = frame_with(s);
    assert!(
        rt.presented("hub-group-no-shortcut-check-for-updates").is_some(),
        "a palette-only action says it has no shortcut"
    );
    let mut s = rt.state;
    s.hub_mut().unwrap().query = "split".into();
    let rt = frame_with(s);
    assert!(rt.presented("hub-group-tabs").is_none());
    assert!(rt.presented("hub-group-panes").is_some());
    let mut s = rt.state;
    s.run(Action::Help);
    assert_eq!(
        s.hub().map(|h| h.page),
        Some(Page::Help),
        "⌘/ from another page shows help"
    );
    s.run(Action::Help);
    assert!(frame_with(s).presented("hub").is_none(), "and again closes it");
}

#[test]
fn the_projects_page_lists_recent_folders_and_keys_walk_it() {
    let mut rt = frame(|s| hub_scene(s, Page::Projects));
    assert!(rt.presented("hub-project-0").is_some());
    assert!(rt.presented("hub-project-5").is_some());
    assert!(rt.presented("hub-update-dot").is_none());
    rt.update(|s, tx| {
        on_key(s, &key(Key::Down, false, false), tx);
        on_key(s, &key(Key::Down, false, false), tx);
        on_key(s, &key(Key::Up, false, false), tx);
        assert_eq!(s.hub().unwrap().selected, 1);
        on_key(s, &key(Key::Text("notes".into()), false, false), tx);
        assert_eq!(s.hub().unwrap().selected, 0, "typing picks the first match");
        let items = crate::chrome::hub::projects_page::items(s);
        assert_eq!(items.len(), 1);
        assert!(items[0].path.ends_with("Documents/notes"));
        on_key(s, &key(Key::Escape, false, false), tx);
        assert!(
            s.hub().is_some_and(|h| h.query.is_empty()),
            "Escape clears the search first"
        );
        on_key(s, &key(Key::Tab, false, false), tx);
        assert_eq!(s.hub().map(|h| h.page), Some(Page::Help));
        on_key(s, &key(Key::Tab, false, true), tx);
        assert_eq!(s.hub().map(|h| h.page), Some(Page::Projects));
        on_key(s, &key(Key::Escape, false, false), tx);
        assert!(s.hub().is_none());
    });
}

#[test]
fn opening_a_project_opens_a_tab_or_a_split_there() {
    let mut rt = frame(|s| hub_scene(s, Page::Projects));
    let tabs = rt.state.tabs.len();
    let first = crate::chrome::hub::projects_page::items(&rt.state)[2].path.clone();
    rt.update(|s, tx| {
        on_key(s, &key(Key::Down, false, false), tx);
        on_key(s, &key(Key::Down, false, false), tx);
        on_key(s, &key(Key::Enter, false, false), tx);
    });
    let s = &rt.state;
    assert!(s.hub().is_none());
    assert_eq!(s.tabs.len(), tabs + 1);
    assert_eq!(s.tabs[s.active].focused().start_in.as_ref(), Some(&first));
    assert_eq!(s.projects.recent[0].path, first, "it moves to the top");
    let panes = s.tabs[s.active].panes.len();
    rt.update(|s, tx| {
        s.run(Action::RecentProjects);
        on_key(s, &key(Key::Down, false, false), tx);
        on_key(s, &key(Key::Enter, true, false), tx);
    });
    let s = &rt.state;
    assert_eq!(s.tabs.len(), tabs + 1, "⌘↩ adds no tab");
    assert_eq!(s.tabs[s.active].panes.len(), panes + 1, "it splits the pane");
}

#[test]
fn only_one_modal_is_open_at_a_time() {
    let modals = |s: &State| (s.settings_open(), s.hub().is_some(), s.picker().is_some());
    let mut rt = frame(chrome_scene);
    rt.update(|s, tx| {
        s.run(Action::Help);
        assert_eq!(modals(s), (false, true, false));
        on_key(s, &key(Key::Command(','), true, false), tx);
        assert_eq!(
            modals(s),
            (true, false, false),
            "⌘, closes the hub, then opens settings"
        );
    });
    let mut s = rt.state;
    s.run(Action::Palette);
    assert_eq!(modals(&s), (false, false, true));
    s.run(Action::Settings);
    assert_eq!(modals(&s), (true, false, false));
    s.run(Action::RecentProjects);
    assert_eq!(modals(&s), (false, true, false));
    s.run(Action::PastePassword);
    assert_eq!(modals(&s), (false, false, true));
}

#[test]
fn the_palette_toggles_and_runs_what_is_picked() {
    let mut s = init();
    s.run(Action::Palette);
    assert_eq!(s.picker().map(|p| p.kind), Some(picker::Kind::Palette));
    s.run(Action::PastePassword);
    assert_eq!(s.picker().map(|p| p.kind), Some(picker::Kind::Passwords));
    s.run(Action::PastePassword);
    assert!(s.picker().is_none(), "the same shortcut closes it");

    s.run(Action::Palette);
    let mut rt = frame_with(s);
    rt.frame(0.016);
    assert!(rt.presented("picker").is_some());
    assert!(rt.presented("picker-item-0").is_some());
    rt.pointer_down(20.0, 300.0);
    rt.frame(0.032);
    rt.pointer_up(20.0, 300.0);
    rt.frame(0.048);
    assert!(rt.state.picker().is_none(), "a press outside closes it");
}

#[test]
fn the_hosts_page_offers_connect_only_where_ssh_answers() {
    let connects = |show_all: bool| {
        let mut state = init();
        crate::scenes::hosts_settings(&mut state, show_all);
        let rt = frame_sized(state, (1200.0, 1400.0));
        assert!(rt.presented("section-ssh-hosts").is_some());
        assert!(rt.presented("section-tailscale-devices").is_some());
        let shown = (0..12).filter(|i| rt.presented(&format!("host-{i}")).is_some()).count();
        let connect = (0..12)
            .filter(|i| rt.presented(&format!("host-{i}-connect")).is_some())
            .count();
        (shown, connect)
    };
    assert_eq!(connects(false), (6, 6), "saved, db-prod, recent, mini and nas");
    assert_eq!(
        connects(true),
        (10, 6),
        "github.com, forge, phone and pi show without Connect"
    );
}
