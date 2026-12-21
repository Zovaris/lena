use super::*;

#[test]
fn a_hidden_window_keeps_the_last_readings_and_starts_no_program() {
    let last = Report {
        system: System {
            clock: "09:41".into(),
            cpu: Some(12),
            ..System::default()
        },
        places: BTreeMap::new(),
    };
    let mut sampler = Sampler::default();
    let report = sampler.sample(&[], Mode::Hidden, false, Some(&last));
    assert!(report == last);
    assert!(sampler.slow.is_none() && sampler.sys.is_none());
}

#[test]
fn the_network_rate_is_read_only_while_asked_for() {
    let mut meter = Meter::default();
    let mut system = System::default();
    meter.fill(&mut system, false);
    assert!(meter.nets.is_none() && system.rate.is_none());
    meter.fill(&mut system, true);
    meter.fill(&mut system, false);
    assert!(meter.nets.is_none() && meter.last.is_none());
}

#[test]
fn an_unfocused_window_samples_less_often() {
    assert_eq!(Mode::Active.stretch(), 1);
    assert_eq!(Mode::Unfocused.stretch(), UNFOCUSED);
}

#[test]
fn changes_tell_git_from_edits_in_the_deepest_watched_tree() {
    let mut changes = Changes {
        trees: vec![PathBuf::from("/w/app"), PathBuf::from("/w/app/vendor/lib")],
        ..Changes::default()
    };
    changes.note(Path::new("/w/app/.git/refs/heads/main"));
    changes.note(Path::new("/w/app/src/main.rs"));
    changes.note(Path::new("/w/app/vendor/lib/.git/index"));
    changes.note(Path::new("/elsewhere/file"));
    assert_eq!(
        changes.git_dirs,
        BTreeSet::from([PathBuf::from("/w/app"), PathBuf::from("/w/app/vendor/lib")])
    );
    assert_eq!(changes.edited, BTreeSet::from([PathBuf::from("/w/app")]));
}

#[test]
fn a_tree_with_a_git_change_is_read_again_and_one_with_edits_waits() {
    let trees = Trees::default();
    trees.changes().git_dirs.insert(PathBuf::from("/w/app"));
    trees.touch(vec![PathBuf::from("/w/other")]);
    let (git_dirs, edited) = trees.take();
    assert!(git_dirs.contains(Path::new("/w/app")) && edited.contains(Path::new("/w/other")));
    assert_eq!(trees.take(), (BTreeSet::new(), BTreeSet::new()));
}

#[test]
fn ssh_hosts_skip_options_and_users() {
    assert_eq!(ssh_host("ssh 10.0.4.12").as_deref(), Some("10.0.4.12"));
    assert_eq!(
        ssh_host("/usr/bin/ssh -p 2222 -A deploy@web-1 uptime").as_deref(),
        Some("web-1")
    );
    assert_eq!(
        ssh_host("ssh -i ~/.ssh/id -o BatchMode=yes box").as_deref(),
        Some("box")
    );
    assert_eq!(ssh_host("vim ssh"), None);
}

#[test]
fn short_commands_keep_the_program_and_its_first_argument() {
    let short = |c| short_command(c);
    assert_eq!(short("nvim app/src/tab.rs").as_deref(), Some("nvim tab.rs"));
    assert_eq!(short("/opt/homebrew/bin/bun run dev").as_deref(), Some("bun run dev"));
    assert_eq!(short("cargo test -q --workspace").as_deref(), Some("cargo test"));
    assert_eq!(short("tail -f /var/log/caddy.log").as_deref(), Some("tail caddy.log"));
    assert_eq!(short("docker compose up -d").as_deref(), Some("docker compose up"));
    assert_eq!(short("htop").as_deref(), Some("htop"));
    assert_eq!(short("ssh -p 2222 deploy@mini btop").as_deref(), Some("btop"));
    assert_eq!(short("ssh mini tail -f app.log").as_deref(), Some("tail app.log"));
    assert_eq!(short("ssh mini"), None);
}

#[test]
fn programs_drop_folders_and_login_dashes() {
    assert_eq!(program("/opt/homebrew/bin/nvim notes.md").as_deref(), Some("nvim"));
    assert_eq!(program("-zsh").as_deref(), Some("zsh"));
}

#[test]
fn git_reads_the_branch_and_changes() {
    let main = "/src/app\n/src/app/.git\n/src/app/.git\n";
    let clean = git("# branch.oid 0123456789abcdef\n# branch.head main\n", main).unwrap();
    assert_eq!((clean.branch.as_str(), clean.dirty), ("main", false));
    assert_eq!((clean.repo.as_str(), clean.worktree), ("app", None));
    assert_eq!(clean.root, PathBuf::from("/src/app"));
    let status = "# branch.oid 0123456789abcdef\n# branch.head (detached)\n1 .M N... 1 1 1 a b f\n? new.txt\n? b.txt\n";
    let linked = "/src/fix\n/src/app/.git/worktrees/fix\n/src/app/.git\n";
    let detached = git(status, linked).unwrap();
    assert_eq!((detached.branch.as_str(), detached.dirty), ("0123456", true));
    assert_eq!((detached.changed, detached.untracked), (1, 2));
    assert_eq!(
        (detached.repo.as_str(), detached.worktree.as_deref()),
        ("app", Some("fix"))
    );
    assert_eq!(git("", main), None);
    assert_eq!(clean.ahead_behind, None);
    let tracking = git("# branch.oid 0123456\n# branch.head main\n# branch.ab +2 -1\n", main).unwrap();
    assert_eq!(tracking.ahead_behind, Some((2, 1)));
}

#[test]
fn docker_ports_list_every_container_with_its_host_ports() {
    let ps = "db\t0.0.0.0:5432->5432/tcp, :::5432->5432/tcp\nworker\t\nweb\t0.0.0.0:3000->80/tcp, 0.0.0.0:3001->443/tcp\ncache\t6379/tcp\n";
    assert_eq!(
        docker_ports(ps),
        [
            ("db".to_string(), "5432".to_string()),
            ("worker".into(), String::new()),
            ("web".into(), "3000, 3001".into()),
            ("cache".into(), String::new())
        ]
    );
}

#[test]
fn addresses_come_from_ethernet_and_the_tailnet_tunnel() {
    let ifconfig = "lo0: flags=8049<UP,LOOPBACK> mtu 16384\n\tinet 127.0.0.1 netmask 0xff000000\n\
en0: flags=8863<UP> mtu 1500\n\tinet6 fe80::1%en0 prefixlen 64\n\tinet 192.168.1.23 netmask 0xffffff00 broadcast 192.168.1.255\n\
utun3: flags=8051<UP> mtu 1380\n\tinet 10.8.0.2 --> 10.8.0.1 netmask 0xffffff00\n\
utun4: flags=8051<UP> mtu 1280\n\tinet 100.101.7.42 --> 100.101.7.42 netmask 0xffffffff\n";
    assert_eq!(
        addresses(ifconfig),
        (Some("192.168.1.23".into()), Some("100.101.7.42".into()))
    );
    assert_eq!(addresses("en0: flags\n\tinet 169.254.3.4 netmask\n"), (None, None));
    assert!(tailnet("100.64.0.1") && tailnet("100.127.255.254"));
    assert!(!tailnet("100.128.0.1") && !tailnet("100.63.0.1") && !tailnet("10.0.0.1"));
}

#[test]
fn machine_readings_parse() {
    let vm = "Mach Virtual Memory Statistics: (page size of 16384 bytes)\nPages free: 1.\nPages active: 100.\nPages wired down: 50.\nPages occupied by compressor: 50.\n";
    let ram = memory(vm, 200 * 16384 * 2).unwrap();
    assert_eq!((ram.used, ram.total), (200 * 16384, 400 * 16384));
    let gib = 1u64 << 30;
    let label = |used, total| Memory { used, total }.label();
    assert_eq!(label(gib * 112 / 10, 24 * gib), "11.2/24G");
    assert_eq!(label(gib / 2, gib * 3 / 2), "0.5/1.5G");
    let batt = "Now drawing from 'Battery Power'\n -InternalBattery-0 (id=123)\t15%; discharging; 1:02 remaining present: true\n";
    assert_eq!(
        battery(batt),
        Some(Battery {
            percent: 15,
            charging: false
        })
    );
    assert_eq!(battery("Now drawing from 'AC Power'\n"), None);
}

#[test]
fn the_probe_and_the_git_view_read_status_alike() {
    use crate::gitview::ops::git::{Section, parse_status};
    let records = [
        "# branch.oid 4be1d59aa1",
        "# branch.head feat/git-view",
        "# branch.upstream origin/feat/git-view",
        "# branch.ab +2 -1",
        "1 M. N... 100644 100644 100644 aaa bbb app/src/main.rs",
        "1 .D N... 100644 100644 000000 aaa bbb old.txt",
        "u UU N... 100644 100644 100644 100644 a b c conflict.rs",
        "? notes/draft one.md",
        "? b.txt",
        "! target/",
    ];
    let main = "/src/app\n/src/app/.git\n/src/app/.git\n";
    let probe = git(&records.join("\n"), main).unwrap();
    let view = parse_status(&records.join("\0"));
    assert_eq!(Some(probe.branch.as_str()), view.branch.as_deref());
    assert_eq!(probe.ahead_behind, Some((view.ahead, view.behind)));
    assert_eq!((probe.changed, probe.untracked), (3, 2));
    let tracked: BTreeSet<&str> = view
        .files
        .iter()
        .filter(|f| f.section != Section::Untracked)
        .map(|f| f.path.as_str())
        .collect();
    assert_eq!(probe.changed as usize, tracked.len());
    assert_eq!(probe.untracked as usize, view.count(Section::Untracked));

    let detached = ["# branch.oid 0123456789abcdef", "# branch.head (detached)"];
    let probe = git(&detached.join("\n"), main).unwrap();
    let view = parse_status(&detached.join("\0"));
    assert_eq!((probe.branch.as_str(), view.oid.as_str()), ("0123456", "0123456"));
    assert_eq!(view.branch, None);
}

#[test]
fn the_foreground_is_read_without_waiting_for_a_report() {
    let argv = ["/bin/zsh", "-f", "-i"].map(String::from);
    let term = crate::vt::spawn(&argv, None, 60, 8, 100, std::sync::Arc::new(|| {})).unwrap();
    let pid = term.pid.unwrap();
    assert_eq!(foreground_program(pid), None, "only the shell");
    term.text("/bin/sleep 600\n".into());
    let until = std::time::Instant::now() + Duration::from_secs(10);
    while foreground_program(pid).as_deref() != Some("sleep") {
        assert!(std::time::Instant::now() < until, "{:?}", foreground_program(pid));
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn running_things_are_named_shortly() {
    assert_eq!(label("ssh -p 22 me@db-prod").as_deref(), Some("ssh db-prod"));
    assert_eq!(label("/usr/bin/cargo build --release").as_deref(), Some("cargo build"));
    assert_eq!(label(""), None);
}
