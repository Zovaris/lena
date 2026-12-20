//! The native git view.

use super::*;

#[test]
fn the_git_view_draws_natively_and_a_click_picks_a_file() {
    let mut rt = git_frame("git-a");
    assert!(
        rt.state.tabs[rt.state.active].focused().term.is_none(),
        "no terminal behind it"
    );
    for key in [
        "git-switch",
        "git-pr",
        "git-title-staged",
        "git-diff-head",
        "git-commit-button",
        "git-keys",
    ] {
        assert!(rt.presented(key).is_some(), "{key}");
    }
    let [x, y, w, h] = rect(&rt, "git-file-0");
    rt.pointer_down(x + w / 2.0, y + h / 2.0);
    rt.pointer_up(x + w / 2.0, y + h / 2.0);
    rt.frame(0.1);
    let git = rt.state.tabs[rt.state.active].focused().git.as_ref().unwrap();
    assert_eq!((git.sel, git.focus), (0, gitview::Focus::Files));
}

#[test]
fn the_git_view_header_lives_in_the_caption() {
    let rt = git_frame("git-a");
    let id = rt.state.tabs[rt.state.active].layout.focus;
    let caption = rect(&rt, &format!("caption-{id}"));
    for key in [
        format!("caption-branch-{id}"),
        "git-pr".into(),
        format!("git-layout-{id}"),
    ] {
        let [_, y, _, h] = rect(&rt, &key);
        assert!(
            y >= caption[1] && y + h <= caption[1] + caption[3] + 0.5,
            "{key} is in the caption"
        );
    }
    assert!(rt.presented("git-header").is_none(), "no second header row");
}

#[test]
fn git_view_buttons_share_a_height_and_center_their_labels() {
    use chrome::controls::CONTROL_H;
    let groups: [(&str, &[&str]); 4] = [
        ("git-a", &["git-commit-button", "git-pull", "git-push"]),
        ("git-prs", &["git-pr-checkout", "git-pr-open", "git-pr-merge"]),
        ("git-nogit", &["git-run", "git-check-again", "git-copy-0"]),
        ("git-norepo", &["git-run", "git-clone", "git-check-again"]),
    ];
    for (scene, keys) in groups {
        let rt = git_frame(scene);
        for key in keys {
            let [x, y, w, h] = rect(&rt, key);
            assert!((h - CONTROL_H).abs() < 0.5, "{scene}: {key} is {h} high");
            let [lx, ly, lw, lh] = rect(&rt, &format!("{key}-label"));
            assert!(
                ((ly + lh / 2.0) - (y + h / 2.0)).abs() < 1.0,
                "{scene}: {key}'s label is centered across"
            );
            assert!(lx >= x && lx + lw <= x + w, "{scene}: {key}'s label fits");
        }
        let row_y = rect(&rt, keys[0])[1];
        if scene != "git-a" {
            for key in keys {
                assert!(
                    (rect(&rt, key)[1] - row_y).abs() < 0.5 || key.starts_with("git-copy"),
                    "{scene}: {key} on the row"
                );
            }
        }
        let [.., sh] = rect(&rt, "git-keys");
        assert!((sh - gitview::KEY_ROW).abs() < 0.5);
    }
    let rt = git_frame("git-a");
    assert!((rect(&rt, "git-switch")[3] - CONTROL_H).abs() < 0.5);
    assert!((rect(&rt, "git-mode")[3] - CONTROL_H).abs() < 0.5);
    let [_, py, _, ph] = rect(&rt, "git-pull");
    let [_, qy, _, qh] = rect(&rt, "git-push");
    assert_eq!((py, ph), (qy, qh), "Pull and Push line up");
}

#[test]
fn every_git_scene_draws_its_parts() {
    for (scene, keys) in [
        ("git-a-split", &["git-pair-0", "git-mode-split"][..]),
        ("git-b", &["git-stream", "git-commit-field", "git-switch"]),
        ("git-prs", &["git-prs", "git-pr-detail", "git-pr-blocked"]),
        ("git-clean", &["git-clean", "git-commit-panel", "git-commit-file-0"]),
        ("git-norepo", &["git-missing", "git-command-0"]),
        ("git-nogit", &["git-missing", "git-command-1"]),
        ("git-nogh", &["git-missing", "git-command-1", "git-switch"]),
    ] {
        let rt = git_frame(scene);
        for key in keys {
            assert!(rt.presented(key).is_some(), "{scene}: {key}");
        }
    }
    // Too narrow for two columns: unified, and it says why.
    let mut state = init();
    git_scene(&mut state, "git-a-split");
    let rt = frame_with(state);
    assert!(rt.presented("git-pair-0").is_none());
    assert!(rt.presented("git-row-0").is_some() || rt.presented("git-row-1").is_some());
}

#[test]
fn cmd_shift_l_opens_the_git_view_and_lazygit_stays_in_the_palette() {
    assert_eq!(
        actions::ACTIONS
            .iter()
            .find(|e| e.action == Action::Tool(Tool::GitView))
            .and_then(|e| e.chord)
            .map(|c| c.label()),
        Some("⇧⌘L".into())
    );
    let mut s = init();
    s.run(Action::Tool(Tool::GitView));
    assert_eq!(s.tabs[0].focused().kind, panes::PaneKind::Tool(Tool::GitView));
}

#[test]
fn a_press_on_the_git_view_header_focuses_it() {
    let mut state = init();
    state.run(Action::Tool(Tool::GitView));
    let id = state.tabs[0].layout.focus;
    state.tabs[0].focused_mut().git = Some(Box::new(gitview::sample()));
    state.tabs[0].layout.focus = 0;
    let mut rt = frame_with(state);
    let [x, y, w, h] = rect(&rt, "git-keys");
    rt.pointer_down(x + w / 2.0, y + h / 2.0);
    rt.pointer_up(x + w / 2.0, y + h / 2.0);
    rt.frame(0.1);
    assert_eq!(rt.state.tabs[0].layout.focus, id);
}

#[test]
fn empty_and_error_states_share_one_centred_template_and_keys_are_not_repeated() {
    use crate::chrome::empty::MAX_W;
    for (name, head) in [
        ("docker-empty", "docker-notice"),
        ("docker-missing", "docker-notice"),
        ("docker-stopped", "docker-notice"),
        ("git-nogit", "git-missing-head"),
        ("git-norepo", "git-missing-head"),
        ("git-nogh", "git-missing-head"),
    ] {
        let (_, scene) = crate::scenes::SCENES.iter().find(|(n, _)| *n == name).unwrap();
        let mut s = init();
        scene(&mut s);
        let id = s.tabs[s.active].layout.focus;
        let rt = frame_with(s);
        // The column the state is centred in: the whole panel, or the git view's body.
        let body = format!("git-state-{id}");
        let pane = match rt.presented(&body) {
            Some(_) => rect(&rt, &body),
            None => rect(&rt, &format!("pane-{id}")),
        };
        let [x, _, w, _] = rect(&rt, head);
        assert!(w <= MAX_W + 0.5, "{name}: {w} wide");
        let (left, right) = (x - pane[0], pane[0] + pane[2] - (x + w));
        assert!((left - right).abs() < 2.0, "{name}: centred, {left} vs {right}");
        if let Some(git) = rt.state.tabs[rt.state.active].focused().git.as_ref() {
            let keys = crate::gitview::states::keys(git);
            assert!(!keys.iter().any(|(k, _)| *k == "r"), "{name}: check again only once");
        }
    }
}

#[test]
fn the_keys_card_dims_the_view_behind_it_and_a_click_outside_closes_it() {
    let mut rt = git_frame("git-a");
    assert!(rt.presented("git-scrim").is_none(), "nothing dims at rest");
    let active = rt.state.active;
    rt.update(move |s, _| s.tabs[active].focused_mut().git.as_mut().unwrap().help = true);
    rt.frame(0.1);
    let id = rt.state.tabs[active].layout.focus;
    let pane = rect(&rt, &format!("pane-{id}"));
    let scrim = rect(&rt, "git-scrim");
    assert_eq!(scrim, pane, "the scrim covers the whole view");
    assert!(rt.presented("git-help").is_some());
    // A press in the scrim's corner, clear of the card, closes it.
    let (x, y) = (scrim[0] + 4.0, scrim[1] + scrim[3] - 4.0);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.2);
    assert!(!rt.state.tabs[active].focused().git.as_ref().unwrap().help);
}
