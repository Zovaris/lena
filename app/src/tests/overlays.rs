//! The help overlay, the palette and the one-modal rule.

use super::*;

#[test]
fn the_help_overlay_toggles_and_filters() {
    let mut s = init();
    chrome_scene(&mut s);
    assert_eq!(s.run(Action::Help), Outcome::Done);
    let rt = frame_with(s);
    assert!(rt.presented("help").is_some());
    assert!(rt.presented("help-group-tabs").is_some());
    assert!(rt.presented("help-check-updates").is_some());
    let mut s = rt.state;
    s.help.as_mut().unwrap().query = "check for updates".into();
    let rt = frame_with(s);
    assert!(
        rt.presented("help-group-no-shortcut-check-for-updates").is_some(),
        "a palette-only action says it has no shortcut"
    );
    let mut s = rt.state;
    s.help.as_mut().unwrap().query = "split".into();
    let rt = frame_with(s);
    assert!(rt.presented("help-group-tabs").is_none());
    assert!(rt.presented("help-group-panes").is_some());
    let mut s = rt.state;
    s.run(Action::Help);
    assert!(frame_with(s).presented("help").is_none());
}

#[test]
fn only_one_modal_is_open_at_a_time() {
    let modals = |s: &State| (s.modal, s.help.is_some(), s.picker.is_some());
    let mut rt = frame(chrome_scene);
    rt.update(|s, tx| {
        s.run(Action::Help);
        assert_eq!(modals(s), (false, true, false));
        let comma = KeyEvent {
            key: Key::Command(','),
            mods: rune::Mods {
                cmd: true,
                ..rune::Mods::default()
            },
        };
        on_key(s, &comma, tx);
        assert_eq!(modals(s), (true, false, false), "⌘, closes help, then opens settings");
    });
    let mut s = rt.state;
    s.run(Action::Palette);
    assert_eq!(modals(&s), (false, false, true));
    s.run(Action::Settings);
    assert_eq!(modals(&s), (true, false, false));
    s.run(Action::Help);
    assert_eq!(modals(&s), (false, true, false));
    s.run(Action::Projects);
    assert_eq!(modals(&s), (false, false, true));
}

#[test]
fn the_palette_toggles_and_runs_what_is_picked() {
    let mut s = init();
    s.run(Action::Palette);
    assert_eq!(s.picker.as_ref().map(|p| p.kind), Some(picker::Kind::Palette));
    s.run(Action::Projects);
    assert_eq!(s.picker.as_ref().map(|p| p.kind), Some(picker::Kind::Projects));
    s.run(Action::Projects);
    assert!(s.picker.is_none(), "the same shortcut closes it");

    s.run(Action::Palette);
    let mut rt = frame_with(s);
    rt.frame(0.016);
    assert!(rt.presented("picker").is_some());
    assert!(rt.presented("picker-item-0").is_some());
    rt.pointer_down(20.0, 300.0);
    rt.frame(0.032);
    rt.pointer_up(20.0, 300.0);
    rt.frame(0.048);
    assert!(rt.state.picker.is_none(), "a press outside closes it");
}
