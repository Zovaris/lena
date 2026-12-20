use super::*;

#[test]
fn sources_merge_with_each_name_once_and_offline_tailnets_hidden() {
    let mut hosts = sample();
    let all = hosts.all();
    let names: Vec<(&str, Kind)> = all.iter().map(|h| (h.name.as_str(), h.kind)).collect();
    assert_eq!(
        names,
        [
            ("web-1", Kind::Saved),
            ("staging", Kind::Saved),
            ("github.com", Kind::Config),
            ("db-prod", Kind::Config),
            ("forge", Kind::Config),
            ("mini", Kind::Tailscale),
            ("nas", Kind::Tailscale),
            ("phone", Kind::Tailscale),
            ("pi", Kind::Tailscale),
            ("build-box", Kind::Recent),
        ]
    );
    assert_eq!(all[8].online, Some(false));
    hosts.tailnet.as_mut().unwrap().state = "Stopped".into();
    assert!(hosts.all().iter().all(|h| h.kind != Kind::Tailscale));
}

#[test]
fn each_kind_connects_its_own_way() {
    let all = sample().all();
    let argv = |name: &str| all.iter().find(|h| h.name == name).unwrap().argv().join(" ");
    assert_eq!(argv("web-1"), "ssh -p 2222 deploy@10.0.4.12");
    assert_eq!(argv("staging"), "ssh ops@staging.example.com");
    assert_eq!(argv("db-prod"), "ssh db-prod", "ssh applies the config itself");
    assert_eq!(argv("mini"), "ssh mini.tail1234.ts.net");
    assert_eq!(argv("build-box"), "ssh build-box");
    let address = |name: &str| all.iter().find(|h| h.name == name).unwrap().address();
    assert_eq!(address("web-1"), "deploy@10.0.4.12:2222");
    assert_eq!(address("build-box"), "build-box");
}

#[test]
fn only_hosts_that_answer_ssh_can_be_connected_to() {
    let mut hosts = sample();
    let reach =
        |hosts: &Hosts| -> Vec<(String, Reach)> { hosts.all().into_iter().map(|h| (h.name, h.reach)).collect() };
    let all = reach(&hosts);
    let of = |name: &str| all.iter().find(|(n, _)| n == name).unwrap().1;
    assert_eq!(of("github.com"), Reach::GitOnly, "a known Git service");
    assert_eq!(of("forge"), Reach::GitOnly, "its user is git");
    assert_eq!(of("db-prod"), Reach::Ssh);
    assert_eq!(of("mini"), Reach::Ssh, "runs Tailscale SSH");
    assert_eq!(of("nas"), Reach::Ssh, "port 22 answered");
    assert_eq!(of("phone"), Reach::NoSsh, "port 22 did not answer");
    assert_eq!(of("pi"), Reach::Offline);

    let names = |hs: Vec<Host>| hs.into_iter().map(|h| h.name).collect::<Vec<_>>();
    assert_eq!(
        names(hosts.connectable()),
        ["web-1", "staging", "db-prod", "mini", "nas", "build-box"],
        "the picker lists only these"
    );
    let sections = hosts.sections();
    assert_eq!(
        names(sections.pinned),
        ["db-prod", "mini"],
        "pinned hosts, in pin order"
    );
    assert_eq!(names(sections.ssh), ["web-1", "staging", "build-box"]);
    assert_eq!(names(sections.devices), ["nas"]);
    hosts.show_all = true;
    let sections = hosts.sections();
    assert_eq!(sections.ssh.len(), 5);
    assert_eq!(names(sections.devices), ["nas", "phone", "pi"]);

    hosts.show_all = false;
    hosts.ports.clear();
    let devices = hosts.sections().devices;
    assert_eq!(
        names(devices.clone()),
        ["nas", "phone"],
        "unchecked peers show while being asked"
    );
    assert!(devices.iter().all(|h| h.reach == Reach::Checking));
    hosts.show(true);
    assert!(hosts.probe.is_none(), "no waker, so no network in tests");
}

#[test]
fn git_services_are_known_by_name_address_or_user() {
    assert!(git_only("GitLab.com", None, None));
    assert!(git_only("work", Some("ssh.dev.azure.com"), None));
    assert!(git_only("mirror", Some("10.0.0.2"), Some("git")));
    assert!(!git_only("box", Some("10.0.0.2"), Some("me")));
}

#[test]
fn recent_hosts_move_to_the_front_once() {
    let mut hosts = Hosts::default();
    assert!(hosts.remember("a"));
    assert!(hosts.remember("b"));
    assert!(!hosts.remember("b"), "already the most recent");
    assert!(hosts.remember("a"));
    assert_eq!(hosts.recent, ["a", "b"]);
    for i in 0..20 {
        hosts.remember(&format!("h{i}"));
    }
    assert_eq!(hosts.recent.len(), RECENT);
    assert_eq!(recent("x\n\ny\nx\n"), ["x", "y"]);
}

#[test]
fn the_form_adds_edits_and_removes_saved_hosts() {
    let mut hosts = Hosts::default();
    hosts.draft.name = TextEdit::new("box");
    hosts.draft.port = TextEdit::new("http");
    assert!(!hosts.save_draft());
    assert!(hosts.draft.error.as_deref().unwrap().contains("port"));
    hosts.draft.port = TextEdit::new("2200");
    hosts.draft.hostname = TextEdit::new(" 10.0.0.5 ");
    assert!(hosts.save_draft());
    assert_eq!(hosts.saved[0].hostname.as_deref(), Some("10.0.0.5"));
    assert_eq!(hosts.draft.editing, None, "the form empties after a save");
    hosts.draft.name = TextEdit::new("box");
    assert!(!hosts.save_draft(), "the name is taken");
    hosts.edit("box");
    hosts.draft.user = TextEdit::new("me");
    assert!(hosts.save_draft());
    assert_eq!(hosts.saved.len(), 1);
    assert_eq!(hosts.saved[0].user.as_deref(), Some("me"));
    hosts.remove("box");
    assert!(hosts.saved.is_empty());
}

#[test]
fn pins_and_last_connections_are_kept_and_read_back() {
    let mut hosts = sample();
    hosts.toggle_pin("db-prod");
    assert_eq!(hosts.pinned, ["mini"], "unpinned");
    hosts.toggle_pin("staging");
    let all = hosts.all();
    let of = |n: &str| all.iter().find(|h| h.name == n).unwrap().clone();
    assert!(of("staging").pinned && !of("db-prod").pinned);
    assert_eq!(of("db-prod").last, Some(SAMPLE_NOW - 7200));
    assert_eq!(of("db-prod").origin, Some((PathBuf::from("~/.ssh/config"), 5)));
    assert_eq!(ago(SAMPLE_NOW, SAMPLE_NOW - 7200), "2h ago");
    assert_eq!(hosts.status(&of("nas")), Some("Reachable"), "port 22 answered");
    assert_eq!(hosts.status(&of("pi")), Some("Offline"));
    assert_eq!(hosts.status(&of("web-1")), None, "nothing asked, nothing said");
    assert_eq!(
        last_connected("a\t100\nbad\n\t5\nb\tx\nc\t7\n"),
        HashMap::from([("a".to_string(), 100), ("c".to_string(), 7)])
    );
    assert!(hosts.remember("db-prod"));
    assert!(hosts.last["db-prod"] > SAMPLE_NOW - 7200, "connecting dates it");
}

#[test]
fn ssh_config_is_read_when_shown_and_again_only_when_it_changes() {
    let home = std::env::temp_dir().join(format!("lena-hosts-mtime-{}", std::process::id()));
    std::fs::create_dir_all(home.join(".ssh")).unwrap();
    let path = home.join(".ssh/config");
    std::fs::write(&path, "Host one\n").unwrap();
    let mut hosts = Hosts {
        ssh_config: Some((path.clone(), home.clone(), None)),
        ..Hosts::default()
    };
    assert!(
        hosts.config.is_empty(),
        "nothing is read before the sheet or page opens"
    );
    hosts.show(true);
    assert_eq!(hosts.config.len(), 1);
    hosts.config.clear();
    hosts.read_config();
    assert!(hosts.config.is_empty(), "unchanged, so not read again");
    std::fs::write(&path, "Host one\nHost two\n").unwrap();
    let later = std::time::SystemTime::now() + Duration::from_secs(5);
    std::fs::File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_modified(later)
        .unwrap();
    hosts.read_config();
    std::fs::remove_dir_all(&home).unwrap();
    assert_eq!(hosts.config.len(), 2, "read again after a change");
    assert_eq!(hosts.origins["two"].1, 2);
}
