use super::*;
use rune::Mods;

fn key(key: Key) -> KeyEvent {
    KeyEvent {
        key,
        mods: Mods::default(),
    }
}

#[test]
fn codes_comes_from_the_export_line() {
    let home = Path::new("/Users/me");
    assert_eq!(
        codes_from("export PATH=x\nexport CODES=\"$HOME/src\"\n", home),
        Some(PathBuf::from("/Users/me/src"))
    );
    assert_eq!(
        codes_from("export CODES=~/Work", home),
        Some(PathBuf::from("/Users/me/Work"))
    );
    assert_eq!(
        codes_from("export CODES='/opt/code'", home),
        Some(PathBuf::from("/opt/code"))
    );
    assert_eq!(codes_from("# nothing here", home), None);
}

#[test]
fn project_folders_skip_files_and_hidden_ones() {
    let dir = std::env::temp_dir().join(format!("terminal-projects-{}", std::process::id()));
    for d in ["beta", "Alpha", ".hidden"] {
        std::fs::create_dir_all(dir.join(d)).unwrap();
    }
    std::fs::write(dir.join("notes.txt"), "").unwrap();
    let names: Vec<String> = project_dirs(&dir)
        .iter()
        .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
        .collect();
    std::fs::remove_dir_all(&dir).unwrap();
    assert_eq!(names, ["Alpha", "beta"]);
}

#[test]
fn typing_filters_and_return_picks_the_selected_match() {
    let mut p = Picker::palette();
    assert!(p.matches().iter().all(|i| i.pick != Pick::Run(Action::Palette)));
    p.type_text("splt dwn");
    assert_eq!(p.matches()[0].title, "Split down");
    assert_eq!(
        p.on_key(&key(Key::Enter)),
        Response::Pick(Pick::Run(Action::Split(crate::panes::Split::Down)))
    );
    p.on_key(&key(Key::Backspace));
    p.on_key(&key(Key::Up));
    assert_eq!(p.selected, p.matches().len() - 1, "Up from the first wraps to the last");
    p.on_key(&key(Key::Down));
    assert_eq!(p.selected, 0);
    p.type_text("zzzz");
    assert_eq!(p.on_key(&key(Key::Enter)), Response::Keep);
    assert_eq!(p.on_key(&key(Key::Escape)), Response::Close);
}

#[test]
fn the_palette_shows_each_shortcut() {
    let p = Picker::palette();
    let find = p.matches().into_iter().find(|i| i.title == "Find").unwrap().clone();
    assert_eq!(find.detail, "⌘F");
}

#[test]
fn the_palette_lists_actions_without_a_shortcut() {
    let mut p = Picker::palette();
    p.type_text("check for updates");
    let item = p.matches()[0].clone();
    assert_eq!(item.pick, Pick::Run(Action::CheckUpdates));
    assert_eq!(item.detail, "", "no keycap for an action without a shortcut");
}

#[test]
fn the_connect_sheet_searches_every_field_and_filters_by_source() {
    use crate::hosts::{Kind as Source, sample};
    let hosts = sample();
    let tabs = std::collections::HashMap::from([("db-prod".to_string(), 2)]);
    let mut p = Picker::hosts(&hosts, &tabs, hosts.now());
    let titles = |p: &Picker| p.matches().iter().map(|i| i.title.clone()).collect::<Vec<_>>();
    assert_eq!(
        titles(&p),
        ["db-prod", "mini", "web-1", "staging", "nas", "build-box"],
        "pinned first; git-only and no-SSH hosts are left out"
    );
    let counts: Vec<usize> = Chip::ALL.iter().map(|&c| p.count(c)).collect();
    assert_eq!(counts, [6, 1, 2, 2]);
    p.type_text("deploy");
    assert_eq!(titles(&p), ["web-1"], "found by user");
    p.query = "10.0.9".into();
    assert_eq!(titles(&p), ["db-prod"], "found by address");
    p.query.clear();
    let tab = |shift| KeyEvent {
        key: Key::Tab,
        mods: rune::Mods {
            shift,
            ..rune::Mods::default()
        },
    };
    p.on_key(&tab(false));
    assert_eq!(p.chip, Chip::Config);
    assert_eq!(titles(&p), ["db-prod"]);
    p.on_key(&tab(false));
    assert!(p.matches().iter().all(|i| i.source == Some(Source::Tailscale)));
    p.on_key(&tab(true));
    p.on_key(&tab(true));
    p.on_key(&tab(true));
    assert_eq!(p.chip, Chip::Pinned, "⇧Tab wraps backwards");
    let facts = &p.matches()[0].card.as_ref().unwrap().facts;
    let fact = |k: &str| facts.iter().find(|(l, _)| *l == k).map(|(_, v)| v.as_str());
    assert_eq!(fact("Config"), Some("~/.ssh/config:5"));
    assert_eq!(fact("Last connected"), Some("2h ago"));
    assert_eq!(fact("Open tabs"), Some("2"));
    let enter = |cmd| KeyEvent {
        key: Key::Enter,
        mods: rune::Mods {
            cmd,
            ..rune::Mods::default()
        },
    };
    assert_eq!(
        p.on_key(&enter(true)),
        Response::Pick(Pick::Connect {
            argv: vec!["ssh".into(), "db-prod".into()],
            split: true
        }),
        "⌘Return opens a split"
    );
    assert_eq!(
        p.on_key(&KeyEvent {
            key: Key::Escape,
            mods: rune::Mods::default()
        }),
        Response::Close
    );
}
