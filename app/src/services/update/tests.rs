use super::*;

fn release(tag: &str) -> Release {
    Release {
        tag: tag.into(),
        ..Release::default()
    }
}

#[test]
fn both_ways_ask_about_the_same_repository() {
    let (owner, name) = REPO.split_once('/').expect("owner/name");
    assert!(!owner.is_empty() && !name.is_empty() && !name.contains('/'));
    assert_eq!(
        LATEST_URL,
        format!("https://api.github.com/repos/{REPO}/releases/latest")
    );
}

#[test]
fn versions_compare_by_number() {
    assert!(newer("v0.2.0", "0.1.9"));
    assert!(newer("1.10.0", "1.9.3"));
    assert!(!newer("v0.1.0", "0.1.0"));
    assert!(!newer("0.1", "0.1.0"));
    assert!(!newer("v0.0.9", "0.1.0"));
}

#[test]
fn pre_releases_come_before_their_release() {
    assert!(newer("0.2.0", "0.2.0-rc.1"));
    assert!(!newer("0.2.0-rc.1", "0.2.0"));
    assert!(newer("0.2.0-rc.2", "0.2.0-rc.1"));
    assert!(newer("0.2.0-rc.10", "0.2.0-rc.9"));
    assert!(newer("0.2.0-beta", "0.2.0-alpha"));
    assert!(newer("0.2.0-alpha.1", "0.2.0-alpha"));
    assert!(newer("0.2.0-rc.1", "0.1.9"));
    assert!(!newer("0.1.0+build.5", "0.1.0"));
}

#[test]
fn the_automatic_check_runs_at_most_once_a_day() {
    let day = DAILY.as_secs();
    assert!(due_at(10 * day, None));
    assert!(!due_at(10 * day, Some(10 * day - 60)));
    assert!(due_at(10 * day, Some(9 * day)));
    assert!(
        due_at(10 * day, Some(11 * day)),
        "a clock set back does not stop it for good"
    );
}

#[test]
fn the_installer_line_names_the_repository() {
    assert!(SCRIPT_UPGRADE.contains("Zovaris/lena/main/install.sh"));
}

#[test]
fn the_verdict_covers_no_releases_and_failures() {
    assert_eq!(
        verdict("0.1.0", Ok(Some(release("v0.2.0")))),
        Status::Available(release("v0.2.0"))
    );
    assert_eq!(verdict("0.2.0", Ok(Some(release("v0.2.0")))), Status::UpToDate);
    assert_eq!(verdict("0.2.0", Ok(None)), Status::NoReleases);
    assert_eq!(
        verdict("0.2.0", Err(Failure::Offline)),
        Status::Failed(Failure::Offline)
    );
    assert!(Status::NoReleases.message().contains("no releases yet"));
}

#[test]
fn the_rest_api_answer_is_classified() {
    let json = r#"{"tag_name":"v9.0.0","body":"notes","assets":[]}"#;
    assert_eq!(
        classify("200", json),
        Ok(Some(Release {
            tag: "v9.0.0".into(),
            notes: "notes".into(),
            assets: vec![]
        }))
    );
    assert_eq!(classify("404", "{}"), Ok(None));
    assert_eq!(
        classify("403", r#"{"message":"API rate limit exceeded for 1.2.3.4."}"#),
        Err(Failure::RateLimited)
    );
    assert_eq!(classify("429", "Rate limit"), Err(Failure::RateLimited));
    assert_eq!(classify("403", "forbidden"), Err(Failure::Unexpected));
    assert_eq!(classify("000", ""), Err(Failure::Offline));
    assert_eq!(classify("200", "<html>"), Err(Failure::Unexpected));
}

#[test]
fn a_click_shows_every_answer() {
    let mut u = Updater {
        status: Status::Checking,
        ..Updater::default()
    };
    u.answer(Err(Failure::RateLimited), false, 100);
    assert_eq!(u.status, Status::Failed(Failure::RateLimited));
    assert_eq!(u.checked, None, "a failed check does not count");
    u.answer(Ok(Some(release("v0.0.1"))), false, 200);
    assert_eq!((u.status.clone(), u.checked), (Status::UpToDate, Some(200)));
    u.answer(Ok(Some(release("v99.0.0"))), false, 300);
    assert_eq!(u.status, Status::Available(release("v99.0.0")));
    assert!(!u.banner, "the page that asked shows it");
}

#[test]
fn the_daily_check_only_speaks_up_about_a_newer_release() {
    let mut u = Updater::default();
    u.answer(Err(Failure::Offline), true, 100);
    assert_eq!(u.status, Status::Idle, "offline stays silent");
    u.answer(Ok(Some(release("v0.0.1"))), true, 100);
    assert_eq!(u.status, Status::UpToDate);
    assert!(!u.banner);
    u.answer(Ok(Some(release("v99.0.0"))), true, 100);
    assert_eq!(u.status, Status::Available(release("v99.0.0")));
    assert!(u.banner);
    u.later();
    assert!(!u.banner);
    assert!(u.status.release().is_some(), "Later keeps it in the settings");
}

#[test]
fn an_install_goes_through_its_steps_to_ready() {
    let r = release("v99.0.0");
    let mut u = Updater {
        status: Status::UpToDate,
        ..Updater::default()
    };
    assert_eq!(
        u.begin(Ok(Method::Bundle("/Applications/Lena.app".into()))),
        None,
        "nothing to install"
    );
    u.status = Status::Available(r.clone());
    let method = Method::Brew {
        prefix: "/opt/homebrew".into(),
        bundle: "/Applications/Lena.app".into(),
    };
    assert_eq!(u.begin(Ok(method.clone())), Some((r.clone(), method)));
    assert!(u.status.busy());
    assert!(!u.event(Event::Step(Step::Brew)));
    for i in 0..6 {
        assert!(!u.event(Event::Log(format!("line {i}"))));
    }
    assert!(!u.event(Event::Log("   ".into())));
    let Status::Installing { step, log, .. } = &u.status else {
        panic!("{:?}", u.status)
    };
    assert_eq!(*step, Step::Brew);
    assert_eq!(log, &["line 2", "line 3", "line 4", "line 5"], "the last few lines");
    assert!(u.event(Event::Done(Ok(()))));
    let ready = Status::Ready {
        release: r.clone(),
        ending: vec![],
    };
    assert_eq!(u.status, ready);
    assert!(u.banner);
    u.check(None);
    u.answer(Ok(Some(r)), false, 1);
    assert_eq!(u.status, ready, "a check does not offer the installed release again");
    u.later();
    assert!(u.banner && u.folded, "Later keeps it at hand");
}

#[test]
fn a_long_list_of_work_counts_the_rest() {
    let tab = crate::tab::TabId::next();
    let work = |n: u32| -> Vec<Work> {
        (0..n)
            .map(|i| Work {
                name: format!("job {i}"),
                at: (tab, i),
            })
            .collect()
    };
    assert_eq!(names(&work(1)), "job 0");
    assert_eq!(names(&work(3)), "job 0, job 1, job 2");
    assert_eq!(names(&work(5)), "job 0, job 1, job 2 and 2 more");
}

#[test]
fn a_failed_install_keeps_the_release_to_retry() {
    let r = release("v99.0.0");
    let mut u = Updater {
        status: Status::Available(r.clone()),
        ..Updater::default()
    };
    assert_eq!(u.begin(Err(Error::NotBundle)), None);
    assert_eq!(
        u.status,
        Status::InstallFailed {
            release: r.clone(),
            error: Error::NotBundle
        }
    );
    assert!(u.begin(Ok(Method::Bundle("/x/Lena.app".into()))).is_some(), "retry");
    assert!(!u.event(Event::Done(Err(Error::Untrusted))));
    assert_eq!(
        u.status,
        Status::InstallFailed {
            release: r.clone(),
            error: Error::Untrusted
        }
    );
    assert_eq!(u.status.release(), Some(&r));
    u.answer(Ok(Some(r.clone())), true, 1);
    assert!(
        matches!(u.status, Status::Available(_)),
        "a daily answer may bring it back to available"
    );
}

#[test]
fn a_check_waits_for_a_running_install() {
    let mut u = Updater {
        status: Status::Installing {
            release: release("v9.0.0"),
            step: Step::Downloading,
            log: vec![],
        },
        ..Updater::default()
    };
    u.check(None);
    assert!(matches!(u.status, Status::Installing { .. }));
    u.answer(Ok(None), false, 1);
    assert!(
        matches!(u.status, Status::Installing { .. }),
        "an answer does not interrupt it"
    );
}

#[test]
fn the_last_check_reads_as_a_time_ago() {
    assert_eq!(checked_label(100, 130), "Just now");
    assert_eq!(checked_label(0, 5 * 60), "5 min ago");
    assert_eq!(checked_label(0, 3 * 3600 + 5), "3 h ago");
    assert_eq!(checked_label(0, 2 * 86400), "2 d ago");
    assert_eq!(checked_label(500, 100), "Just now", "a clock set back");
}
