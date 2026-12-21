use super::*;
use rune::{Key, Mods};

fn press(key: Key, cmd: bool, shift: bool, alt: bool, ctrl: bool) -> Option<Action> {
    of(&KeyEvent {
        key,
        mods: Mods {
            shift,
            cmd,
            alt,
            ctrl,
            logo: false,
        },
    })
}

fn cmd(key: Key) -> Option<Action> {
    press(key, true, false, false, false)
}

#[test]
fn every_chord_is_bound_once() {
    for (i, a) in ACTIONS.iter().enumerate() {
        for b in &ACTIONS[i + 1..] {
            if let Some(chord) = a.chord {
                assert_ne!(
                    Some(chord),
                    b.chord,
                    "{} and {} share {}",
                    a.title,
                    b.title,
                    chord.label()
                );
            }
            assert_ne!(a.action, b.action, "{} is listed twice", a.title);
        }
    }
}

#[test]
fn pane_shortcuts() {
    assert_eq!(cmd(Key::Command('d')), Some(A::Split(Split::Right)));
    assert_eq!(cmd(Key::Command('D')), Some(A::Split(Split::Down)));
    assert_eq!(
        press(Key::Command('d'), true, true, false, false),
        Some(A::Split(Split::Down))
    );
    assert_eq!(press(Key::Left, true, false, true, false), Some(A::Focus(Dir::Left)));
    assert_eq!(press(Key::Up, true, false, false, true), Some(A::Resize(Dir::Up)));
    assert_eq!(press(Key::Enter, true, true, false, false), Some(A::Zoom));
    assert_eq!(cmd(Key::Command('L')), Some(A::Tool(Tool::GitView)));
    assert_eq!(cmd(Key::Command('O')), Some(A::Tool(Tool::Docker)));
    assert_eq!(cmd(Key::Command('M')), Some(A::Tool(Tool::System)));
    assert_eq!(cmd(Key::Command('G')), Some(A::FindPrev));
    assert_eq!(cmd(Key::Command('l')), None);
    assert_eq!(press(Key::Left, false, false, false, true), None);
}

#[test]
fn tab_and_window_shortcuts() {
    assert_eq!(cmd(Key::Command('{')), Some(A::PrevTab));
    assert_eq!(press(Key::Command(']'), true, true, false, false), Some(A::NextTab));
    assert_eq!(press(Key::PageUp, false, true, false, true), Some(A::MoveTab(-1)));
    assert_eq!(press(Key::PageDown, false, true, false, true), Some(A::MoveTab(1)));
    assert_eq!(cmd(Key::Command('T')), Some(A::NewGroup));
    assert_eq!(cmd(Key::Command('o')), Some(A::RecentProjects));
    assert_eq!(cmd(Key::Command('3')), Some(A::GoToTab(2)));
    assert_eq!(cmd(Key::Command('9')), Some(A::LastTab));
    assert_eq!(cmd(Key::Command('.')), Some(A::FocusMode));
    assert_eq!(cmd(Key::Command('B')), Some(A::ContextPanel));
    assert_eq!(cmd(Key::Command('J')), Some(A::StatusBar));
    assert_eq!(
        cmd(Key::Command('p')),
        Some(A::RecentProjects),
        "⌘P opens the projects too"
    );
    assert_eq!(cmd(Key::Command('P')), Some(A::Palette));
    assert_eq!(cmd(Key::Command('j')), Some(A::Drawer));
    assert_eq!(cmd(Key::Command('k')), Some(A::Clear));
    assert_eq!(cmd(Key::Command('C')), Some(A::CopyMode));
    assert_eq!(cmd(Key::Command('c')), Some(A::Copy));
    assert_eq!(cmd(Key::Up), Some(A::PrevPrompt));
    assert_eq!(cmd(Key::Command('/')), Some(A::Help));
    assert_eq!(cmd(Key::Down), Some(A::NextPrompt));
}

#[test]
fn command_block_shortcuts() {
    assert_eq!(cmd(Key::Command('U')), Some(A::CopyOutput));
    assert_eq!(cmd(Key::Command('Y')), Some(A::CopyCommand));
    assert_eq!(cmd(Key::Command('H')), Some(A::Connect));
    assert_eq!(cmd(Key::Command('K')), Some(A::PastePassword));
    assert_eq!(cmd(Key::Command('R')), Some(A::Rerun));
    assert_eq!(press(Key::Up, true, true, false, false), Some(A::PrevFailed));
    assert_eq!(press(Key::Down, true, true, false, false), Some(A::NextFailed));
}

#[test]
fn cmd_shift_space_arrives_either_way() {
    assert_eq!(
        press(Key::Text(" ".into()), true, true, false, false),
        Some(A::QuickSelect)
    );
    assert_eq!(press(Key::Command(' '), true, true, false, false), Some(A::QuickSelect));
    assert_eq!(press(Key::Text(" ".into()), false, true, false, false), None);
}

#[test]
fn line_editing_sends_what_readline_and_zsh_expect() {
    let sent = |key, cmd, shift, alt| match press(key, cmd, shift, alt, false) {
        Some(A::Send(s)) => s,
        other => panic!("{other:?}"),
    };
    assert_eq!(sent(Key::Left, true, false, false), "\x01");
    assert_eq!(sent(Key::Right, true, false, false), "\x05");
    assert_eq!(sent(Key::Left, true, true, false), "\x1b[1;2H");
    assert_eq!(sent(Key::Right, true, true, false), "\x1b[1;2F");
    assert_eq!(sent(Key::Left, false, false, true), "\x1bb");
    assert_eq!(sent(Key::Right, false, false, true), "\x1bf");
    assert_eq!(sent(Key::Backspace, true, false, false), "\x15");
    assert_eq!(sent(Key::Command('z'), true, false, false), "\x1f");
    assert_eq!(
        press(Key::Left, false, false, false, false),
        None,
        "a plain arrow goes to the program"
    );
}

#[test]
fn the_git_tools_are_in_the_palette_without_a_shortcut() {
    for (tool, title) in [
        (Tool::Git, "Open lazygit"),
        (Tool::Diff, "Review diff"),
        (Tool::PullRequests, "Pull requests"),
    ] {
        let e = ACTIONS.iter().find(|e| e.action == A::Tool(tool)).unwrap();
        assert_eq!((e.title, e.chord), (title, None));
    }
}

#[test]
fn shift_page_keys_scroll_history() {
    assert_eq!(press(Key::PageUp, false, true, false, false), Some(A::ScrollPage(-1)));
    assert_eq!(press(Key::PageDown, false, true, false, false), Some(A::ScrollPage(1)));
    assert_eq!(press(Key::PageUp, false, false, false, false), None);
    assert_eq!(cmd(Key::Home), Some(A::ScrollToEdge(false)));
    assert_eq!(cmd(Key::End), Some(A::ScrollToEdge(true)));
    assert_eq!(
        press(Key::Home, false, false, false, false),
        None,
        "Home goes to the program"
    );
}

/// Shortcuts macOS terminals agree on (Terminal.app, iTerm2, Ghostty, WezTerm), kept so
/// nobody has to relearn them.
#[test]
fn common_terminal_conventions_hold() {
    let common = [
        (Key::Command('t'), false, false, false, A::NewTab),
        (Key::Command('w'), false, false, false, A::ClosePane),
        (Key::Command(']'), true, false, false, A::NextTab),
        (Key::Command('['), true, false, false, A::PrevTab),
        (Key::Command('1'), false, false, false, A::GoToTab(0)),
        (Key::Command('9'), false, false, false, A::LastTab),
        (Key::Command('d'), false, false, false, A::Split(Split::Right)),
        (Key::Command('d'), true, false, false, A::Split(Split::Down)),
        (Key::Left, false, true, false, A::Focus(Dir::Left)),
        (Key::Down, false, true, false, A::Focus(Dir::Down)),
        (Key::Up, false, false, true, A::Resize(Dir::Up)),
        (Key::Enter, true, false, false, A::Zoom),
        (Key::Command('f'), false, false, false, A::Find),
        (Key::Command('g'), false, false, false, A::FindNext),
        (Key::Command('g'), true, false, false, A::FindPrev),
        (Key::Command('c'), false, false, false, A::Copy),
        (Key::Command('v'), false, false, false, A::Paste),
        (Key::Command('k'), false, false, false, A::Clear),
        (Key::Command('p'), true, false, false, A::Palette),
        (Key::Up, false, false, false, A::PrevPrompt),
        (Key::Down, false, false, false, A::NextPrompt),
        (Key::Home, false, false, false, A::ScrollToEdge(false)),
        (Key::End, false, false, false, A::ScrollToEdge(true)),
        (Key::Left, false, false, false, A::Send("\x01")),
        (Key::Right, false, false, false, A::Send("\x05")),
        (Key::Backspace, false, false, false, A::Send("\x15")),
    ];
    for (key, shift, alt, ctrl, action) in common {
        let label = format!("{key:?} shift={shift} alt={alt} ctrl={ctrl}");
        assert_eq!(press(key, true, shift, alt, ctrl), Some(action), "⌘ {label}");
    }
    assert_eq!(press(Key::PageUp, false, true, false, false), Some(A::ScrollPage(-1)));
    assert_eq!(press(Key::Left, false, false, true, false), Some(A::Send("\x1bb")));
    assert_eq!(press(Key::Right, false, false, true, false), Some(A::Send("\x1bf")));
}

#[test]
fn font_size_shortcuts_stay_free() {
    for c in ['+', '=', '-', '0'] {
        assert_eq!(cmd(Key::Command(c)), None, "⌘{c}");
    }
}

#[test]
fn the_primary_modifier_follows_the_platform() {
    let mac = Chord::primary_on(Platform::Mac, Char('t'));
    let other = Chord::primary_on(Platform::Other, Char('t'));
    assert_eq!((mac.cmd, mac.ctrl, mac.shift), (true, false, false));
    assert_eq!((other.cmd, other.ctrl, other.shift), (false, true, true));
    assert_eq!(
        Chord::primary(Char('t')),
        Chord::primary_on(Platform::CURRENT, Char('t'))
    );
}

#[test]
fn labels_read_as_macos_menus_write_them() {
    let label = |a| ACTIONS.iter().find(|e| e.action == a).unwrap().chord.unwrap().label();
    assert_eq!(label(A::Palette), "⇧⌘P");
    assert_eq!(label(A::QuickSelect), "⇧⌘Space");
    assert_eq!(label(A::Send("\x1bb")), "⌥←");
    assert_eq!(label(A::Resize(Dir::Up)), "⌃⌘↑");
    assert_eq!(label(A::Zoom), "⇧⌘↩");
    assert_eq!(label(A::Send("\x15")), "⌘⌫");
}
