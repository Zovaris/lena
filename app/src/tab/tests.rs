use super::*;
use std::path::Path;
use std::rc::Rc;

use crate::probe::Place;
use crate::selection;
use crate::vt::PlainRow;

fn tab(place: Place) -> Tab {
    let mut tab = Tab::new(Vec::new(), Some(PathBuf::from("/tmp/start")), (10, 2));
    tab.place = place;
    tab
}

#[test]
fn the_drawer_opens_hides_and_comes_back_alive() {
    let mut tab = tab(Place::default());
    tab.split(Split::Right, None);
    tab.toggle_drawer(None);
    let drawer = tab.layout.focus;
    assert_eq!((tab.panes(), drawer), (3, 2));
    assert_eq!(tab.splits(), 2, "the drawer is not a split");
    tab.toggle_drawer(None);
    assert_eq!(tab.layout.hidden, Some(drawer));
    assert_eq!(tab.layout.focus, 1, "focus goes back to the pane it came from");
    assert_eq!(tab.panes(), 3, "the hidden drawer keeps its shell");
    tab.toggle_drawer(None);
    assert_eq!((tab.layout.hidden, tab.layout.focus), (None, drawer));
    tab.layout.focus = 0;
    tab.toggle_drawer(None);
    assert_eq!(
        (tab.layout.hidden, tab.layout.focus),
        (None, drawer),
        "a visible drawer takes focus"
    );
    tab.close_pane(drawer);
    tab.toggle_drawer(None);
    assert_eq!((tab.panes(), tab.layout.focus), (3, 3), "a closed drawer opens anew");
}

fn repo(root: &str, cwd: &str) -> Place {
    Place {
        cwd: Some(PathBuf::from(cwd)),
        git: Some(crate::probe::Git {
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
    }
}

fn tools(tab: &Tab, tool: Tool) -> Vec<Option<PathBuf>> {
    tab.panes
        .iter()
        .filter(|p| p.kind == PaneKind::Tool(tool))
        .map(|p| p.start_in.clone())
        .collect()
}

#[test]
fn the_git_panel_opens_at_the_repository_root_and_follows_it() {
    let mut tab = tab(repo("/src/app", "/src/app/crates/core"));
    tab.open_tool(Tool::Git, Split::Right, None);
    assert_eq!(tools(&tab, Tool::Git), [Some(PathBuf::from("/src/app"))]);
    assert_eq!(tab.focused().kind, PaneKind::Tool(Tool::Git));

    // The shell moves to another repository: the panel reopens there instead of stacking.
    tab.layout.focus = 0;
    tab.place = repo("/src/web", "/src/web");
    tab.open_tool(Tool::Git, Split::Right, None);
    assert_eq!(tools(&tab, Tool::Git), [Some(PathBuf::from("/src/web"))]);
    assert_eq!(tab.panes(), 2);

    // Same repository: the shortcut toggles it closed.
    tab.layout.focus = 0;
    tab.open_tool(Tool::Git, Split::Right, None);
    assert!(tools(&tab, Tool::Git).is_empty());
    assert_eq!(tab.panes(), 1);
}

#[test]
fn a_focused_panel_closes_and_tools_keep_one_pane_each() {
    let mut tab = tab(repo("/src/app", "/src/app"));
    tab.open_tool(Tool::Diff, Split::Right, None);
    tab.layout.focus = 0;
    tab.open_tool(Tool::PullRequests, Split::Down, None);
    assert_eq!(tab.panes(), 3);
    assert_eq!(tools(&tab, Tool::Diff), [Some(PathBuf::from("/src/app"))]);
    assert_eq!(tab.focused().kind, PaneKind::Tool(Tool::PullRequests));
    tab.open_tool(Tool::PullRequests, Split::Down, None);
    assert!(
        tools(&tab, Tool::PullRequests).is_empty(),
        "pressed from the panel, it closes"
    );
    assert_eq!(tab.panes(), 2);
}

#[test]
fn outside_a_repository_tools_start_in_the_folder() {
    let mut tab = tab(Place {
        cwd: Some(PathBuf::from("/tmp/notes")),
        ..Place::default()
    });
    tab.open_tool(Tool::Git, Split::Right, None);
    assert_eq!(tools(&tab, Tool::Git), [Some(PathBuf::from("/tmp/notes"))]);
}

#[test]
fn the_home_folder_reads_as_a_tilde() {
    let home = home().expect("a home folder");
    assert_eq!(tilde(&home), "~");
    assert_eq!(tilde(&home.join("Codes/terminal")), "~/Codes/terminal");
    let sibling = PathBuf::from(format!("{}-other", home.display()));
    assert_eq!(tilde(&sibling), sibling.display().to_string());
    assert_eq!(tilde(Path::new("/tmp")), "/tmp");
}

#[test]
fn previews_keep_the_last_rows_with_text() {
    let mut tab = tab(Place::default());
    tab.lines = ["$ cargo build", "", "  Compiling app   ", "", ""]
        .iter()
        .map(|l| l.chars().collect())
        .collect();
    tab.lines[3] = vec!['日', selection::SPACER, '本'];
    assert_eq!(tab.preview_lines(2), vec!["  Compiling app", "日本"]);
    assert_eq!(tab.preview_lines(9).len(), 3);
}

#[test]
fn a_row_that_scrolls_keeps_its_built_row() {
    let mut shaped = Shaped::default();
    let row = |y, text: &str| PlainRow {
        y,
        text: text.into(),
        ..PlainRow::default()
    };
    let first = shaped.row(&row(5, "日本"));
    assert!(Rc::ptr_eq(&first, &shaped.row(&row(4, "日本"))));
    assert!(!Rc::ptr_eq(&first, &shaped.row(&row(4, "中文"))));
    drop(first);
    shaped.trim();
    assert!(shaped.0.is_empty(), "rows nothing holds are forgotten");
}

#[test]
fn titles_prefer_ssh_then_the_command_then_the_folder() {
    assert_eq!(tab(Place::default()).title(), "start");
    let cwd = Some(PathBuf::from("/src/terminal"));
    assert_eq!(
        tab(Place {
            cwd: cwd.clone(),
            ..Place::default()
        })
        .title(),
        "terminal"
    );
    let program = Some("nvim".to_string());
    assert_eq!(
        tab(Place {
            cwd: cwd.clone(),
            program: program.clone(),
            ..Place::default()
        })
        .title(),
        "nvim"
    );
    let ssh = Some("web-1".to_string());
    assert_eq!(
        tab(Place {
            cwd,
            program,
            ssh,
            ..Place::default()
        })
        .title(),
        "ssh web-1"
    );
    let with_command = |command: &str, ssh: Option<&str>| {
        tab(Place {
            program: command.split_whitespace().next().map(Into::into),
            command: Some(command.into()),
            ssh: ssh.map(Into::into),
            ..Place::default()
        })
        .title()
    };
    assert_eq!(with_command("nvim app/src/tab.rs", None), "nvim tab.rs");
    assert_eq!(with_command("ssh web-1 btop", Some("web-1")), "btop");
    assert_eq!(with_command("ssh web-1", Some("web-1")), "ssh web-1");
}
