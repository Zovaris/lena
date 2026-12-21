//! The settings dialog and the font size shortcuts.

use super::*;

#[test]
fn every_settings_section_fits_inside_the_dialog() {
    for section in chrome::settings_view::Section::ALL {
        let mut state = init();
        state.open_settings();
        state.section = section;
        let rt = frame_with(state);
        let [x, ..] = rect(&rt, "settings-nav");
        let w = chrome::settings_view::W;
        let [cx, _, cw, _] = rect(&rt, "settings-content");
        assert!(cx + cw <= x + w + 0.5, "{section:?}: content runs past the dialog");
        for key in ["ssh-tint", "show-ip", "shell-integration", "status-bar", "ligatures"] {
            if let Some(([rx, _, rw, _], _)) = rt.presented(key) {
                assert!(rx + rw <= x + w - 8.0, "{section:?}: {key} is clipped");
            }
        }
    }
}

#[test]
fn the_settings_open_from_the_gear_apply_live_and_close_on_escape() {
    let mut state = init();
    chrome_scene(&mut state);
    let mut rt = frame_sized(state, (1200.0, 1200.0));
    rt.click("settings");
    rt.frame(0.1);
    assert!(rt.state.settings_open());
    rect(&rt, "settings");
    rt.click("settings-nav-layout");
    rt.frame(0.15);
    rt.click("preset-minimal");
    rt.frame(0.2);
    assert!(
        !rt.state.sidebar && rt.state.settings.status_bar,
        "Minimal keeps a short bar"
    );
    rt.click("settings-nav-appearance");
    rt.frame(0.3);
    rt.click("font-size-up");
    rt.frame(0.4);
    assert_eq!(rt.state.settings.font_size, theme::DEFAULT_SIZE + 1.0);
    rt.key(KeyEvent {
        key: Key::Escape,
        mods: rune::Mods::default(),
    });
    rt.frame(0.5);
    assert!(!rt.state.settings_open());
}

#[test]
fn font_size_shortcuts_step_and_reset_within_range() {
    let mut s = init();
    s.set_font_size(theme::MAX_SIZE);
    s.step_font_size(1.0);
    assert_eq!(s.settings.font_size, theme::MAX_SIZE);
    s.set_font_size(1.0);
    assert_eq!(s.settings.font_size, theme::MIN_SIZE);
    s.step_opacity(-1.0);
    assert_eq!(s.settings.opacity, 0.5);
}

#[test]
fn the_mode_tiles_are_small_and_start_at_the_section_edge() {
    let mut state = init();
    state.open_settings();
    state.section = chrome::settings_view::Section::Appearance;
    let rt = frame_with(state);
    let modes = rect(&rt, "appearance-modes");
    let section = rect(&rt, "section-mode");
    assert_eq!(modes[0], section[0], "aligned left with the section");
    let tile = rect(&rt, "appearance-system");
    assert!(tile[2] <= 90.0 && tile[3] <= 80.0, "small tiles, label below: {tile:?}");
}

#[test]
fn a_font_from_the_list_becomes_the_terminal_font() {
    let mut state = init();
    chrome_scene(&mut state);
    state.open_settings();
    state.section = chrome::settings_view::Section::Appearance;
    crate::chrome::settings_view::SCROLL_END.store(true, std::sync::atomic::Ordering::Relaxed);
    let mut rt = frame_sized(state, (1200.0, 1200.0));
    rt.click("font-1");
    rt.frame(0.1);
    assert_eq!(rt.state.settings.font_family, "Menlo");
    assert!(theme::families().starts_with("Menlo, "));
    assert_eq!(
        rt.state.settings.value(settings::Key::FontFamily).as_deref(),
        Some("Menlo")
    );
}

/// Presses Return in the font search holding `query`, with Menlo set: the font after it.
fn font_after_return(query: &str) -> String {
    let mut state = init();
    state.open_settings();
    state.section = chrome::settings_view::Section::Appearance;
    state.settings.font_family = "Menlo".into();
    state.fonts.query = rune::TextEdit::new(query);
    let mut rt = frame_sized(state, (1200.0, 1200.0));
    rt.click("font-search-input");
    rt.frame(0.1);
    rt.key(KeyEvent {
        key: Key::Enter,
        mods: rune::Mods::default(),
    });
    rt.frame(0.2);
    rt.state.settings.font_family.clone()
}

#[test]
fn return_in_the_font_search_picks_the_first_match_or_nothing() {
    assert_eq!(font_after_return("sf"), "SF Mono");
    assert_eq!(font_after_return(""), "Menlo", "nothing typed picks nothing");
    assert_eq!(font_after_return("  "), "Menlo");
    assert_eq!(font_after_return("no such font"), "Menlo", "no match picks nothing");
}

#[test]
fn the_font_search_narrows_the_list() {
    let mut state = init();
    state.open_settings();
    state.section = chrome::settings_view::Section::Appearance;
    state.fonts.query = rune::TextEdit::new("sf");
    let rt = frame_with(state);
    assert!(rt.presented("font-search").is_some());
    assert!(rt.presented("font-1").is_none(), "only SF Mono matches");
    assert!(rt.presented("font-loading").is_none());
}
