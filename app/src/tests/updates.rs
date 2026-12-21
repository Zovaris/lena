//! The updater in the window: the banner, its buttons and the Updates section of the settings.

use super::*;
use crate::update::{Error, Status, Step};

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
    let at = (s.active, s.tabs[s.active].panes[0].id);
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
