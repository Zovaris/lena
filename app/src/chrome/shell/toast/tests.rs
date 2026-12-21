use super::*;

fn draft(kind: Kind, pid: u32) -> Draft {
    Draft {
        kind,
        title: format!("cmd-{pid}"),
        body: String::new(),
        tab: "terminal".into(),
        pid: Some(pid),
        at: (crate::tab::TabId::next(), 0),
    }
}

#[test]
fn the_stack_keeps_the_newest_three() {
    let now = Instant::now();
    let mut t = Toasts::default();
    for pid in 1..=4 {
        t.push(draft(Kind::Done, pid), now);
    }
    let pids: Vec<_> = t.items().iter().map(|t| t.pid).collect();
    assert_eq!(pids, vec![Some(2), Some(3), Some(4)]);
}

#[test]
fn a_pane_replaces_its_own_toast_of_the_same_kind() {
    let now = Instant::now();
    let mut t = Toasts::default();
    t.push(draft(Kind::Done, 1), now);
    t.push(draft(Kind::Waiting, 1), now);
    t.push(draft(Kind::Done, 1), now);
    let kinds: Vec<_> = t.items().iter().map(|t| t.kind).collect();
    assert_eq!(kinds, vec![Kind::Waiting, Kind::Done]);
}

#[test]
fn toasts_go_after_five_seconds_unless_held() {
    let now = Instant::now();
    let mut t = Toasts::default();
    t.push(draft(Kind::Done, 1), now);
    assert_eq!(t.next_due(now), Some(SHOW_FOR));
    assert!(!t.tick(now + Duration::from_secs(4)));
    t.hold(true, now + Duration::from_secs(4));
    assert_eq!(t.next_due(now), None);
    assert!(!t.tick(now + Duration::from_secs(20)), "held toasts stay");
    t.hold(false, now + Duration::from_secs(20));
    assert!(
        !t.tick(now + Duration::from_millis(20_500)),
        "the held time is given back"
    );
    assert!(t.tick(now + Duration::from_secs(22)));
    assert!(t.is_empty());
}

#[test]
fn dismissing_takes_the_newest_or_one_by_id() {
    let now = Instant::now();
    let mut t = Toasts::default();
    t.push(draft(Kind::Done, 1), now);
    t.push(draft(Kind::Failed, 2), now);
    assert_eq!(t.dismiss_newest().and_then(|t| t.pid), Some(2));
    let id = t.items()[0].id;
    t.hold(true, now);
    assert_eq!(t.dismiss(id).and_then(|t| t.pid), Some(1));
    assert!(t.is_empty() && !t.held(), "an empty stack holds nothing");
    assert_eq!(t.dismiss_newest(), None);
}

#[test]
fn drafts_say_what_happened_and_cut_long_commands() {
    let notice = |reason, title: &str| Notice {
        reason,
        title: title.into(),
        body: None,
        folder: None,
        took: Some(Duration::from_secs(42)),
    };
    let d = Draft::of(
        &notice(Reason::Finished(Some(0)), "cargo"),
        "api".into(),
        Some(7),
        (crate::tab::TabId::next(), 0),
    );
    assert_eq!((d.kind, d.body.as_str()), (Kind::Done, "Finished in 42s"));
    let d = Draft::of(
        &notice(Reason::Finished(Some(101)), "cargo"),
        "api".into(),
        None,
        (crate::tab::TabId::next(), 0),
    );
    assert_eq!((d.kind, d.body.as_str()), (Kind::Failed, "Exit 101 after 42s"));
    let d = Draft::of(
        &notice(Reason::Waiting, "claude"),
        "api".into(),
        None,
        (crate::tab::TabId::next(), 0),
    );
    assert_eq!((d.kind, d.body.as_str()), (Kind::Waiting, "Waiting for you"));
    let long = "x".repeat(80);
    let d = Draft::of(
        &notice(Reason::Finished(None), &long),
        "api".into(),
        None,
        (crate::tab::TabId::next(), 0),
    );
    assert_eq!(d.title.chars().count(), TITLE_CHARS);
    assert!(d.title.ends_with('…'));
}
