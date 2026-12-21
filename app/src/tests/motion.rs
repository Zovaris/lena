//! How the floating parts of the window come and go.

use super::*;
use crate::activity::Signal;

/// The opacity `key` is drawn at, if it is drawn.
fn opacity(rt: &Runtime<State>, key: &str) -> Option<f32> {
    rt.presented(key).map(|(_, o)| o)
}

#[test]
fn a_git_card_opened_with_a_click_fades_in_over_the_instant_view() {
    let mut rt = git_frame("git-a");
    let active = rt.state.active;
    rt.update(move |s, _| s.tabs[active].focused_mut().git.as_mut().unwrap().help = true);
    rt.frame(1.0 / 120.0);
    let first = opacity(&rt, "git-help").expect("the card shows");
    assert!(first < 0.99, "the card starts faded, not whole: {first}");
    rt.frame(0.3);
    assert_eq!(opacity(&rt, "git-help"), Some(1.0));
}

#[test]
fn the_last_toast_fades_out_instead_of_vanishing_with_its_stack() {
    let mut s = init();
    chrome_scene(&mut s);
    s.active = 0;
    s.settings.long_command = 0;
    s.window_focused = true;
    s.tabs[1]
        .focused_mut()
        .queue_signals(vec![Signal::CommandStart, Signal::CommandEnd(Some(2))]);
    track(&mut s);
    let id = s.toasts.items()[0].id;
    let mut rt = frame_with(s);
    rt.frame(0.3);
    rt.update(move |s, _| {
        s.toasts.dismiss(id);
    });
    rt.frame(1.0 / 120.0);
    let leaving = opacity(&rt, "toasts-and-banner").expect("the stack is still leaving");
    assert!(leaving < 1.0, "it fades: {leaving}");
    rt.frame(0.3);
    assert!(rt.presented("toasts-and-banner").is_none(), "and then it is gone");
}
