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

/// `scene`'s git view alone in a window that gives its pane `w` by `h` points.
fn git_pane(scene: &str, w: f32, h: f32) -> Runtime<State> {
    let mut state = init();
    git_scene(&mut state, scene);
    state.sidebar = false;
    let git = state.tabs[state.active].focused_mut().git.as_mut().unwrap();
    git.focus = gitview::Focus::Files;
    git.anchor = None;
    let env = Env {
        system_dark: true,
        scale: 2.0,
    };
    let mut rt = Runtime::new(state, view, (w, h), env);
    rt.frame(0.0);
    rt
}

fn git(rt: &Runtime<State>) -> &gitview::View {
    rt.state.tabs[rt.state.active].focused().git.as_ref().unwrap()
}

fn click(rt: &mut Runtime<State>, key: &str) {
    let [x, y, w, h] = rect(rt, key);
    rt.pointer_down(x + w / 2.0, y + h / 2.0);
    rt.pointer_up(x + w / 2.0, y + h / 2.0);
    rt.frame(0.1);
}

#[test]
fn a_git_pane_of_any_size_keeps_its_files_commit_and_push_in_sight() {
    for w in [240.0, 300.0, 360.0, 420.0, 479.0, 480.0, 560.0, 900.0] {
        for h in [260.0, 320.0, 400.0, 500.0, 700.0] {
            let rt = git_pane("git-a", w, h);
            let id = rt.state.tabs[rt.state.active].layout.focus;
            let file = format!("git-file-{}", git(&rt).sel);
            let layout = format!("git-layout-{id}");
            let keys = [
                "git-commit-button",
                "git-pull",
                "git-push",
                "git-keys",
                "git-pr",
                &file,
                &layout,
            ];
            let rects = keys.map(|key| rect(&rt, key));
            for (key, [x, y, kw, kh]) in keys.iter().zip(rects) {
                assert!(
                    x >= 0.0 && x + kw <= w + 0.5 && y >= 0.0 && y + kh <= h + 0.5,
                    "{key} is inside a pane {w} by {h}: {x} {y} {kw} {kh}"
                );
            }
            for (i, a) in rects.iter().enumerate() {
                for (j, b) in rects.iter().enumerate().skip(i + 1) {
                    let apart = a[0] + a[2] <= b[0] + 0.5
                        || b[0] + b[2] <= a[0] + 0.5
                        || a[1] + a[3] <= b[1] + 0.5
                        || b[1] + b[3] <= a[1] + 0.5;
                    assert!(apart, "{} and {} are apart at {w} by {h}", keys[i], keys[j]);
                }
            }
        }
    }
}

#[test]
fn a_narrow_git_pane_shows_the_list_or_what_it_opens() {
    let mut rt = git_pane("git-a", 360.0, 600.0);
    let id = rt.state.tabs[rt.state.active].layout.focus;
    let back = format!("git-back-{id}");
    assert!(rt.presented("git-diff-head").is_none(), "the list is alone");
    click(&mut rt, "git-file-0");
    assert!(rt.presented("git-diff-head").is_some(), "a click opens the diff");
    assert!(rt.presented("git-commit-button").is_none());
    click(&mut rt, &back);
    assert!(rt.presented("git-commit-button").is_some(), "and back shows the list");

    let mut rt = git_pane("git-prs", 360.0, 600.0);
    let back = format!("git-back-{id}");
    assert!(rt.presented("git-pr-open").is_none());
    click(&mut rt, "git-pr-131");
    assert!(rt.presented("git-pr-open").is_some());
    click(&mut rt, &back);
    assert!(rt.presented("git-pr-open").is_none());
}

#[test]
fn the_caption_keeps_the_pull_request_and_its_checks_at_any_width() {
    use crate::pr::Checks;
    for w in [
        240.0, 260.0, 299.0, 300.0, 329.0, 331.0, 360.0, 479.0, 480.0, 599.0, 600.0, 900.0,
    ] {
        for (checks, detail, busy) in [
            (Checks::Passing, true, None),
            (Checks::Pending, false, Some("Pushing")),
            (Checks::Failing, false, None),
        ] {
            let mut rt = git_pane("git-a", w, 500.0);
            rt.update(move |s, _| {
                let git = s.tabs[s.active].focused_mut().git.as_mut().unwrap();
                git.pr = Some(crate::pr::Pr {
                    number: 12_345,
                    state: crate::pr::State::Open,
                    checks,
                });
                let own = git.own.take().filter(|_| detail);
                git.own = own.map(|mut d| {
                    d.number = 12_345;
                    d
                });
                git.busy = busy;
            });
            rt.frame(0.1);
            let id = rt.state.tabs[rt.state.active].layout.focus;
            let mut parts = vec![
                format!("caption-branch-{id}"),
                "git-pr".into(),
                format!("git-layout-{id}"),
                format!("caption-position-{id}"),
            ];
            if busy.is_some() {
                parts.insert(2, "git-busy-part".into());
            }
            let mut end = 0.0;
            for key in &parts {
                let [x, _, kw, _] = rect(&rt, key);
                assert!(
                    x >= end - 0.5 && x + kw <= w + 0.5,
                    "{key} has its own room at {w}: {x} {kw}"
                );
                // While git works in the narrowest pane, the branch makes room for the spinner.
                let gives_way = busy.is_some() && w < 260.0 && key.starts_with("caption-branch");
                assert!(kw > 10.0 || gives_way, "{key} shows at {w} with {checks:?}: {kw} wide");
                end = x + kw;
            }
            assert!(
                rt.presented("git-pr-checks").is_some(),
                "{checks:?} has its mark at {w}"
            );
        }
    }
}

#[test]
fn a_wrapped_line_is_one_row_and_side_by_side_rows_stay_level() {
    let height = |rt: &Runtime<State>, key: &str| rect(rt, key)[3];
    let line = gitview::look::LINE;
    let mut rt = git_pane("git-long", 300.0, 600.0);
    click(&mut rt, "git-file-3");
    assert!(
        height(&rt, "git-row-2") >= line * 4.0,
        "the long line takes several rows"
    );
    let mut bottom = rect(&rt, "git-row-0")[1];
    for i in 0..5 {
        let [_, y, _, h] = rect(&rt, &format!("git-row-{i}"));
        assert!((y - bottom).abs() < 0.5, "row {i} starts where the last one ends");
        bottom = y + h;
    }
    // A press on a wrapped part picks the whole line.
    let [x, y, _, h] = rect(&rt, "git-row-3");
    rt.pointer_down(x + 100.0, y + h - 4.0);
    rt.pointer_up(x + 100.0, y + h - 4.0);
    rt.frame(0.2);
    assert_eq!(git(&rt).cursor, 3);

    let rt = git_frame("git-long-split");
    assert!(git(&rt).sight.get().split);
    let mut bottom = rect(&rt, "git-pair-0")[1];
    for k in 0..git(&rt).pairs.len() {
        let [_, y, _, h] = rect(&rt, &format!("git-pair-{k}"));
        assert!((y - bottom).abs() < 0.5, "pair {k} starts where the last one ends");
        assert!(h >= line - 0.5);
        bottom = y + h;
    }
}

#[test]
fn the_keys_reach_the_end_of_a_line_taller_than_the_pane() {
    let mut rt = git_pane("git-long", 300.0, 260.0);
    click(&mut rt, "git-file-3");
    let (first, last) = (git(&rt).cursor, git(&rt).rows.len() - 1);
    let mut seen = std::collections::HashSet::new();
    for step in 0..200 {
        let v = git(&rt);
        for (row, lines) in gitview::wrap::in_sight(&v.diff_rows(), v.diff_top.get(), v.sight.get().h) {
            seen.extend(lines.map(|l| (row, l)));
        }
        if v.cursor == last {
            break;
        }
        rt.update(|s, _| {
            let git = s.tabs[s.active].focused_mut().git.as_mut().unwrap();
            git.on_key(&rune::KeyEvent {
                key: rune::Key::Down,
                mods: Default::default(),
            });
        });
        rt.frame(0.1 * f64::from(step + 2));
    }
    let v = git(&rt);
    assert_eq!(v.cursor, last);
    let rows = v.diff_rows();
    for row in first..rows.len {
        for l in 0..(rows.size)(row).0 {
            assert!(seen.contains(&(row, l)), "line {l} of row {row} was in sight");
        }
    }
}
