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
