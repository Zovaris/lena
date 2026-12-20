//! Notices from panes: a toast in the window, Notification Center or nothing, by focus and
//! visibility.

use super::*;
use crate::activity::Signal;
use crate::settings::Notify;

/// The chrome scene with tab 0 in front, every command long enough to notify, and a failed
/// command ending in tab 1 and another in the visible tab 0.
fn ended(notify: Notify, focused: bool) -> State {
    let mut s = init();
    chrome_scene(&mut s);
    s.active = 0;
    s.settings.notify = notify;
    s.settings.long_command = 0;
    s.window_focused = focused;
    for i in [0, 1] {
        s.tabs[i]
            .focused_mut()
            .queue_signals(vec![Signal::CommandStart, Signal::CommandEnd(Some(2))]);
    }
    track(&mut s);
    s
}

#[test]
fn a_tab_out_of_sight_shows_a_toast_while_the_window_has_focus() {
    let s = ended(Notify::All, true);
    let toasts = s.toasts.items();
    assert_eq!(toasts.len(), 1, "the visible tab's command does not notify");
    assert_eq!(toasts[0].kind, chrome::toast::Kind::Failed);
    assert_eq!(toasts[0].tab, s.tabs[1].title());
    let key = format!("toast-{}", toasts[0].id);
    assert!(frame_with(s).presented(&key).is_some());
}

#[test]
fn without_focus_notices_go_to_macos_not_the_window() {
    assert!(ended(Notify::All, false).toasts.is_empty());
    assert_eq!(ended(Notify::InApp, false).toasts.items().len(), 2);
    assert!(ended(Notify::Off, true).toasts.is_empty());
}

/// Sends `key` through the app's key handler; true when it took it.
fn press(rt: &mut Runtime<State>, key: Key) -> bool {
    let ev = KeyEvent {
        key,
        mods: rune::Mods::default(),
    };
    let mut took = false;
    rt.update(|s, tx| took = on_key(s, &ev, tx));
    took
}

#[test]
fn held_toasts_take_return_and_escape_and_free_them_otherwise() {
    let mut s = ended(Notify::InApp, false);
    s.toasts.hold(true, std::time::Instant::now());
    let mut rt = frame_with(s);
    assert!(press(&mut rt, Key::Enter));
    assert_eq!(rt.state.active, 1, "Return goes to the newest toast's tab");
    assert_eq!(rt.state.toasts.items().len(), 1);
    assert!(press(&mut rt, Key::Escape));
    assert!(rt.state.toasts.is_empty(), "Escape dismisses the newest");

    let mut rt = frame_with(ended(Notify::All, true));
    press(&mut rt, Key::Escape);
    assert_eq!(rt.state.toasts.items().len(), 1, "not held, keys go to the terminal");
}
