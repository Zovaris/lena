//! macOS notifications for what tabs ask for (see `activity`): an agent waiting for you, a long
//! command that finished, a program's own OSC 9/777/99 request. A click brings the window
//! forward on the tab that posted.
//!
//! Where they go is a [`Channel`]; [`System`] is Notification Center. [`route`] decides between
//! it and a toast in the window (`chrome::toast`), so a notice shows in one place only.

use std::sync::Mutex;

use rune::Waker;
use rune_notify::Notification;

use crate::activity::{Notice, Reason};
use crate::settings::Notify;

/// The user-info key carrying the posting tab's shell pid.
const PID: &str = "pid";

/// Shell pids of tabs whose notification was clicked, until `poll` takes them.
static CLICKS: Mutex<Vec<u32>> = Mutex::new(Vec::new());

/// Starts listening for clicks; `wake` runs the app's `poll`, which takes them with
/// [`take_clicks`].
pub fn listen(wake: Waker) {
    rune_notify::on_click(move |click| {
        if let Some(pid) = click.get(PID).and_then(|p| p.parse().ok()) {
            CLICKS.lock().unwrap_or_else(|e| e.into_inner()).push(pid);
            wake();
        }
    });
}

/// The shell pids of tabs whose notification was clicked since the last call.
pub fn take_clicks() -> Vec<u32> {
    std::mem::take(&mut *CLICKS.lock().unwrap_or_else(|e| e.into_inner()))
}

/// Brings the window forward, after a click.
pub fn bring_to_front() {
    rune_notify::bring_to_front();
}

/// Whether the window is in front and focused.
pub fn app_focused() -> bool {
    rune_notify::app_focused()
}

/// Where a notice shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Route {
    /// Nowhere: notifications are off, or you are looking at the pane.
    None,
    /// A toast in the window.
    InApp,
    /// Notification Center.
    System,
}

/// Where a notice from a pane goes: nowhere while the window has focus and the pane shows;
/// else a toast, or Notification Center while the window lacks focus and the setting allows it.
pub fn route(notify: Notify, pane_visible: bool, window_focused: bool) -> Route {
    match notify {
        Notify::Off => Route::None,
        _ if pane_visible && window_focused => Route::None,
        Notify::All if !window_focused => Route::System,
        _ => Route::InApp,
    }
}

/// The notification's title and body.
pub fn text(notice: &Notice) -> (String, String) {
    let folder = notice.folder.as_deref();
    let body = match (notice.reason, folder) {
        (Reason::Waiting, None) => crate::t!("notify.waiting").to_string(),
        (Reason::Waiting, Some(folder)) => crate::t!("notify.waiting-in", folder = folder),
        (Reason::Finished(None | Some(0)), None) => crate::t!("notify.finished").to_string(),
        (Reason::Finished(None | Some(0)), Some(folder)) => crate::t!("notify.finished-in", folder = folder),
        (Reason::Finished(Some(code)), None) => crate::t!("notify.failed", code = code),
        (Reason::Finished(Some(code)), Some(folder)) => crate::t!("notify.failed-in", code = code, folder = folder),
        (Reason::AgentDone, None) => crate::t!("notify.agent-done").to_string(),
        (Reason::AgentDone, Some(folder)) => crate::t!("notify.agent-done-in", folder = folder),
        (Reason::Requested, _) => match notice.body.as_deref() {
            Some(body) if !body.is_empty() => body.to_string(),
            _ => match folder {
                None => crate::t!("notify.notification").to_string(),
                Some(folder) => crate::t!("notify.notification-in", folder = folder),
            },
        },
    };
    (notice.title.clone(), body)
}

/// Somewhere a notification can go. Notification Center is the one channel today; a remote one
/// (a chat bot, say) implements this too.
pub trait Channel {
    /// Delivers a notification titled `title` saying `body`, for the tab whose shell is `pid`
    /// (so a click can come back to it), with the system's sound when `sound`.
    fn send(&self, id: &str, title: &str, body: &str, pid: Option<u32>, sound: bool);
}

/// macOS Notification Center through `UNUserNotificationCenter`, which needs a `.app` bundle
/// with a bundle identifier (an ad-hoc signature is enough). Run bare, it falls back to
/// `osascript`, whose notifications show but do not report clicks.
pub struct System;

impl Channel for System {
    fn send(&self, id: &str, title: &str, body: &str, pid: Option<u32>, sound: bool) {
        if rune_notify::available() {
            // Notification Center plays the sound itself, and keeps quiet under Focus.
            let mut n = Notification::new(id, title).body(body).sound(sound);
            if let Some(pid) = pid {
                n = n.info(PID, pid.to_string());
            }
            rune_notify::post(&n);
        } else if !rune_notify::is_headless() {
            osascript(title, body);
        }
    }
}

/// Posts `notice` for the tab whose shell is `pid` on every channel.
pub fn post(channels: &[Box<dyn Channel>], notice: &Notice, pid: Option<u32>, sound: bool) {
    let (title, body) = text(notice);
    let id = format!("tab-{}-{:?}", pid.unwrap_or(0), notice.reason);
    for channel in channels {
        channel.send(&id, &title, &body, pid, sound);
    }
}

/// Shows a notification through AppleScript, for an app not running from a bundle.
fn osascript(title: &str, body: &str) {
    let quote = |s: &str| format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""));
    let script = format!("display notification {} with title {}", quote(body), quote(title));
    let _ = std::thread::Builder::new().name("notify".into()).spawn(move || {
        let _ = std::process::Command::new("osascript").args(["-e", &script]).status();
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn notice(reason: Reason, body: Option<&str>) -> Notice {
        Notice {
            reason,
            title: "claude".into(),
            body: body.map(Into::into),
            folder: Some("terminal".into()),
            took: None,
        }
    }

    #[test]
    fn notices_go_in_app_while_focused_and_to_macos_while_not() {
        use Route::*;
        // You are looking at the pane: nothing.
        assert_eq!(route(Notify::All, true, true), None);
        assert_eq!(route(Notify::InApp, true, true), None);
        // The window has focus, the pane is out of sight: a toast.
        assert_eq!(route(Notify::All, false, true), InApp);
        assert_eq!(route(Notify::InApp, false, true), InApp);
        // The window lacks focus: Notification Center, unless only in-app is wanted.
        assert_eq!(route(Notify::All, false, false), System);
        assert_eq!(route(Notify::All, true, false), System);
        assert_eq!(route(Notify::InApp, false, false), InApp);
        // Off: never.
        for (visible, focused) in [(true, true), (true, false), (false, true), (false, false)] {
            assert_eq!(route(Notify::Off, visible, focused), None);
        }
    }

    #[test]
    fn bodies_say_what_happened_and_where() {
        let body = |n: Notice| text(&n).1;
        assert_eq!(body(notice(Reason::Waiting, None)), "Waiting for you in terminal");
        assert_eq!(body(notice(Reason::Finished(Some(0)), None)), "Finished in terminal");
        assert_eq!(
            body(notice(Reason::Finished(Some(101)), None)),
            "Failed with exit 101 in terminal"
        );
        assert_eq!(body(notice(Reason::Requested, Some("Approve edit?"))), "Approve edit?");
        assert_eq!(body(notice(Reason::AgentDone, None)), "Done in terminal");
        let mut n = notice(Reason::Waiting, None);
        n.folder = None;
        assert_eq!(text(&n), ("claude".into(), "Waiting for you".into()));
    }
}
