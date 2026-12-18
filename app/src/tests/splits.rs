//! Splits, dividers, closing panes and tool panels.

use super::*;

#[test]
fn panes_split_the_body_and_a_click_focuses_a_dimmed_pane() {
    let mut rt = frame(|s| {
        split_scene(s);
        s.settings.pane_captions = true;
    });
    rt.frame(0.016);
    let (left, top, bottom) = (rect(&rt, "pane-0"), rect(&rt, "pane-1"), rect(&rt, "pane-2"));
    let cap = theme::CAPTION_H;
    assert_eq!(left[0] + left[2] + panes::DIVIDER, top[0]);
    assert_eq!(top[1] + top[3] + panes::DIVIDER + cap, bottom[1]);
    assert_eq!(rect(&rt, "caption-1")[1] + cap, top[1], "each pane under its caption");
    assert!(rt.presented("dim-0").is_none(), "captions mark focus, nothing dims");
    let outer = [top[0], top[1] - cap, top[2], top[3] + cap];
    assert_eq!(rt.state.tabs[0].focused().requested.get(), panes::cells(outer));
    rt.update(|s, _| s.settings.pane_captions = false);
    rt.frame(0.03);
    rt.frame(1.0);
    assert!(rt.presented("caption-1").is_none());
    assert!(rt.presented("dim-0").is_some() && rt.presented("dim-1").is_none());

    let g = rect(&rt, "grid-2");
    rt.pointer_down(g[0] + 4.0, g[1] + 4.0);
    rt.frame(1.032);
    rt.pointer_up(g[0] + 4.0, g[1] + 4.0);
    rt.frame(1.048);
    assert_eq!(rt.state.tabs[0].layout.focus, 2, "a click through the dimming focuses");
}

#[test]
fn dragging_a_divider_resizes_the_split() {
    let mut rt = frame(split_scene);
    rt.frame(0.016);
    let line = rect(&rt, "divider-");
    let (x, y) = (line[0], line[1] + 100.0);
    rt.pointer_down(x, y);
    rt.frame(0.032);
    for (i, dx) in [20.0, 60.0, 96.0].into_iter().enumerate() {
        rt.pointer_move(x - dx, y);
        rt.frame(0.048 + 0.016 * i as f64);
    }
    rt.pointer_up(x - 96.0, y);
    rt.frame(0.2);
    rt.frame(0.216);
    let moved = rect(&rt, "divider-");
    assert!((moved[0] - (line[0] - 96.0)).abs() < 1.0, "divider at {moved:?}");
}

#[test]
fn closing_panes_then_the_tab() {
    let mut s = init();
    s.tabs[0].split(Split::Right, None);
    s.tabs[0].split(Split::Down, None);
    assert_eq!(s.run(Action::ClosePane), Outcome::Done);
    assert_eq!((s.tabs[0].panes(), s.tabs[0].layout.focus), (2, 1));
    s.run(Action::ClosePane);
    s.run(Action::ClosePane);
    assert_eq!(
        s.run(Action::ClosePane),
        Outcome::Quit,
        "the last pane closes the last tab"
    );
}

#[test]
fn cmd_w_closes_the_focused_pane_whatever_it_runs() {
    let cmd_w = KeyEvent {
        key: Key::Command('w'),
        mods: rune::Mods {
            cmd: true,
            ..rune::Mods::default()
        },
    };
    for tool in [Tool::GitView, Tool::System, Tool::Git, Tool::Docker, Tool::Btop] {
        let mut rt = frame(|_| {});
        rt.update(|s, tx| {
            s.run(Action::Tool(tool));
            let id = s.tabs[0].layout.focus;
            assert!(on_key(s, &cmd_w, tx), "{tool:?}");
            assert!(s.tabs[0].pane(id).is_none(), "{tool:?}");
            assert_eq!(s.tabs[0].panes(), 1, "{tool:?}");
        });
    }
}

#[test]
fn a_tool_panel_toggles() {
    let mut s = init();
    s.open_tool(Tool::Git, Split::Right);
    let tab = &s.tabs[0];
    assert_eq!((tab.panes(), tab.focused().kind), (2, panes::PaneKind::Tool(Tool::Git)));
    assert_eq!(tab.title(), "lazygit");
    s.open_tool(Tool::System, Split::Down);
    assert_eq!(s.tabs[0].panes(), 3);
    s.open_tool(Tool::Git, Split::Right);
    assert_eq!(s.tabs[0].panes(), 2);
    assert!(
        s.tabs[0]
            .panes
            .iter()
            .all(|p| p.kind != panes::PaneKind::Tool(Tool::Git))
    );
}
