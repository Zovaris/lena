//! The updater in the window: the banner, its buttons and the Updates section of the settings.

use super::*;
use crate::update::{Error, Status, Step, Updater, Work};
use rune::{Shell, Tx};

#[test]
fn later_hides_the_banner_but_keeps_the_release_in_the_settings() {
    let mut rt = frame(|s| banner_scene(s, Status::Available(sample_release())));
    assert!(rt.presented("update-banner").is_some());
    assert!(rt.presented("update-banner-install").is_some());
    rt.click("update-banner-later");
    assert!(rt.presented("update-banner").is_none());
    assert!(!rt.state.updater.banner);
    assert_eq!(rt.state.updater.status, Status::Available(sample_release()));
}

#[test]
fn release_notes_open_the_general_page() {
    let mut rt = frame(|s| banner_scene(s, Status::Available(sample_release())));
    rt.click("update-banner-notes");
    assert!(rt.state.settings_open());
    assert_eq!(rt.state.section, chrome::settings_view::Section::General);
    assert!(rt.presented("update-notes").is_some());
    assert!(rt.presented("update-install").is_some());
    assert!(rt.presented("update-banner").is_none(), "the page shows it instead");
}

#[test]
fn the_banner_sits_under_the_toasts() {
    let mut s = init();
    banner_scene(&mut s, Status::Available(sample_release()));
    let at = s.focused_at();
    s.toasts.push(
        chrome::toast::Draft {
            kind: chrome::toast::Kind::Done,
            title: "cargo build".into(),
            body: "Finished in 12s".into(),
            tab: "lena".into(),
            pid: None,
            at,
        },
        std::time::Instant::now(),
    );
    let rt = frame_with(s);
    let toast = rect(&rt, "toast-1");
    let banner = rect(&rt, "update-banner");
    assert!(toast[1] + toast[3] <= banner[1], "{toast:?} above {banner:?}");
    // The banner grows to fit its labels, so the column lines up on its right edge.
    assert_eq!(toast[0] + toast[2], banner[0] + banner[2], "one column");
    assert!(banner[2] >= toast[2], "{toast:?} no wider than {banner:?}");
}

#[test]
fn check_for_updates_opens_the_general_page() {
    let mut s = init();
    chrome_scene(&mut s);
    // An install is running, so the check waits instead of asking GitHub from a test.
    let installing = Status::Installing {
        release: sample_release(),
        step: Step::Downloading,
        log: vec![],
    };
    s.updater.status = installing.clone();
    s.section = chrome::settings_view::Section::Appearance;
    assert_eq!(s.run(Action::CheckUpdates), Outcome::Done);
    assert!(s.settings_open());
    assert_eq!(s.section, chrome::settings_view::Section::General);
    assert_eq!(s.updater.status, installing);
    let rt = frame_with(s);
    assert!(rt.presented("update-check-now").is_none(), "no check while installing");
    assert!(rt.presented("update-status").is_some());
}

#[test]
fn a_failed_install_offers_the_command_that_fixes_it() {
    let rt = frame(|s| {
        updates_scene(
            s,
            Status::InstallFailed {
                release: sample_release(),
                error: Error::Untrusted,
            },
        )
    });
    assert!(rt.presented("update-fix").is_some());
    assert!(rt.presented("update-install").is_some(), "Try Again");
}

/// Puts a real `sleep 600` in tab `i`.
fn busy(s: &mut State, i: usize) {
    let pane = &mut s.tabs[i].panes[0];
    pane.argv = vec!["/bin/sleep".into(), "600".into()];
    pane.start(std::sync::Arc::new(|| {}));
    assert!(pane.pid().is_some());
}

/// The window when an install has just ended well, after the poll that hears of it.
fn installed(prepare: fn(&mut State)) -> Runtime<State> {
    let mut s = init();
    s.probing = false;
    prepare(&mut s);
    s.updater = Updater::finishing(sample_release(), Ok(()));
    let mut rt = frame_with(s);
    polled(&mut rt);
    rt
}

fn polled(rt: &mut Runtime<State>) {
    rt.update(|s: &mut State, tx: &mut Tx| {
        poll(s, 0.0, tx);
    });
    rt.frame(0.1);
}

fn ending(rt: &Runtime<State>) -> Vec<String> {
    match &rt.state.updater.status {
        Status::Ready { ending, .. } => ending.iter().map(|w: &Work| w.name.clone()).collect(),
        status => panic!("{status:?}"),
    }
}

#[test]
fn an_update_with_nothing_running_restarts_on_its_own() {
    let rt = installed(|_| {});
    assert_eq!(rt.shell_request, Some(Shell::Relaunch));
    assert_eq!(rt.state.updater.status, Status::Restarting);
}

#[test]
fn an_update_never_ends_running_work_unasked() {
    let mut rt = installed(|s| busy(s, 0));
    assert_eq!(rt.shell_request, None);
    assert!(!rt.state.tabs[0].panes[0].exited());
    assert_eq!(ending(&rt), ["sleep 600"]);
    // It named what ends, so its button is the answer.
    rt.click("update-banner-restart");
    assert_eq!(rt.shell_request, Some(Shell::Relaunch));
}

#[test]
fn later_folds_the_ready_update_and_its_button_asks() {
    let mut rt = installed(|s| busy(s, 0));
    rt.click("update-banner-later");
    rt.frame(0.2);
    assert!(rt.presented("update-banner-restart").is_some(), "still at hand");
    assert!(rt.presented("update-banner-later").is_none());
    rt.click("update-banner-restart");
    rt.frame(0.3);
    assert_eq!(rt.shell_request, None, "the line did not say what runs");
    rt.resolve_popup(Some("cancel")).expect("it asks");
    rt.frame(0.4);
    assert_eq!(rt.shell_request, None);
    rt.click("update-banner-restart");
    rt.frame(0.5);
    rt.resolve_popup(Some("close")).expect("it asks again");
    rt.frame(0.6);
    assert_eq!(rt.shell_request, Some(Shell::Relaunch));
}

#[test]
fn work_started_since_the_question_is_asked_about() {
    let mut rt = installed(|s| busy(s, 0));
    rt.state.open_tab();
    busy(&mut rt.state, 1);
    // The banner on screen still names one of them.
    rt.click("update-banner-restart");
    rt.frame(0.2);
    assert_eq!(rt.shell_request, None);
    assert_eq!(ending(&rt).len(), 2);
    rt.resolve_popup(Some("close")).expect("it asks");
    rt.frame(0.3);
    assert_eq!(rt.shell_request, Some(Shell::Relaunch));
}

#[test]
fn the_ready_update_waits_in_the_settings_too() {
    let mut rt = installed(|s| busy(s, 0));
    rt.state.tabs[0].panes[0].term = None;
    polled(&mut rt);
    assert_eq!(ending(&rt), [""; 0], "it ended");
    assert_eq!(rt.shell_request, None, "the user says when, once asked");
    rt.state.open_settings();
    rt.state.section = chrome::settings_view::Section::General;
    let mut rt = frame_sized(rt.state, (1200.0, 1400.0));
    assert!(rt.presented("update-install").is_none());
    rt.click("update-restart");
    assert_eq!(rt.shell_request, Some(Shell::Relaunch));
}

#[test]
fn the_ready_banner_stays_above_the_status_bar_in_every_language() {
    for scene in ["update-banner-ready", "es-update-banner-ready"] {
        let mut s = init();
        SCENES.iter().find(|(name, _)| *name == scene).unwrap().1(&mut s);
        let mut rt = frame_with(s);
        polled(&mut rt);
        let [_, y, _, h] = rect(&rt, "update-banner");
        let room = SIZE.1 - rt.state.insets().bottom;
        assert!(y + h < room, "{scene}: {} runs past {room}", y + h);
    }
}
