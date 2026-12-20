use super::file::{migrate, rewrite};
use super::*;

fn parse(text: &str) -> (Settings, Vec<usize>) {
    let mut warned = Vec::new();
    let settings = Settings::parse(text, |line, _| warned.push(line));
    (settings, warned)
}

#[test]
fn the_ssh_tint_takes_a_color_theme_or_off() {
    assert_eq!(parse("ssh-tint = #102030").0.ssh_tint, Tint::Color([0x10, 0x20, 0x30]));
    assert_eq!(parse("# plain\nssh-tint = off").0.ssh_tint, Tint::Off);
    assert_eq!(parse("ssh-tint = theme").0.ssh_tint, Tint::Theme);
    assert_eq!(parse("").0, Settings::default());
}

#[test]
fn sessions_persist_only_when_asked() {
    assert!(!parse("").0.persist_sessions);
    assert!(parse("persist-sessions = on").0.persist_sessions);
    assert_eq!(
        parse("persist-sessions = on").0.value(Key::PersistSessions).as_deref(),
        Some("on")
    );
}

#[test]
fn ligatures_turn_off() {
    assert!(parse("").0.ligatures);
    assert!(!parse("ligatures = off").0.ligatures);
    let (settings, warned) = parse("ligatures = maybe");
    assert!(settings.ligatures);
    assert_eq!(warned, vec![1]);
}

#[test]
fn the_scrollback_takes_a_row_count() {
    assert_eq!(parse("").0.scrollback, DEFAULT_SCROLLBACK);
    assert_eq!(parse("scrollback = 50_000").0.scrollback, 50_000);
    assert_eq!(parse("scrollback = 0").0.scrollback, 0);
    let (settings, warned) = parse("scrollback = lots\nscrollback = 2000000");
    assert_eq!((settings.scrollback, warned), (DEFAULT_SCROLLBACK, vec![1, 2]));
}

#[test]
fn appearance_keys_parse_and_check_their_range() {
    let (s, warned) = parse(
        "layout = full\ntheme = rose-pine\nfont = menlo\nfont-size = 15\nopacity = 0.8\nshow-ip = off\nstatus-bar = off\ngroup-tabs = no",
    );
    assert!(warned.is_empty());
    assert_eq!(
        (s.layout, s.theme, s.font_family.as_str()),
        (Layout::Full, Theme::RosePine, "Menlo")
    );
    assert_eq!((s.font_size, s.opacity), (15.0, 0.8));
    assert!(!s.show_ip && !s.status_bar && !s.group_tabs);
    let (s, warned) = parse("opacity = 0.2\nfont-size = 80\ntheme = neon\nlayout = huge");
    assert_eq!(warned, vec![1, 2, 3, 4]);
    assert_eq!(s, Settings::default());
}

#[test]
fn bad_lines_are_skipped_with_a_warning() {
    let (settings, warned) = parse("# comment\nssh-tint = red\nfoo = x\nnonsense\n");
    assert_eq!(settings, Settings::default());
    assert_eq!(warned, vec![2, 3, 4]);
}

#[test]
fn rewriting_keeps_comments_order_and_unknown_keys() {
    let text = "# mine\nfoo = bar\ntheme = ayu\n\nscrollback = 500\n";
    let out = rewrite(text, &[("theme", "rose-pine".into()), ("opacity", "0.9".into())]);
    assert_eq!(
        out,
        "# mine\nfoo = bar\ntheme = rose-pine\n\nscrollback = 500\nopacity = 0.9\n"
    );
    assert_eq!(rewrite("", &[("font-size", "14".into())]), "font-size = 14\n");
}

#[test]
fn values_round_trip_through_the_parser() {
    let s = Settings {
        layout: Layout::Minimal,
        theme: Theme::Ayu,
        appearance: Appearance::Light,
        font_family: "Iosevka Term".into(),
        font_size: 15.0,
        ligatures: false,
        status_bar: false,
        group_tabs: false,
        pane_captions: false,
        hide_window_buttons: false,
        translucent_chrome: true,
        opacity: 0.85,
        blur: false,
        show_ip: false,
        shell_integration: false,
        ..Settings::default()
    };
    let keys = [
        Key::ShellIntegration,
        Key::Layout,
        Key::Theme,
        Key::Appearance,
        Key::FontFamily,
        Key::FontSize,
        Key::Ligatures,
        Key::StatusBar,
        Key::GroupTabs,
        Key::PaneCaptions,
        Key::HideWindowButtons,
        Key::TranslucentChrome,
        Key::Opacity,
        Key::Blur,
        Key::ShowIp,
    ];
    let pairs: Vec<(&str, String)> = keys.iter().map(|k| (k.as_str(), s.value(*k).unwrap())).collect();
    assert_eq!(parse(&rewrite("", &pairs)), (s, vec![]));
}

#[test]
fn the_context_panel_follows_the_layout_unless_set() {
    assert!(!parse("").0.context_panel);
    assert!(parse("layout = full").0.context_panel);
    assert!(!parse("layout = full\ncontext-panel = off").0.context_panel);
    assert!(parse("context-panel = on\nlayout = balanced").0.context_panel);
    let (s, warned) = parse("context-panel = maybe");
    assert_eq!((s.context_panel, warned), (false, vec![1]));
    let on = Settings {
        context_panel: true,
        ..Settings::default()
    };
    assert_eq!(on.value(Key::ContextPanel).as_deref(), Some("on"));
}

#[test]
fn shell_integration_turns_off() {
    assert!(parse("").0.shell_integration);
    assert!(!parse("shell-integration = off").0.shell_integration);
    let (s, warned) = parse("shell-integration = later");
    assert_eq!((s.shell_integration, warned), (true, vec![1]));
}

#[test]
fn status_bar_parts_turn_off_one_by_one() {
    let (s, warned) = parse("status-local-ip = off\nstatus-git = off\nstatus-cpu = maybe");
    assert_eq!(warned, vec![3]);
    assert!(!s.status_items.shows(Item::LocalIp) && !s.status_items.shows(Item::Branch));
    assert!(s.status_items.shows(Item::TailscaleIp) && s.status_items.shows(Item::Cpu));
    assert_eq!(s.value(Key::Status(Item::Branch)).as_deref(), Some("off"));
    assert_eq!(s.value(Key::Status(Item::Clock)).as_deref(), Some("on"));
}

#[test]
fn the_issue_url_needs_a_placeholder() {
    assert_eq!(parse("").0.issue_url, None);
    assert_eq!(parse("issue-url =").0, (Settings::default()));
    let url = "https://linear.app/acme/issue/{id}";
    assert_eq!(parse(&format!("issue-url = {url}")).0.issue_url.as_deref(), Some(url));
    let (s, warned) = parse("issue-url = https://linear.app/acme/issue/\nissue-url = javascript:{id}");
    assert_eq!((s.issue_url, warned), (None, vec![1, 2]));
}

#[test]
fn keybind_lines_collect_in_order() {
    let (s, warned) =
        parse("keybind = cmd+e = split_right\nkeybind = cmd+k = none\nkeybind = cmd+e = brew\nkeybind = nope");
    assert_eq!(warned, vec![3, 4]);
    assert_eq!(s.keybinds.len(), 2);
    assert_eq!(s.keybinds[1].action, None);
}

#[test]
fn the_old_config_folder_is_copied_once() {
    let base = std::env::temp_dir().join(format!("lena-migrate-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(base.join("terminal/sub")).unwrap();
    std::fs::write(base.join("terminal/config"), "theme = ayu\n").unwrap();
    std::fs::write(base.join("terminal/sub/x"), "y").unwrap();
    assert_eq!(migrate(&base), base.join("lena"));
    assert_eq!(
        std::fs::read_to_string(base.join("lena/config")).unwrap(),
        "theme = ayu\n"
    );
    assert_eq!(std::fs::read_to_string(base.join("lena/sub/x")).unwrap(), "y");
    assert!(base.join("terminal/config").exists(), "the old folder stays");
    std::fs::write(base.join("terminal/config"), "theme = graphite\n").unwrap();
    migrate(&base);
    assert_eq!(
        std::fs::read_to_string(base.join("lena/config")).unwrap(),
        "theme = ayu\n",
        "only once"
    );
    let fresh = base.join("fresh");
    assert_eq!(migrate(&fresh), fresh.join("lena"));
    assert!(!fresh.join("lena").exists());
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn the_network_rate_and_disk_start_off_and_turn_on() {
    let d = Items::default();
    assert!(!d.shows(Item::Network) && !d.shows(Item::Disk));
    assert!(d.shows(Item::LocalIp) && d.shows(Item::Command) && d.shows(Item::Agent));
    let (s, warned) = parse("status-network = on\nstatus-disk = on\nstatus-ssh = off");
    assert!(warned.is_empty());
    assert!(s.status_items.shows(Item::Network) && s.status_items.shows(Item::Disk));
    assert!(!s.status_items.shows(Item::Ssh));
    assert_eq!(s.value(Key::Status(Item::Disk)).as_deref(), Some("on"));
}

#[test]
fn every_part_has_a_distinct_key_and_the_minimal_set_never_leaves() {
    let mut keys: Vec<&str> = Item::ALL.iter().map(|i| i.key()).collect();
    keys.sort_unstable();
    keys.dedup();
    assert_eq!(keys.len(), Item::ALL.len());
    let mut ranks: Vec<u8> = Item::ALL.iter().filter_map(|i| i.rank()).collect();
    ranks.sort_unstable();
    assert_eq!(ranks, (1..=11).collect::<Vec<u8>>());
    for i in Item::MINIMAL {
        assert!(i.rank().is_none() || i == Item::Folder, "{i:?}");
    }
    let m = Items::minimal();
    assert_eq!(Item::ALL.iter().filter(|i| m.shows(**i)).count(), 5);
}

#[test]
fn the_system_layout_is_remembered() {
    assert_eq!(parse("").0.system_layout, SystemLayout::Strip);
    let s = parse("system-layout = rail").0;
    assert_eq!(s.system_layout, SystemLayout::Rail);
    assert_eq!(s.value(Key::SystemLayout).as_deref(), Some("rail"));
    assert_eq!(parse("system-layout = side").1, vec![1]);
}

#[test]
fn numbers_drop_trailing_zeros() {
    assert_eq!(
        (plain_number(13.0), plain_number(0.95), plain_number(0.5)),
        ("13".into(), "0.95".into(), "0.5".into())
    );
}

#[test]
fn old_light_theme_reads_as_graphite_in_light() {
    let (s, warned) = parse("theme = graphite-light");
    assert!(warned.is_empty());
    assert_eq!((s.theme, s.appearance), (Theme::Graphite, Appearance::Light));
    let (s, _) = parse("appearance = dark\ntheme = graphite-light");
    assert_eq!(s.appearance, Appearance::Dark, "an explicit appearance wins");
    let (s, _) = parse("theme = ayu\nappearance = light");
    assert_eq!((s.theme, s.appearance), (Theme::Ayu, Appearance::Light));
    assert_eq!(parse("").0.appearance, Appearance::System);
    assert_eq!(parse("appearance = sepia").1, vec![1]);
}

#[test]
fn a_config_without_opacity_is_opaque() {
    let (s, warned) = parse("theme = graphite");
    assert!(warned.is_empty());
    assert_eq!(s.opacity, 1.0);
    assert!(s.blur);
    assert!(!parse("blur = off").0.blur);
}

#[test]
fn notifications_parse_and_write_back() {
    let s = parse("").0;
    assert_eq!((s.notify, s.sounds, s.long_command), (Notify::All, true, 10));
    let (s, warned) = parse("notifications = in-app\nsounds = off\nlong-command = 30s");
    assert!(warned.is_empty());
    assert_eq!((s.notify, s.sounds, s.long_command), (Notify::InApp, false, 30));
    assert_eq!(s.long_command(), std::time::Duration::from_secs(30));
    assert_eq!(s.value(Key::Notifications).as_deref(), Some("in-app"));
    assert_eq!(s.value(Key::Sounds).as_deref(), Some("off"));
    assert_eq!(s.value(Key::LongCommand).as_deref(), Some("30"));
    assert_eq!(parse("notifications = off").0.notify, Notify::Off);
    let (s, warned) = parse("notifications = loud\nlong-command = 0\nlong-command = forever");
    assert_eq!(warned, vec![1, 2, 3]);
    assert_eq!((s.notify, s.long_command), (Notify::All, 10));
}

#[test]
fn every_key_round_trips_through_its_name() {
    let names: Vec<&str> = Key::all().map(Key::as_str).collect();
    for key in Key::all() {
        assert_eq!(Key::from_str(key.as_str()), Some(key), "{}", key.as_str());
        assert_eq!(
            names.iter().filter(|n| **n == key.as_str()).count(),
            1,
            "{}",
            key.as_str()
        );
    }
    assert_eq!(Key::from_str("statusbar"), None);
}

#[test]
fn the_writer_covers_every_key_it_saves() {
    // Config-file only: no control in the settings window, so kept as the user wrote them. `font`
    // is the older name of `font-family`: read, but the picker writes `font-family` instead.
    let read_only = [Key::Scrollback, Key::IssueUrl, Key::Keybind, Key::Font];
    let s = Settings::default();
    for key in Key::all() {
        let value = s.value(key);
        assert_eq!(value.is_none(), read_only.contains(&key), "{}", key.as_str());
        if let Some(value) = value {
            let (parsed, warned) = parse(&rewrite("", &[(key.as_str(), value)]));
            assert_eq!((parsed, warned), (s.clone(), vec![]), "{}", key.as_str());
        }
    }
}

#[test]
fn the_ssh_tint_saves_every_form() {
    for tint in [Tint::Theme, Tint::Off, Tint::Color([0x10, 0x2a, 0xff])] {
        let s = Settings {
            ssh_tint: tint,
            ..Settings::default()
        };
        let text = rewrite("ssh-tint = #000000\n", &[("ssh-tint", s.value(Key::SshTint).unwrap())]);
        assert_eq!(parse(&text), (s, vec![]), "{text}");
    }
}

#[test]
fn the_font_family_takes_any_name_and_wins_over_the_older_font_key() {
    assert_eq!(parse("font-family = Iosevka Term").0.font_family, "Iosevka Term");
    assert_eq!(parse("font-family = \"Fira Code\"").0.font_family, "Fira Code");
    assert_eq!(parse("font = sf-mono").0.font_family, "SF Mono");
    let (s, warned) = parse("font-family = Monaco\nfont = menlo");
    assert_eq!((s.font_family.as_str(), warned), ("Monaco", vec![]));
    let (s, warned) = parse("font-family =\nfont = comic");
    assert_eq!((s.font_family.as_str(), warned), ("JetBrains Mono", vec![1, 2]));
}

#[test]
fn a_saved_font_family_replaces_the_older_font_key_on_reading() {
    let s = Settings {
        font_family: "Monaco".into(),
        ..Settings::default()
    };
    let text = rewrite("font = menlo\n", &[("font-family", s.value(Key::FontFamily).unwrap())]);
    assert_eq!(parse(&text), (s, vec![]));
}
