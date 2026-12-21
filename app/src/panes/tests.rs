use super::*;
use crate::selection::{self, Selection};
use crate::theme::p;
use crate::vt::{self, PlainRow, Viewport};

#[test]
fn rotate_moves_each_pane_one_place_and_skips_the_hidden_drawer() {
    let mut l = Layout::default();
    assert!(!l.rotate(), "one pane has nowhere to go");
    l.split(Split::Right);
    l.split(Split::Down);
    assert_eq!(l.ids(), vec![0, 1, 2]);
    let focus = l.focus;
    assert!(l.rotate());
    assert_eq!(l.ids(), vec![2, 0, 1]);
    assert_eq!(l.focus, focus, "focus follows its pane");
    l.hidden = Some(1);
    l.rotate();
    assert_eq!(l.ids(), vec![0, 2, 1]);
}

const AREA: Rect = [0.0, 0.0, 801.0, 401.0];

fn rect(l: &Layout, id: PaneId) -> Rect {
    l.layout(AREA).0.into_iter().find(|(i, _)| *i == id).unwrap().1
}

fn batch(offset: u64, lines: &[&str]) -> vt::Batch {
    vt::Batch {
        cols: 10,
        rows: lines.len() as u16,
        changed: lines
            .iter()
            .enumerate()
            .map(|(y, t)| PlainRow {
                y: y as u16,
                text: format!("{t:<10}"),
                ..PlainRow::default()
            })
            .collect(),
        cursor: None,
        viewport: Viewport {
            offset,
            total: offset + lines.len() as u64,
            len: lines.len() as u64,
        },
        found: None,
        signals: Vec::new(),
        blocks: Vec::new(),
    }
}

#[test]
fn a_selection_follows_its_lines_as_output_scrolls() {
    let mut pane = Pane::new(0, PaneKind::Shell, Vec::new(), None, (10, 3));
    pane.apply(batch(0, &["one", "two", "three"]));
    pane.selection = Some(Selection {
        anchor: (0, 1),
        head: (2, 1),
        unit: selection::Unit::Cell,
    });
    pane.apply(batch(1, &["two", "three", "four"]));
    let sel = pane.selection.expect("kept while its line is on screen");
    assert_eq!((sel.anchor, sel.head), ((0, 0), (2, 0)));
    assert_eq!(sel.text(&pane.lines), "two");
    pane.apply(batch(2, &["three", "four", "five"]));
    assert_eq!(pane.selection, None, "dropped once its line scrolled away");
}

#[test]
fn copying_a_joined_emoji_copies_the_whole_cluster() {
    let family = "👩\u{200d}💻";
    let mut pane = Pane::new(0, PaneKind::Shell, Vec::new(), None, (10, 1));
    let mut b = batch(0, &["a   b"]);
    b.changed[0].pinned = vec![(1, 2, family.to_string(), p().fg)];
    pane.apply(b);
    pane.selection = Some(Selection {
        anchor: (0, 0),
        head: (4, 0),
        unit: selection::Unit::Cell,
    });
    assert_eq!(pane.selected_text().as_deref(), Some(format!("a{family} b").as_str()));
}

#[test]
fn a_selection_is_dropped_when_its_text_changes() {
    let mut pane = Pane::new(0, PaneKind::Shell, Vec::new(), None, (10, 2));
    pane.apply(batch(0, &["one", "two"]));
    pane.selection = Some(Selection {
        anchor: (0, 0),
        head: (2, 0),
        unit: selection::Unit::Cell,
    });
    pane.apply(batch(0, &["uno", "two"]));
    assert_eq!(pane.selection, None);
}

#[test]
fn splitting_halves_the_focused_pane_and_focuses_the_new_one() {
    let mut l = Layout::default();
    assert_eq!(l.split(Split::Right), 1);
    assert_eq!((l.focus, l.ids()), (1, vec![0, 1]));
    assert_eq!(rect(&l, 0), [0.0, 0.0, 400.0, 401.0]);
    assert_eq!(rect(&l, 1), [401.0, 0.0, 400.0, 401.0]);
    let (_, dividers) = l.layout(AREA);
    assert_eq!(dividers.len(), 1);
    assert_eq!(dividers[0].rect, [400.0, 0.0, DIVIDER, 401.0]);

    assert_eq!(l.split(Split::Down), 2);
    assert_eq!(l.ids(), vec![0, 1, 2]);
    assert_eq!(rect(&l, 1), [401.0, 0.0, 400.0, 200.0]);
    assert_eq!(rect(&l, 2), [401.0, 201.0, 400.0, 200.0]);
}

#[test]
fn closing_gives_the_room_to_the_sibling() {
    let mut l = Layout::default();
    l.split(Split::Right);
    l.split(Split::Down);
    assert!(l.close(2));
    assert_eq!((l.focus, l.ids()), (1, vec![0, 1]));
    assert_eq!(rect(&l, 1), [401.0, 0.0, 400.0, 401.0]);
    l.focus = 0;
    assert!(l.close(1));
    assert_eq!((l.focus, l.ids()), (0, vec![0]));
    assert!(!l.close(0), "the last pane stays");
    assert_eq!(rect(&l, 0), AREA);
}

#[test]
fn closing_the_first_side_focuses_the_second() {
    let mut l = Layout::default();
    l.split(Split::Right);
    l.split(Split::Down);
    l.focus = 0;
    assert!(l.close(0));
    assert_eq!(l.focus, 1);
    assert_eq!(rect(&l, 2), [0.0, 201.0, 801.0, 200.0]);
}

#[test]
fn focus_moves_to_the_neighbor_in_each_direction() {
    // 0 | 1
    //   | -
    //   | 2
    let mut l = Layout::default();
    l.split(Split::Right);
    l.split(Split::Down);
    assert!(l.move_focus(Dir::Up));
    assert_eq!(l.focus, 1);
    assert!(!l.move_focus(Dir::Up));
    assert!(!l.move_focus(Dir::Right));
    assert!(l.move_focus(Dir::Left));
    assert_eq!(l.focus, 0);
    assert!(l.move_focus(Dir::Right));
    assert_eq!(l.focus, 1, "of two neighbors at the same distance, the first");
    assert!(l.move_focus(Dir::Down));
    assert_eq!(l.focus, 2);
}

#[test]
fn resizing_moves_the_nearest_divider_across_the_direction() {
    let mut l = Layout::default();
    l.split(Split::Right);
    l.split(Split::Down);
    assert!(l.resize(Dir::Left, STEP));
    assert_eq!(rect(&l, 0)[2], 360.0);
    assert!(l.resize(Dir::Down, STEP));
    assert_eq!(rect(&l, 1)[3], 220.0);
    for _ in 0..20 {
        l.resize(Dir::Right, STEP);
    }
    assert_eq!(l.ratio(&[]), Some(1.0 - MIN_RATIO));
    l.focus = 0;
    assert!(!l.resize(Dir::Up, STEP), "no top/bottom split around the left pane");
    l.set_ratio(&[], 0.25);
    assert_eq!(rect(&l, 0)[2], 200.0);
}

#[test]
fn a_zoomed_pane_fills_the_area_until_focus_moves() {
    let mut l = Layout::default();
    assert!(!l.toggle_zoom(), "nothing to zoom with one pane");
    l.split(Split::Right);
    assert!(l.toggle_zoom());
    let (panes, dividers) = l.layout(AREA);
    assert_eq!((panes, dividers.len()), (vec![(1, AREA)], 0));
    l.move_focus(Dir::Left);
    assert!(!l.zoomed);
    assert_eq!(l.layout(AREA).0.len(), 2);
}

#[test]
fn a_hidden_pane_gives_its_room_to_its_sibling() {
    let mut l = Layout::default();
    l.split(Split::Right);
    let drawer = l.split_root(Split::Down, 0.3);
    assert_eq!((drawer, l.focus, l.ids()), (2, 2, vec![0, 1, 2]));
    assert_eq!(rect(&l, 2), [0.0, 281.0, 801.0, 120.0]);
    l.hidden = Some(drawer);
    l.focus = 1;
    let (panes, dividers) = l.layout(AREA);
    assert_eq!(panes.len(), 2);
    assert_eq!(rect(&l, 1), [401.0, 0.0, 400.0, 401.0]);
    assert_eq!(dividers.len(), 1);
    assert_eq!(dividers[0].path, vec![false], "the drawn divider moves the real split");
    assert!(!l.move_focus(Dir::Down), "focus does not go to the hidden pane");
    l.hidden = None;
    assert!(l.move_focus(Dir::Down));
    assert_eq!(l.focus, 2);
}

#[test]
fn closing_the_last_visible_pane_shows_the_hidden_one() {
    let mut l = Layout::default();
    let drawer = l.split_root(Split::Down, 0.3);
    l.hidden = Some(drawer);
    l.focus = 0;
    assert!(l.close(0));
    assert_eq!((l.focus, l.hidden), (drawer, None));
}

#[test]
fn a_missing_tool_says_how_to_install_it() {
    for (tool, install) in [
        (Tool::Git, "brew install lazygit"),
        (Tool::Diff, "brew install hunk"),
        (Tool::PullRequests, "brew install gh"),
        (Tool::Btop, "brew install btop"),
        (Tool::Lazydocker, "brew install lazydocker"),
    ] {
        let script = tool.script();
        assert!(script.contains(install), "{script}");
    }
    assert!(Tool::Diff.script().contains("exec hunk diff"));
    assert!(Tool::PullRequests.script().contains("exec gh dash"));
    assert!(Tool::Git.in_repo() && !Tool::Docker.in_repo());
}

#[test]
fn the_docker_panel_says_how_to_install_lazydocker_instead_of_printing_docker_ps() {
    let out = std::process::Command::new("/bin/sh")
        .args(["-c", &Tool::Lazydocker.script()])
        .env("PATH", "/usr/bin:/bin")
        .stdin(std::process::Stdio::null())
        .output()
        .unwrap();
    let out = String::from_utf8_lossy(&out.stdout);
    assert!(out.contains("lazydocker is not installed"), "{out}");
    assert!(out.contains("brew install lazydocker"), "{out}");
    assert!(!Tool::Lazydocker.script().contains("docker ps"));
}

#[test]
fn a_pane_fits_the_grid_inside_its_padding() {
    assert_eq!(
        cells([
            0.0,
            0.0,
            2.0 * PAD_X + 80.0,
            2.0 * PAD_Y + crate::theme::caption_h() + 32.0
        ]),
        (10, 2)
    );
    assert_eq!(cells([0.0, 0.0, 0.0, 0.0]), (2, 1));
}

/// A pane running `/bin/cat`, not started, and a waker that does nothing.
fn cat() -> (Pane, rune::Waker) {
    let pane = Pane::new(0, PaneKind::Shell, vec!["/bin/cat".into()], None, (20, 3));
    (pane, std::sync::Arc::new(|| {}))
}

/// Serves at `socket` from this process, as starting the server's own would.
fn serve(socket: &std::path::Path) -> std::io::Result<()> {
    let listener = crate::mux::server::bind(socket)?;
    std::thread::spawn(move || crate::mux::server::serve(listener));
    Ok(())
}

/// Whether what is typed into `pane` comes back on its screen.
fn echoes(pane: &mut Pane) -> bool {
    pane.term.as_ref().expect("the pane has a shell").text("alive\r".into());
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while std::time::Instant::now() < deadline {
        pane.pump();
        if pane
            .lines
            .iter()
            .any(|l| l.iter().collect::<String>().starts_with("alive"))
        {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    false
}

#[test]
fn a_pane_opened_after_the_server_left_starts_it_again() {
    let socket = crate::mux::client::test_socket("restarted");
    let (mut pane, wake) = cat();
    pane.start_shell(Some(&socket), serve, wake);
    assert!(echoes(&mut pane));
    assert!(pane.session.is_some(), "the new server keeps it");
    assert!(!pane.fell_back);
}

#[test]
fn a_server_that_hangs_up_as_it_leaves_is_started_again() {
    let socket = crate::mux::client::test_socket("hangs-up");
    let leaving = crate::mux::server::bind(&socket).unwrap();
    let at = socket.clone();
    let gone = std::thread::spawn(move || {
        // It takes the connection, then exits before answering.
        let _stream = leaving.accept().unwrap();
        std::fs::remove_file(at).unwrap();
    });
    let (mut pane, wake) = cat();
    pane.start_shell(
        Some(&socket),
        |socket| {
            gone.join().unwrap();
            serve(socket)
        },
        wake,
    );
    assert!(echoes(&mut pane));
    assert!(pane.session.is_some());
}

#[test]
fn a_restarted_server_does_not_hand_over_another_panes_shell() {
    let socket = crate::mux::client::test_socket("renumbered");
    let (mut first, wake) = cat();
    first.start_shell(Some(&socket), serve, wake);
    let taken = first.session.unwrap();
    // A pane whose session, of the same number, was in the server before.
    let (mut second, wake) = cat();
    let old = crate::mux::client::test_socket("renumbered-old");
    second.session = Some(taken);
    let now = socket.clone();
    second.start_shell(
        Some(&old),
        move |old| {
            std::os::unix::fs::symlink(&now, old).or_else(|_| {
                std::fs::create_dir_all(old.parent().unwrap())?;
                std::os::unix::fs::symlink(&now, old)
            })
        },
        wake,
    );
    assert_ne!(second.session, Some(taken));
    assert!(echoes(&mut first), "the first pane keeps its shell");
    assert!(echoes(&mut second));
}

#[test]
fn a_pane_runs_its_own_shell_when_the_server_cannot_be_had() {
    let socket = crate::mux::client::test_socket("unavailable");
    let (mut pane, wake) = cat();
    pane.start_shell(Some(&socket), |_| Err(std::io::Error::other("no server")), wake);
    assert!(echoes(&mut pane));
    assert_eq!(pane.session, None);
    assert!(pane.fell_back);

    let mut s = crate::init();
    s.probing = false;
    s.tabs[0].panes[0] = pane;
    let mut rt = rune::Runtime::new(s, crate::app::view, crate::app::SIZE, rune::Env::default());
    rt.update(|s, tx| {
        crate::app::poll(s, 0.0, tx);
    });
    assert!(rt.state.notice.is_some(), "the user is told");
    assert!(!rt.state.tabs[0].panes[0].fell_back, "once");
}
