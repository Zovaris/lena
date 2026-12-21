//! How the floating parts of the window come and go.

use super::*;
use crate::activity::Signal;

/// The opacity `key` is drawn at, if it is drawn.
fn opacity(rt: &Runtime<State>, key: &str) -> Option<f32> {
    rt.presented(key).map(|(_, o)| o)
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
