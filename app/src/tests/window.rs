//! The window chrome: bars, sidebar, preview cards, context panel and Terminal only.

use super::*;

#[test]
fn the_grid_fits_between_the_bars() {
    // A folder, so the status bar has something to say and shows.
    let rt = frame(|s| s.tabs[0].place.cwd = Some("/tmp".into()));
    let grid = rect(&rt, "grid-0");
    let (cols, rows) = grid_size(SIZE, true);
    assert!((grid[2] - f32::from(cols) * cell_w()).abs() < 0.01);
    assert_eq!(grid[3], f32::from(rows) * cell_h());
    assert!(rt.presented("titlebar").is_none(), "no title bar");
    assert!(rt.presented("caption-0").is_none(), "captions are off by default");
    assert_eq!(
        grid[1],
        chrome::TOP + chrome::PAD_Y,
        "the terminal starts under the title band"
    );
    let toggle = rect(&rt, "context-toggle");
    assert!(
        toggle[1] + toggle[3] <= chrome::TOP,
        "the context toggle sits in the title band"
    );
    assert!(rt.presented("statusbar").is_some());
    assert!(grid[0] >= rect(&rt, "sidebar")[2]);
    assert!(grid[1] + grid[3] <= rect(&rt, "statusbar")[1]);
}

#[test]
fn a_lone_pane_has_no_caption_under_the_tab_row() {
    let rt = frame(|s| {
        chrome_scene(s);
        s.settings.pane_captions = true;
    });
    let caption = rect(&rt, "caption-0");
    assert_eq!(
        caption[1],
        chrome::TOP,
        "beside the sidebar the caption sits under the title band"
    );
    let rt = frame(|s| {
        chrome_scene(s);
        s.settings.pane_captions = true;
        s.sidebar = false;
    });
    assert!(rt.presented("caption-0").is_none(), "the tab row already names it");
    assert_eq!(rect(&rt, "grid-0")[1], chrome::TOP + chrome::PAD_Y);
}

#[test]
fn a_notice_shows_until_it_expires() {
    let mut state = init();
    state.notice = Some((
        "⌘D was Split right".into(),
        std::time::Instant::now() + std::time::Duration::from_secs(8),
    ));
    assert!(frame_with(state).presented("notice").is_some());
    assert!(frame(|_| {}).presented("notice").is_none());
}

#[test]
fn tabs_start_after_the_window_buttons() {
    let zoom = zoom_button();
    assert!(zoom[1] + zoom[3] <= chrome::TOP);
    let closed = frame(|s| {
        chrome_scene(s);
        s.sidebar = false;
    });
    assert!(rect(&closed, "tab-0")[0] >= zoom[0] + zoom[2] + 4.0);
    assert!(rect(&closed, "tab-2")[0] > rect(&closed, "tab-1")[0]);
    assert!(closed.presented("sidebar").is_none());
}

#[test]
fn the_sidebar_keeps_clear_of_the_window_buttons() {
    let rt = frame(chrome_scene);
    let zoom = zoom_button();
    assert!(rect(&rt, "group-0")[1] >= zoom[1] + zoom[3] + 4.0);
    assert!(rect(&rt, "toggle-sidebar")[0] >= zoom[0] + zoom[2] + 4.0);
    assert!(rect(&rt, "tab-1")[1] > rect(&rt, "tab-0")[1]);
    assert!(rect(&rt, "tab-0")[0] < chrome::SIDEBAR_W);
    assert!(rt.presented("tabbar").is_none());
}

/// Nothing visible in any scene (text, icons, controls) comes within 4 pt of the window
/// buttons.
#[test]
fn no_scene_draws_near_the_window_buttons() {
    let lights = window_buttons();
    let zone = [
        lights.iter().map(|r| r[0]).fold(f32::INFINITY, f32::min) - 4.0,
        lights.iter().map(|r| r[1]).fold(f32::INFINITY, f32::min) - 4.0,
        lights.iter().map(|r| r[0] + r[2]).fold(f32::NEG_INFINITY, f32::max) + 4.0,
        lights.iter().map(|r| r[1] + r[3]).fold(f32::NEG_INFINITY, f32::max) + 4.0,
    ];
    for (name, scene) in SCENES {
        let rt = frame(*scene);
        let near: Vec<String> = rt
            .elements()
            .into_iter()
            .filter(|e| {
                let v = e.visible;
                let drawn = e.text.is_some() || matches!(e.role, "icon" | "button" | "textbox");
                drawn
                    && e.opacity > 0.01
                    && v[2] > 0.0
                    && v[3] > 0.0
                    && v[0] < zone[2]
                    && v[0] + v[2] > zone[0]
                    && v[1] < zone[3]
                    && v[1] + v[3] > zone[1]
            })
            .map(|e| e.path)
            .collect();
        assert!(near.is_empty(), "{name}: {near:?} near the window buttons");
    }
}

#[test]
fn the_status_bar_leaves_the_addresses_to_the_open_context_panel() {
    let full = |panel: bool| {
        frame_with({
            let mut s = init();
            chrome_scene(&mut s);
            s.settings.layout = settings::Layout::Full;
            s.settings.context_panel = panel;
            // Room for both addresses in the bar's narrow window.
            for item in [settings::Item::Branch, settings::Item::Docker, settings::Item::Memory] {
                s.settings.status_items.set(item, false);
            }
            s
        })
    };
    let open = full(true);
    assert!(open.presented("context-ip-local").is_some());
    assert!(open.presented("tailscale-ip").is_none(), "not twice");
    let closed = full(false);
    assert!(closed.presented("tailscale-ip").is_some(), "back in the bar");
    assert!(
        closed.presented("local-ip").is_some(),
        "both addresses, each its own part"
    );
}

#[test]
fn the_status_bar_says_nothing_the_open_context_panel_already_says() {
    let full = |panel: bool| {
        frame_with({
            let mut s = init();
            chrome_scene(&mut s);
            s.settings.layout = settings::Layout::Full;
            s.settings.context_panel = panel;
            s
        })
    };
    let shared = ["git", "changes", "docker", "cpu", "ram", "battery"];
    let closed = full(false);
    for key in shared {
        assert!(
            closed.presented(key).is_some(),
            "{key} in the bar while the panel is closed"
        );
    }
    let open = full(true);
    for key in shared {
        assert!(open.presented(key).is_none(), "{key} only in the panel");
    }
    assert!(open.presented("context-branch").is_some() && open.presented("context-cpu").is_some());
    for key in ["cwd", "clock"] {
        assert!(open.presented(key).is_some(), "{key} stays in the bar");
    }
}

#[test]
fn a_status_bar_with_nothing_to_say_gives_its_height_to_the_panes() {
    let quiet = |quiet: bool| {
        let mut s = init();
        chrome_scene(&mut s);
        s.settings.layout = settings::Layout::Full;
        if quiet {
            for item in settings::Item::ALL {
                s.settings.status_items.set(item, false);
            }
        }
        s
    };
    let loud = quiet(false);
    assert!(loud.status_bar_shown());
    assert_eq!(loud.insets().bottom, chrome::BOTTOM);
    let silent = quiet(true);
    assert!(silent.settings.status_bar, "still on in the settings");
    assert!(!silent.status_bar_shown());
    assert_eq!(silent.insets().bottom, 0.0, "no empty band");
    let rt = frame_with(silent);
    assert!(rt.presented("statusbar").is_none());
    let rt = frame_with(quiet(false));
    assert!(rt.presented("statusbar").is_some());
}

#[test]
fn the_context_panel_scrolls_in_a_short_window() {
    // Room for the sidebar's tabs, not for every section of the panel.
    const H: f32 = 390.0;
    let mut s = init();
    context_scene(&mut s);
    let env = Env {
        system_dark: true,
        scale: 2.0,
    };
    let mut rt = Runtime::new(s, view, (960.0, H), env);
    rt.frame(0.0);
    let body = rect(&rt, "context-body");
    assert!(body[1] + body[3] <= H - chrome::BOTTOM + 0.5, "{body:?}");
    let bar = rect(&rt, "statusbar");
    assert!(bar[1] + bar[3] <= H + 0.5, "the status bar stays in the window");
    let last = rect(&rt, "context-ip-tailscale");
    assert!(
        last[1] + last[3] > body[1] + body[3],
        "the last section is scrolled out of view"
    );
}

#[test]
fn resting_on_a_tab_opens_its_preview_card_beside_the_sidebar() {
    let mut rt = frame(chrome_scene);
    let row = rect(&rt, "tab-2");
    let (x, y) = (row[0] + row[2] / 2.0, row[1] + row[3] / 2.0);
    rt.pointer_move(x, y);
    rt.frame(0.1);
    assert!(rt.presented("hover-card").is_none(), "not before the delay");
    rt.pointer_move(x + 1.0, y);
    rt.frame(0.2);
    rt.frame(0.45);
    rt.frame(0.5);
    let card = rect(&rt, "hover-card");
    assert!(card[0] >= chrome::SIDEBAR_W, "beside the sidebar at {card:?}");
    assert_eq!(rt.state.hovered, Some(2));
    rt.pointer_move(chrome::SIDEBAR_W + 300.0, 500.0);
    rt.frame(0.6);
    rt.frame(0.7);
    assert!(rt.presented("hover-card").is_none(), "closed on leave");
}

#[test]
fn the_preview_card_sits_under_a_top_tab() {
    let rt = frame(|s| {
        hover_scene(s);
        s.sidebar = false;
    });
    let (card, tab) = (rect(&rt, "hover-card"), rect(&rt, "tab-2"));
    assert!(card[1] >= tab[1] + tab[3], "under the tab at {card:?}");
    assert!(rt.presented("hover-card-waiting").is_some());
}

#[test]
fn the_context_panel_sits_right_of_the_grid_and_toggles() {
    let mut rt = frame(context_scene);
    let (panel, grid, status) = (rect(&rt, "context"), rect(&rt, "grid-0"), rect(&rt, "statusbar"));
    assert_eq!(panel[0] + panel[2], SIZE.0, "flush with the right edge");
    assert_eq!(panel[2], chrome::context::CONTEXT_W);
    assert!(grid[0] < panel[0]);
    let (cols, _) = rt.state.tabs[2].focused().requested.get();
    assert_eq!(
        cols,
        panes::cells(area_with(SIZE, true, true, true)).0,
        "the grid asks for the room left of the panel"
    );
    assert!(
        grid_origin(
            chrome::Insets::new(true, true, false),
            [0.0, theme::CAPTION_H, 0.0, 0.0]
        )
        .0 + f32::from(cols) * cell_w()
            <= panel[0],
        "the grid ends before the panel"
    );
    assert!(panel[1] + panel[3] <= status[1], "the panel ends above the status bar");
    assert!(rt.presented("context-needs-you").is_some(), "the waiting agent on top");
    assert!(rt.presented("context-allow").is_some());
    rt.update(|s, _| assert_eq!(s.run(Action::ContextPanel), Outcome::Done));
    rt.frame(0.1);
    rt.frame(0.2);
    assert!(rt.presented("context").is_none());
    assert_eq!(
        rt.state.tabs[2].focused().requested.get(),
        panes::cells(area_with(SIZE, true, true, false)),
        "the terminal takes the room back"
    );
    rt.update(|s, _| s.set_layout(settings::Layout::Balanced));
    assert!(!rt.state.settings.context_panel);
    rt.update(|s, _| s.set_layout(settings::Layout::Full));
    assert!(rt.state.settings.context_panel);
}

#[test]
fn terminal_only_leaves_only_the_terminal_and_restores_the_chrome() {
    let mut rt = frame(chrome_scene);
    rt.update(|s, _| assert_eq!(s.run(Action::FocusMode), Outcome::Done));
    rt.frame(0.1);
    rt.frame(0.2);
    assert!(rt.state.focus);
    for gone in ["sidebar", "tabbar", "statusbar", "caption-0", "window-buttons-plate"] {
        assert!(rt.presented(gone).is_none(), "{gone} hides in Terminal only");
    }
    let grid = rect(&rt, "grid-0");
    assert_eq!(
        [grid[0], grid[1]],
        [chrome::PAD_X, chrome::PAD_Y],
        "the terminal at the top"
    );
    assert!(
        !chrome::titlebar_for(&rt.state).has_controls(),
        "the window buttons wait"
    );
    assert!(rt.presented("window-drag-strip").is_some(), "the window still moves");
    rt.update(|s, _| s.lights = true);
    rt.frame(0.3);
    assert!(rt.presented("window-buttons-plate").is_some());
    assert!(chrome::titlebar_for(&rt.state).has_controls());
    assert_eq!(
        rt.state.tabs[0].focused().requested.get(),
        panes::cells(body_area(SIZE, chrome::Insets::NONE)),
        "the terminal takes the room"
    );
    rt.update(|s, _| {
        s.run(Action::FocusMode);
    });
    rt.frame(0.3);
    rt.frame(0.4);
    assert!(!rt.state.focus && rt.state.sidebar);
    rect(&rt, "sidebar");
    rect(&rt, "statusbar");
}

#[test]
fn the_ssh_tint_follows_the_setting() {
    let mut s = init();
    ssh_scene(&mut s);
    assert_eq!(s.surface(), p().ssh_tint);
    s.settings.ssh_tint = settings::Tint::Off;
    assert_eq!(s.surface(), p().bg);
    s.active = 0;
    s.settings.ssh_tint = settings::Tint::Color([1, 2, 3]);
    assert_eq!(s.surface(), p().bg);
}

#[test]
fn the_palette_follows_the_system_only_in_system_mode() {
    let mut s = init();
    s.follow_system(true);
    assert!(!p().light, "dark system, dark palette");
    s.follow_system(false);
    assert!(p().light, "the system went light");
    s.settings.appearance = theme::Appearance::Dark;
    s.changed(&[]);
    s.follow_system(true);
    s.follow_system(false);
    assert!(!p().light, "dark stays dark");
    theme::set_system_dark(true);
}

#[test]
fn the_first_row_starts_at_the_padding_under_every_preset() {
    for layout in settings::Layout::ALL {
        let mut state = init();
        chrome_scene(&mut state);
        state.set_layout(layout);
        let sidebar = state.sidebar;
        let rt = frame_with(state);
        let grid = rect(&rt, "grid-0");
        let top = if layout == settings::Layout::TerminalOnly {
            0.0
        } else {
            chrome::TOP
        };
        assert_eq!(
            grid[1],
            top + chrome::PAD_Y,
            "{layout:?}: no band or blank row above the grid"
        );
        let left = if sidebar { rect(&rt, "sidebar")[2] } else { 0.0 };
        assert!(
            (grid[0] - left - chrome::PAD_X).abs() < 1.0,
            "{layout:?}: left padding at {grid:?}"
        );
    }
}

#[test]
fn a_status_bar_showing_only_what_the_open_panel_says_gives_its_height_back() {
    let only_panel_items = |panel: bool| {
        let mut s = init();
        chrome_scene(&mut s);
        s.settings.layout = settings::Layout::Full;
        s.settings.context_panel = panel;
        for item in settings::Item::ALL {
            s.settings.status_items.set(item, chrome::statusbar::in_panel(item));
        }
        s
    };
    let closed = only_panel_items(false);
    assert!(closed.status_bar_shown(), "the bar says them while the panel is closed");
    assert_eq!(closed.insets().bottom, chrome::BOTTOM);
    let open = only_panel_items(true);
    assert!(!open.status_bar_shown(), "the open panel already says them all");
    assert_eq!(open.insets().bottom, 0.0);
}
