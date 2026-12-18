use super::*;
use crate::panes::Split;

fn sample() -> Saved {
    let mut layout = Layout::default();
    layout.split(Split::Right);
    layout.split(Split::Down);
    layout.focus = 1;
    let mut drawer = Layout::default();
    drawer.split_root(Split::Down, 0.3);
    drawer.hidden = Some(1);
    Saved {
        active: 1,
        tabs: vec![
            SavedTab {
                layout,
                drawer: None,
                panes: vec![
                    SavedPane {
                        id: 0,
                        session: Some(7),
                        kind: PaneKind::Shell,
                        cwd: Some("/Users/me/My Projects/ñ".into()),
                        argv: Vec::new(),
                    },
                    SavedPane {
                        id: 1,
                        session: None,
                        kind: PaneKind::Tool(Tool::PullRequests),
                        cwd: None,
                        argv: vec![
                            "/bin/zsh".into(),
                            "-lc".into(),
                            "echo 'a b' %; exit".into(),
                            String::new(),
                        ],
                    },
                    SavedPane {
                        id: 2,
                        session: Some(9),
                        kind: PaneKind::Tool(Tool::GitView),
                        cwd: Some("/tmp".into()),
                        argv: Vec::new(),
                    },
                ],
                group: Some(1),
            },
            SavedTab {
                layout: drawer,
                drawer: Some((1, 0)),
                panes: vec![
                    SavedPane {
                        id: 0,
                        session: Some(10),
                        kind: PaneKind::Shell,
                        cwd: None,
                        argv: Vec::new(),
                    },
                    SavedPane {
                        id: 1,
                        session: Some(11),
                        kind: PaneKind::Shell,
                        cwd: None,
                        argv: Vec::new(),
                    },
                ],
                group: Some(0),
            },
        ],
        groups: vec![
            SavedGroup {
                name: "My notes".into(),
                origin: None,
                collapsed: true,
            },
            SavedGroup {
                name: "app".into(),
                origin: Some(Origin::Repo("/Users/me/My Projects/app".into())),
                collapsed: false,
            },
        ],
    }
}

#[test]
fn a_layout_survives_saving_and_loading() {
    let saved = sample();
    let text = saved.encode();
    assert_eq!(Saved::decode(&text), Some(saved.clone()));
    let dir = std::env::temp_dir().join(format!("terminal-layout-{}", std::process::id()));
    let path = dir.join("layout");
    save(&path, &saved).unwrap();
    assert_eq!(take(&path), Some(saved), "read back once");
    assert_eq!(take(&path), None, "and only once");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn restored_tabs_keep_their_splits_focus_and_sessions() {
    let tabs = sample().into_tabs((80, 24), 1000);
    assert_eq!(tabs.len(), 2);
    assert_eq!(tabs[0].layout.ids(), vec![0, 1, 2]);
    assert_eq!(tabs[0].layout.focus, 1);
    assert_eq!(tabs[0].panes[0].session, Some(7));
    assert_eq!(tabs[1].drawer(), Some((1, 0)));
    assert_eq!(tabs[1].layout.hidden, Some(1));
    let again = Saved::of(&tabs, 1);
    let mut expected = sample();
    // A pane that never started has no folder of its own but the one it starts in.
    for (a, b) in again.tabs.iter().zip(&mut expected.tabs) {
        assert_eq!(a.layout, b.layout);
        assert_eq!(
            a.panes.iter().map(|p| p.session).collect::<Vec<_>>(),
            b.panes.iter().map(|p| p.session).collect::<Vec<_>>()
        );
    }
}

#[test]
fn restored_tabs_go_back_to_their_groups() {
    let saved = sample();
    let (groups, members) = (saved.groups.clone(), saved.members());
    let mut tabs = saved.into_tabs((80, 24), 1000);
    let mut g = Groups::default();
    g.restore(groups.clone(), &mut tabs, &members);
    let names: Vec<&str> = g.list().iter().map(|g| g.name.as_str()).collect();
    assert_eq!(names, ["My notes", "app"], "in their saved order");
    assert_eq!(g.get(tabs[0].group.id).map(|g| g.name.as_str()), Some("app"));
    assert!(g.get(tabs[1].group.id).is_some_and(|g| g.collapsed));
    let again = Saved::of(&tabs, 1).with_groups(&g, &tabs);
    assert_eq!((again.members(), again.groups), (members, groups));
}

#[test]
fn a_damaged_layout_is_ignored() {
    let text = sample().encode();
    assert_eq!(Saved::decode(""), None);
    assert_eq!(
        Saved::decode(&text.replace("terminal-layout 1", "terminal-layout 9")),
        None
    );
    assert_eq!(
        Saved::decode(&text.replace("pane 2 ", "pane 5 ")),
        None,
        "a pane outside the tree"
    );
    assert_eq!(Saved::decode(&text.replace("active 1", "active 5")), None);
    assert_eq!(Saved::decode(&text.replace("L0", "L0 L0")), None);
    let cut = &text[..text.len() / 2];
    assert!(Saved::decode(cut).is_none_or(|s| s.tabs.len() <= 2));
}
