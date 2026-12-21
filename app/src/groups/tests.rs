use super::*;
use crate::State;
use crate::probe::{Git, Place};
use rune::Tx;

fn tab(cwd: &str, repo: Option<&str>, ssh: Option<&str>) -> Tab {
    let mut tab = Tab::new(Vec::new(), None, (10, 2));
    tab.place = Place {
        cwd: Some(PathBuf::from(cwd)),
        ssh: ssh.map(Into::into),
        git: repo.map(|root| Git {
            branch: "main".into(),
            dirty: false,
            changed: 0,
            untracked: 0,
            root: PathBuf::from(root),
            repo: "app".into(),
            worktree: None,
            ahead_behind: None,
            pr: None,
        }),
        ..Place::default()
    };
    tab
}

fn names(g: &Groups, tabs: &[Tab]) -> Vec<(String, Vec<usize>)> {
    g.arrange(tabs)
        .into_iter()
        .map(|(id, ids)| (g.get(id).map_or("?".into(), |g| g.name.clone()), ids))
        .collect()
}

#[test]
fn tabs_join_their_project_when_they_open() {
    let mut tabs = vec![
        tab("/src/app", Some("/src/app"), None),
        tab("/tmp", None, None),
        tab("/src/app/ui", Some("/src/app"), None),
        tab("/src/app", Some("/src/app"), Some("web-1")),
    ];
    let mut g = Groups::default();
    assert!(g.sync(&mut tabs));
    assert_eq!(
        names(&g, &tabs),
        [
            ("app".into(), vec![0, 2]),
            ("Home".into(), vec![1]),
            ("web-1".into(), vec![3])
        ]
    );
    assert_eq!(g.order(&tabs, true), [0, 2, 1, 3]);
    assert_eq!(g.order(&tabs, false), [0, 1, 2, 3]);
}

#[test]
fn a_shell_moves_its_tab_at_a_prompt_unless_the_user_grouped_it() {
    let mut tabs = vec![tab("/src/app", Some("/src/app"), None), tab("/tmp", None, None)];
    let mut g = Groups::default();
    g.sync(&mut tabs);
    tabs[1].place = tab("/src/app/ui", Some("/src/app"), None).place.clone();
    tabs[1].set_activity(crate::activity::Activity {
        running: true,
        ..Default::default()
    });
    assert!(!g.sync(&mut tabs), "not while a command runs");
    tabs[1].set_activity(crate::activity::Activity::default());
    assert!(g.sync(&mut tabs), "at the prompt");
    assert_eq!(names(&g, &tabs), [("app".into(), vec![0, 1])], "Home went empty");
    let own = g.add("Mine".into(), None, None);
    tabs[1].group.id = own;
    tabs[1].place = tab("/tmp", None, None).place.clone();
    g.sync(&mut tabs);
    assert_eq!(tabs[1].group.id, own, "a group of the user's keeps its tabs");
}

#[test]
fn home_and_hosts_come_after_the_repositories() {
    let mut tabs = vec![
        tab("/tmp", None, None),
        tab("/src/app", Some("/src/app"), Some("web-1")),
        tab("/src/app", Some("/src/app"), None),
    ];
    let mut g = Groups::default();
    g.sync(&mut tabs);
    let order: Vec<String> = names(&g, &tabs).into_iter().map(|(n, _)| n).collect();
    assert_eq!(order, ["app", "Home", "web-1"]);
}

#[test]
fn empty_groups_go_and_renames_need_a_name() {
    let mut tabs = vec![tab("/a", Some("/a"), None), tab("/b", Some("/b"), None)];
    let mut g = Groups::default();
    g.sync(&mut tabs);
    let b = tabs[1].group.id;
    g.rename(b, "  Backend ");
    assert_eq!(g.get(b).unwrap().name, "Backend");
    g.rename(b, "   ");
    assert_eq!(g.get(b).unwrap().name, "Backend");
    tabs[1].group.id = tabs[0].group.id;
    g.sync(&mut tabs);
    assert_eq!(g.list().len(), 1);
    assert_eq!(g.fresh_name("a"), "a 2");
    assert_eq!(g.fresh_name("New group"), "New group");
}

#[test]
fn groups_save_and_come_back_in_order() {
    let mut tabs = vec![
        tab("/a", Some("/a"), None),
        tab("/b", Some("/b"), None),
        tab("/a", Some("/a"), None),
    ];
    let mut g = Groups::default();
    g.sync(&mut tabs);
    let b = tabs[1].group.id;
    g.rename(b, "Backend");
    g.toggle(b);
    let (saved, members) = g.saved(&tabs);
    assert_eq!(members, [Some(0), Some(1), Some(0)]);
    let mut again: Vec<Tab> = (0..3).map(|_| tab("/elsewhere", None, None)).collect();
    let mut h = Groups::default();
    h.restore(saved, &mut again, &members);
    assert_eq!(names(&h, &again), names(&g, &tabs));
    assert!(h.get(again[1].group.id).unwrap().collapsed);
    for o in [
        Origin::Repo("/x y".into()),
        Origin::Folder("/".into()),
        Origin::Host("h".into()),
        Origin::Home,
    ] {
        assert_eq!(Origin::decode(&o.encode()), Some(o));
    }
}

const ENV: rune::Env = rune::Env {
    system_dark: true,
    scale: 2.0,
};

fn state() -> State {
    let mut s = crate::init();
    crate::scenes::chrome_scene(&mut s);
    s
}

fn group_of(s: &State, i: usize) -> String {
    s.groups.get(s.tabs[i].group.id).map_or("?".into(), |g| g.name.clone())
}

#[test]
fn a_new_tab_joins_the_active_tabs_group_right_after_it() {
    let mut s = state();
    s.active = 0;
    s.run(crate::Action::NewTab);
    assert_eq!(s.active, 1);
    assert_eq!(group_of(&s, 1), group_of(&s, 0));
    let order = s.order();
    let at = order.iter().position(|&i| i == 1).unwrap();
    assert_eq!(order[at - 1], 0, "placed after the tab it came from");
    // Its shell goes elsewhere: the tab stays.
    s.tabs[1].place = s.tabs[5].place.clone();
    s.groups.sync(&mut s.tabs);
    assert_eq!(group_of(&s, 1), group_of(&s, 0));
}

#[test]
fn a_new_group_opens_after_the_current_one_and_asks_for_a_name() {
    let mut s = state();
    s.active = 0;
    let groups = s.groups.list().len();
    s.run(crate::Action::NewGroup);
    assert_eq!(s.groups.list().len(), groups + 1);
    assert_eq!(group_of(&s, s.active), "New group");
    assert_eq!(s.groups.list()[1].id, s.current_group(), "right after the first group");
    assert_eq!(s.groups.renaming.as_ref().map(|r| r.id), Some(s.current_group()));
    if let Some(r) = &mut s.groups.renaming {
        r.edit = TextEdit::new("Release");
    }
    s.finish_rename(true);
    assert_eq!(group_of(&s, s.active), "Release");
}

#[test]
fn tabs_move_between_groups_and_empty_groups_go() {
    let mut s = state();
    s.active = 4;
    let docs = s.tabs[4].group.id;
    let app = s.tabs[0].group.id;
    s.move_tab(4, app, Some(0));
    assert_eq!(group_of(&s, s.active), "terminal", "the active tab moved along");
    assert_eq!(s.order()[0], s.active, "before the tab it was dropped on");
    assert!(s.groups.get(docs).is_none(), "its old group was left empty");
    s.move_to_new_group(s.active);
    assert_ne!(s.current_group(), app);
    let picker = crate::picker::Picker::groups(&s.groups, &s.tabs[s.active]);
    assert!(picker.matches().iter().any(|i| i.title == "New group"));
    assert!(
        !picker
            .matches()
            .iter()
            .any(|i| i.pick == crate::picker::Pick::Group(s.tabs[s.active].id, Some(s.current_group())))
    );
}

#[test]
fn move_tab_steps_along_the_shown_order_and_crosses_groups() {
    let mut s = state();
    let order = s.order();
    let first = order[0];
    s.active = first;
    let place = |s: &State| s.order().iter().position(|&i| i == s.active).unwrap();
    let title = s.tabs[first].title();
    s.run(crate::Action::MoveTab(-1));
    assert_eq!(place(&s), 0, "the first tab has nowhere further left");
    for step in 1..order.len() {
        s.run(crate::Action::MoveTab(1));
        assert_eq!(place(&s), step);
        assert_eq!(s.tabs[s.active].title(), title, "the same tab moves");
    }
    let last_group = s.tabs[*s.order().last().unwrap()].group.id;
    assert_eq!(s.current_group(), last_group, "it joined the groups it passed");
    s.run(crate::Action::MoveTab(1));
    assert_eq!(place(&s), order.len() - 1, "and stops at the end");
    s.run(crate::Action::MoveTab(-1));
    assert_eq!(place(&s), order.len() - 2);
}

#[test]
fn a_group_closes_with_its_tabs() {
    let mut rt = rune::Runtime::new(state(), crate::view, crate::SIZE, ENV);
    rt.frame(0.0);
    let app = rt.state.tabs[0].group.id;
    // Nothing runs in the downloads folder's tab but docker: closing it asks first.
    let downloads = rt.state.tabs[4].group.id;
    rt.update(|s: &mut State, tx: &mut Tx| s.ask_close_group(downloads, tx));
    rt.frame(0.1);
    assert_eq!(rt.state.tabs.len(), 6, "not before the answer");
    rt.resolve_popup(Some("close")).expect("it asks");
    rt.frame(0.2);
    assert_eq!(rt.state.tabs.len(), 5);
    rt.update(|s: &mut State, tx: &mut Tx| s.close_group(app, tx));
    assert_eq!(rt.state.tabs.len(), 2);
    assert!(rt.state.groups.get(app).is_none());
}

#[test]
fn a_split_tab_lists_its_panes_and_a_press_focuses_one() {
    let mut s = state();
    s.active = 1;
    let first = s.tabs[0].layout.focus;
    s.tabs[0].split(crate::panes::Split::Right, None);
    let mut rt = rune::Runtime::new(s, crate::view, crate::SIZE, ENV);
    rt.frame(0.0);
    assert!(rt.presented("panes-0").is_some(), "a split tab has its toggle");
    assert!(rt.presented("pane-0-0").is_none(), "closed while not active");
    let [x, y, w, h] = rt.presented("panes-0").unwrap().0;
    rt.pointer_down(x + w / 2.0, y + h / 2.0);
    rt.pointer_up(x + w / 2.0, y + h / 2.0);
    rt.frame(0.1);
    let [x, y, w, h] = rt.presented(&format!("pane-0-{first}")).expect("listed").0;
    rt.pointer_down(x + w / 2.0, y + h / 2.0);
    rt.pointer_up(x + w / 2.0, y + h / 2.0);
    rt.frame(0.2);
    assert_eq!((rt.state.active, rt.state.tabs[0].layout.focus), (0, first));
}

#[test]
fn a_collapsed_group_shows_its_dots_and_its_active_tab() {
    let mut s = state();
    s.active = 0;
    let ssh = s.tabs[5].group.id;
    let app = s.tabs[0].group.id;
    s.groups.toggle(ssh);
    s.groups.toggle(app);
    let mut rt = rune::Runtime::new(s, crate::view, crate::SIZE, ENV);
    rt.frame(0.0);
    assert!(rt.presented("tab-5").is_none(), "hidden in its collapsed group");
    assert!(rt.presented(&format!("group-unseen-{ssh}")).is_some());
    assert!(rt.presented("tab-0").is_some(), "the active tab stays in sight");
    assert!(
        rt.presented(&format!("group-waiting-{app}")).is_some(),
        "the agent waits"
    );
}

#[test]
fn shifting_keeps_track_of_every_index() {
    let mut v = vec!['a', 'b', 'c', 'd'];
    let map = shift(&mut v, 0, Some(3));
    assert_eq!(v, ['b', 'c', 'a', 'd']);
    assert_eq!((0..4).map(map).collect::<Vec<_>>(), [2, 0, 1, 3]);
    let mut v = vec!['a', 'b', 'c', 'd'];
    let map = shift(&mut v, 3, Some(1));
    assert_eq!(v, ['a', 'd', 'b', 'c']);
    assert_eq!((0..4).map(map).collect::<Vec<_>>(), [0, 2, 3, 1]);
    let mut v = vec!['a', 'b', 'c'];
    let map = shift(&mut v, 0, None);
    assert_eq!(v, ['b', 'c', 'a']);
    assert_eq!(map(0), 2);
}

#[test]
fn the_nearest_git_folder_is_the_project() {
    let root = std::env::temp_dir().join(format!("groups-test-{}", std::process::id()));
    let deep = root.join("crates/core");
    std::fs::create_dir_all(&deep).unwrap();
    std::fs::create_dir_all(root.join(".git")).unwrap();
    assert_eq!(Origin::at(Some(&deep)), Origin::Repo(root.clone()));
    assert_eq!(
        Origin::at(Some(&deep)).name(),
        root.file_name().unwrap().to_string_lossy()
    );
    std::fs::remove_dir_all(&root).unwrap();
    assert_eq!(Origin::at(Some(Path::new("/"))), Origin::Home);
}
