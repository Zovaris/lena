//! The terminal's macOS app: one Rune window with a tab per shell, each on its own PTY.
//!
//! `cargo run` opens the window. With `--features tooling`, `cargo run --features tooling --
//! --snap out.png --scene basics --realtime --settle` renders a scene headless; see `cargo xtask
//! snapshot`. `cargo run --release -- --bench` measures frame cost; see `bench`.

mod activity;
mod bench;
mod chrome;
mod find;
mod keys;
mod links;
mod notify;
mod probe;
mod selection;
mod settings;
mod tab;
mod theme;
mod vt;

use std::path::PathBuf;
use std::time::Duration;

use ghostty_vt::key::Mods as VMods;
use ghostty_vt::mouse::Action;
use rune::{
    Align, App, AppSpec, Cursor, Cx, Drag, El, Ime, ImePurpose, Key, KeyEvent, OptionAsAlt, Phase, Side, Tx, Waker,
    WheelEvent, col, grid,
};

use activity::{Activity, Agent};
use probe::{Battery, Git, Place, Probe, System};
use selection::{Point, Selection, Unit};
use settings::Settings;
use tab::{Tab, style};
use theme::{BG, CELL_H, CELL_W, FAMILY, FG, MONO_FAMILIES, Rgb, color};
use vt::{Handle, MouseInput};

/// Window size in points.
const SIZE: (f32, f32) = (960.0, 600.0);

/// How long the PTY must stay quiet before a headless capture counts the screen as settled.
const QUIET: Duration = Duration::from_millis(400);

static FONTS: &[&[u8]] = &[
    include_bytes!("../fonts/JetBrainsMono-Regular.ttf"),
    include_bytes!("../fonts/JetBrainsMono-Bold.ttf"),
    include_bytes!("../fonts/JetBrainsMono-Italic.ttf"),
    include_bytes!("../fonts/JetBrainsMono-BoldItalic.ttf"),
    include_bytes!("../fonts/SymbolsNerdFontMono-Regular.ttf"),
];

/// A scene's name and how it sets up the state.
type Scene = (&'static str, fn(&mut State));

/// Commands the snapshot scenes run instead of the login shell.
const SCENES: &[Scene] = &[
    ("basics", |s| scene(s, BASICS)),
    ("vim", |s| {
        scene(s, "exec vim -u NONE -n -c 'syntax on' scripts/reference/fixture.txt")
    }),
    ("selection", |s| {
        scene(s, BASICS);
        s.tabs[0].selection = Some(Selection {
            anchor: (5, 0),
            head: (40, 2),
            unit: Unit::Cell,
        });
    }),
    ("btop", |s| scene(s, "exec btop")),
    ("lazygit", |s| scene(s, LAZYGIT)),
    ("zellij", |s| scene(s, ZELLIJ)),
    ("keyboard", |s| scene(s, KEYBOARD)),
    ("attributes", |s| scene(s, ATTRIBUTES)),
    ("links", |s| {
        scene(s, LINKS);
        s.tabs[0].pointer = Some((8, 0));
    }),
    ("chrome", chrome_scene),
    ("chrome-closed", |s| {
        chrome_scene(s);
        s.sidebar = false;
    }),
    ("ssh", ssh_scene),
    ("scrollback", |s| scene(s, SCROLLBACK)),
    ("flood", |s| scene(s, "seq -f '%.0f' 1 1000000; exec cat")),
    ("flood-cat", |s| scene(s, FLOOD_CAT)),
];

/// Three hundred numbered lines to scroll back and search through, then `cat`.
const SCROLLBACK: &str = r#"i=1; while [ $i -le 300 ]; do printf 'row %03d \033[2mof the scrollback\033[0m\r\n' $i; i=$((i + 1)); done
exec cat"#;

/// About 56 MB of long colored lines: a file printed twenty times with `cat`.
const FLOOD_CAT: &str = r#"f=$(mktemp)
awk 'BEGIN { for (i = 0; i < 20000; i++) printf "\033[3%dmline %06d\033[0m the quick brown fox jumps over the lazy dog %080d\n", i % 7 + 1, i, i }' >"$f"
for n in 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19 20; do cat "$f"; done; rm -f "$f"; exec cat"#;

/// One tab running `script`, with no probe so the bars show the same on every machine.
fn scene(s: &mut State, script: &str) {
    s.tabs[0].argv = sh(script);
    s.probing = false;
}

/// Tabs in two repositories (one a linked worktree), a folder and on SSH, with fixed probe
/// readings and activity, the first one active.
fn chrome_scene(s: &mut State) {
    let git = |root: &str, branch: &str, changed, untracked, worktree: Option<&str>| {
        Some(Git {
            branch: branch.into(),
            dirty: changed + untracked > 0,
            changed,
            untracked,
            root: PathBuf::from(root),
            repo: "terminal".into(),
            worktree: worktree.map(Into::into),
        })
    };
    let place = |cwd: &str, program: Option<&str>, git: Option<Git>| Place {
        cwd: Some(PathBuf::from(cwd)),
        program: program.map(Into::into),
        command: program.map(Into::into),
        ssh: None,
        git,
    };
    let repo = "/Users/me/Codes/terminal";
    let tree = "/Users/me/Codes/terminal-fix";
    s.tabs = vec![
        fixed(
            sh(PROMPT),
            place(repo, None, git(repo, "feat/window-chrome", 2, 1, None)),
        ),
        fixed(
            sh(IDLE),
            place(
                &format!("{repo}/app"),
                Some("nvim"),
                git(repo, "feat/window-chrome", 2, 1, None),
            ),
        ),
        fixed(
            sh(IDLE),
            place(repo, Some("claude"), git(repo, "feat/window-chrome", 2, 1, None)),
        ),
        fixed(
            sh(IDLE),
            place(tree, Some("cargo"), git(tree, "fix/scroll", 0, 0, Some("fix"))),
        ),
        fixed(sh(IDLE), place("/Users/me/Downloads", Some("docker"), None)),
        fixed(
            sh(IDLE),
            Place {
                cwd: Some(PathBuf::from("/Users/me")),
                program: Some("ssh".into()),
                command: Some("ssh mini".into()),
                ssh: Some("mini".into()),
                git: None,
            },
        ),
    ];
    s.tabs[2].set_activity(Activity {
        agent: Some(Agent {
            name: "claude".into(),
            title: Some("Scrollback".into()),
        }),
        waiting: true,
        ..Activity::default()
    });
    s.tabs[3].set_activity(Activity {
        running: true,
        ..Activity::default()
    });
    s.tabs[5].set_activity(Activity {
        unseen_output: true,
        ..Activity::default()
    });
    s.system = System {
        cpu: Some(12),
        ram: Some(61),
        battery: Some(Battery {
            percent: 84,
            charging: false,
        }),
        clock: "14:32".into(),
        containers: Some(3),
    };
    s.probing = false;
}

/// The chrome scene with the active tab on SSH and a low battery.
fn ssh_scene(s: &mut State) {
    chrome_scene(s);
    s.tabs[5].argv = sh(REMOTE);
    s.active = 5;
    s.system.battery = Some(Battery {
        percent: 15,
        charging: false,
    });
}

fn fixed(argv: Vec<String>, place: Place) -> Tab {
    let mut tab = Tab::new(argv, None, grid_size(SIZE, true));
    tab.place = place;
    tab
}

/// A prompt and a listing, then `cat` to stay open.
const PROMPT: &str = r#"printf '\033[32m~/Codes/terminal\033[0m on \033[35mfeat/window-chrome\033[0m\r\n\033[1m$\033[0m ls\r\n'
printf 'AGENTS.md  Cargo.lock  Cargo.toml  \033[34mapp\033[0m  \033[34mdocs\033[0m  \033[34mscripts\033[0m  \033[34msnapshots\033[0m  \033[34mxtask\033[0m\r\n\033[1m$\033[0m '
exec cat"#;

/// A remote prompt, then `cat` to stay open.
const REMOTE: &str = r#"printf 'Last login: Tue Dec 15 09:12:44 2026 from 10.0.4.1\r\n\033[31mdeploy@web-1\033[0m:\033[34m~\033[0m$ uptime\r\n 14:32:07 up 41 days,  3:02,  1 user,  load average: 0.08, 0.11, 0.09\r\n\033[31mdeploy@web-1\033[0m:\033[34m~\033[0m$ '
exec cat"#;

/// An inactive tab that prints one line and waits.
const IDLE: &str = "printf '$ '; exec cat";

/// Echoes typed input; its script types Spanish accents through the input method and leaves a
/// composition open.
const KEYBOARD: &str = "printf 'teclado: '; exec cat";

/// lazygit on a small repository with fixed history and a fresh config, as the reference.
const LAZYGIT: &str = r#"work=$(mktemp -d); repo="$work/repo"; git init -q -b main "$repo"
for n in 1 2 3; do
  echo "line $n" >>"$repo/notes.txt"; git -C "$repo" add notes.txt
  GIT_AUTHOR_DATE="2026-01-0${n}T12:00:00Z" GIT_COMMITTER_DATE="2026-01-0${n}T12:00:00Z" \
    git -C "$repo" -c user.name=reference -c user.email=reference@example.com commit -q -m "docs: add line $n"
done
echo draft >"$repo/draft.txt"; mkdir -p "$work/lazygit"
printf 'startuppopupversion: 5\nlastversion: %s\n' "$(lazygit --version | sed -n 's/.*, version=\([^,]*\),.*/\1/p')" >"$work/lazygit/state.yml"
: >"$work/lazygit/config.yml"; cd "$repo" && exec lazygit --use-config-dir "$work/lazygit""#;

/// Zellij with a plain prompt; the session quits when the terminal closes.
const ZELLIJ: &str = "cd /tmp && PS1='$ ' exec zellij options --default-shell /bin/sh --show-startup-tips false \
    --show-release-notes false --on-force-close quit";

/// Each text attribute on its own and combined, ligatures and Nerd Font icons.
const ATTRIBUTES: &str = r#"printf 'plain \033[1mbold\033[0m \033[3mitalic\033[0m \033[1;3mbold italic\033[0m \033[2mdim\033[0m \033[2;31mdim red\033[0m\r\n'
printf '\033[4munderline\033[0m \033[4:3;58;2;224;108;117mcurly red\033[0m \033[4;32mgreen\033[0m \033[3;4;34mitalic underlined\033[0m\r\n'
printf 'ligatures: -> => != === <= >= :: www /* */ |>\r\n'
printf 'icons: \356\202\240 main \357\220\230 \363\260\212\242 \356\230\225 \357\200\223 \356\202\260\r\n'
exec cat"#;

/// An OSC 8 hyperlink and URLs in plain text; the scene hovers the first one with Cmd held.
const LINKS: &str = r#"printf 'see \033]8;;https://example.com/docs\033\\the docs\033]8;;\033\\ or \033[34mhttps://example.com/a?b=1\033[0m.\r\n'
printf 'mail mailto:me@example.com, file:///tmp/notes.txt (http://x.org/wiki/A_(b))\r\n'
exec cat"#;

/// Colors, attributes, wide glyphs and box drawing, then `cat` to echo scripted input.
const BASICS: &str = r#"printf '\033[1mbold\033[0m \033[31mred\033[0m \033[32mgreen\033[0m \033[38;5;214m256-color\033[0m \033[38;2;97;175;239mtruecolor\033[0m \033[7minverse\033[0m\r\n'
for i in $(seq 0 15); do printf "\033[48;5;${i}m  "; done; printf '\033[0m\r\n'
printf '┌──────┐ ▁▂▃▄▅▆▇█ λ → 漢字 ✓ \356\202\240 \357\220\230 \363\260\212\242 \356\202\260\r\n└──────┘\r\n'
exec cat"#;

fn sh(script: &str) -> Vec<String> {
    vec!["/bin/sh".into(), "-c".into(), script.into()]
}

pub struct State {
    settings: Settings,
    tabs: Vec<Tab>,
    active: usize,
    system: System,
    /// Whether the probe samples the shells; scenes turn it off and set fixed readings.
    probing: bool,
    probe: Option<Probe>,
    wake: Option<Waker>,
    /// The window title last set.
    title: String,
    /// Where notifications go; none in scenes and tests.
    channels: Vec<Box<dyn notify::Channel>>,
    /// Whether the sidebar is open; closed, the tabs run along the top.
    sidebar: bool,
}

impl State {
    /// The window background: the SSH tint while the active tab is on SSH, if set.
    fn surface(&self) -> Rgb {
        match (&self.tabs[self.active].place.ssh, self.settings.ssh_tint) {
            (Some(_), Some(tint)) => tint,
            _ => BG,
        }
    }

    /// Opens a tab after the active one, in the active tab's folder, and switches to it.
    fn open_tab(&mut self) {
        let here = self.tabs.get(self.active).and_then(|t| t.place.cwd.clone());
        let mut tab = Tab::new(Vec::new(), here, self.tabs[self.active].requested.get());
        tab.scrollback = self.settings.scrollback;
        if let Some(wake) = &self.wake {
            tab.start(wake.clone());
        }
        self.active += 1;
        self.tabs.insert(self.active, tab);
        self.watch();
    }

    /// Closes tab `i`, ending its shell; false when it is the last one, which leaves the window
    /// with nothing to show.
    fn close(&mut self, i: usize) -> bool {
        if self.tabs.len() == 1 {
            return false;
        }
        if i < self.tabs.len() {
            self.tabs.remove(i);
            if self.active > i || self.active == self.tabs.len() {
                self.active -= 1;
            }
            self.watch();
        }
        true
    }

    /// [`Self::close`], quitting after the last tab.
    pub fn close_or_quit(&mut self, i: usize, tx: &mut Tx) {
        if !self.close(i) {
            tx.quit();
        }
    }

    /// Tells the probe which shells to sample.
    fn watch(&self) {
        if let Some(probe) = &self.probe {
            probe.watch(self.tabs.iter().filter_map(Tab::pid).collect());
        }
    }
}

/// The grid that fits a window of `w` × `h` points between the bars, beside the sidebar while
/// it is open.
fn grid_size((w, h): (f32, f32), sidebar: bool) -> (u16, u16) {
    let w = w - chrome::left(sidebar) - 2.0 * chrome::PAD;
    let h = h - chrome::TOP - chrome::BOTTOM - 2.0 * chrome::PAD;
    (((w / CELL_W) as u16).max(2), ((h / CELL_H) as u16).max(1))
}

fn init() -> State {
    State {
        settings: Settings::default(),
        tabs: vec![Tab::new(Vec::new(), None, grid_size(SIZE, true))],
        active: 0,
        system: System::default(),
        probing: true,
        probe: None,
        wake: None,
        title: String::new(),
        channels: Vec::new(),
        sidebar: true,
    }
}

fn setup(s: &mut State, wake: Waker) {
    if s.probing {
        s.settings = Settings::load();
        for tab in &mut s.tabs {
            tab.scrollback = s.settings.scrollback;
        }
    }
    tab::LIGATURES.store(s.settings.ligatures, std::sync::atomic::Ordering::Relaxed);
    for tab in &mut s.tabs {
        tab.start(wake.clone());
    }
    if s.probing {
        match Probe::start(wake.clone()) {
            Ok(probe) => s.probe = Some(probe),
            Err(e) => eprintln!("terminal: cannot start the status probe: {e}"),
        }
        notify::listen(wake.clone());
        s.channels.push(Box::new(notify::System));
    }
    s.wake = Some(wake);
    s.watch();
}

fn poll(s: &mut State, _: f64, tx: &mut Tx) -> bool {
    let mut changed = false;
    for tab in &mut s.tabs {
        changed |= tab.pump();
    }
    if let Some(i) = s.tabs.iter().position(Tab::exited) {
        s.close_or_quit(i, tx);
        changed = true;
    }
    if let Some(report) = s.probe.as_ref().and_then(Probe::latest) {
        for tab in &mut s.tabs {
            if let Some(place) = tab.pid().and_then(|pid| report.places.get(&pid)) {
                tab.place = place.clone();
            }
        }
        s.system = report.system;
        changed = true;
    }
    changed |= track(s);
    let title = s.tabs[s.active].title();
    if title != s.title {
        tx.set_title(title.clone());
        s.title = title;
    }
    changed
}

/// Updates each tab's activity, posts the notifications they ask for, and switches to the tab
/// whose notification was clicked; true when any activity changed.
fn track(s: &mut State) -> bool {
    let clicked = notify::take_clicks();
    if let Some(i) = clicked
        .iter()
        .rev()
        .find_map(|pid| s.tabs.iter().position(|t| t.pid() == Some(*pid)))
    {
        s.active = i;
        notify::bring_to_front();
    }
    let now = std::time::Instant::now();
    let mut changed = !clicked.is_empty();
    let mut focused = None;
    for (i, tab) in s.tabs.iter_mut().enumerate() {
        let before = tab.activity().clone();
        let active = i == s.active;
        for notice in tab.track(active, now) {
            if !s.channels.is_empty() && notify::should_post(active, *focused.get_or_insert_with(notify::app_focused)) {
                notify::post(&s.channels, &notice, tab.pid());
            }
        }
        changed |= *tab.activity() != before;
    }
    changed
}

fn on_key(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if let Key::Command(c) = ev.key
        && !ev.mods.ctrl
    {
        let tab = &mut s.tabs[s.active];
        match c.to_ascii_lowercase() {
            'f' => {
                find::open(tab);
                return true;
            }
            'g' => {
                find::step(tab, ev.mods.shift);
                return true;
            }
            'c' => {
                let Some(sel) = tab.selection else { return false };
                tx.copy(sel.text(&tab.lines));
                return true;
            }
            'v' => {
                tx.read_clipboard(|s: &mut State, content, _| {
                    let tab = &mut s.tabs[s.active];
                    if tab.find.is_some() {
                        find::type_text(tab, content.text());
                    } else if let Some(term) = &tab.term
                        && !content.text().is_empty()
                    {
                        tab.selection = None;
                        term.paste(content.text().to_owned());
                    }
                });
                return true;
            }
            _ => {}
        }
        return match shortcut(s, c) {
            Some(true) => true,
            Some(false) => {
                tx.quit();
                true
            }
            None => false,
        };
    }
    let tab = &mut s.tabs[s.active];
    if ev.mods.shift && !ev.mods.ctrl && !ev.mods.alt {
        let pages = match ev.key {
            Key::PageUp => -1,
            Key::PageDown => 1,
            _ => 0,
        };
        if pages != 0 && tab.page(pages) {
            return true;
        }
    }
    if tab.find.is_some() {
        find::on_key(tab, ev);
        return true;
    }
    match (&tab.term, keys::input(ev, tx.key_base())) {
        (Some(term), Some(input)) => {
            term.key(input);
            true
        }
        _ => false,
    }
}

/// Window shortcuts: ⌘B toggles the sidebar; tab shortcuts: ⌘T new, ⌘W close, ⌘1–⌘8 that tab, ⌘9 the last, ⌘⇧[ and ⌘⇧] previous and
/// next. `None` for other keys, `Some(false)` when the last tab closed.
fn shortcut(s: &mut State, c: char) -> Option<bool> {
    let n = s.tabs.len();
    match c.to_ascii_lowercase() {
        'b' => s.sidebar = !s.sidebar,
        't' => s.open_tab(),
        'w' => return Some(s.close(s.active)),
        '9' => s.active = n - 1,
        d @ '1'..='8' => s.active = (usize::from(d as u8 - b'1')).min(n - 1),
        '{' | '[' => s.active = (s.active + n - 1) % n,
        '}' | ']' => s.active = (s.active + 1) % n,
        _ => return None,
    }
    Some(true)
}

/// Dead keys and other compositions: the preedit is drawn at the cursor, the commit is typed.
fn on_ime(s: &mut State, ev: &Ime, _: &mut Tx) -> bool {
    let tab = &mut s.tabs[s.active];
    match ev {
        Ime::Preedit(text, ..) => tab.preedit.clone_from(text),
        Ime::Commit(text) => {
            tab.preedit.clear();
            if tab.find.is_some() {
                find::type_text(tab, text);
            } else if let Some(term) = &tab.term {
                term.text(text.clone());
            }
        }
        Ime::Disabled => tab.preedit.clear(),
        _ => return false,
    }
    true
}

/// The input method's caret on the cursor cell, with the composition so far. Left Option is Meta
/// there; right Option keeps the layout's characters and dead keys.
fn caret(tab: &Tab, origin: (f32, f32), surface: Rgb) -> El {
    let x = origin.0 + f32::from(tab.cursor.0) * CELL_W;
    let y = origin.1 + f32::from(tab.cursor.1) * CELL_H;
    let cols = tab.preedit.chars().count() as f32;
    let mut caret = rune::col()
        .key("ime-caret")
        .anchored_rect([x, y, 0.0, CELL_H], Side::Right, Align::Start, 0.0)
        .size((cols * CELL_W).max(1.0), CELL_H)
        .ime_cursor()
        .ime_option_as_alt_mode(OptionAsAlt::Left)
        .ime_purpose(ImePurpose::Terminal);
    if !tab.preedit.is_empty() {
        let underline = rune::el().size(cols * CELL_W, 1.0).fill(color(FG));
        caret = caret
            .fill(color(surface))
            .child(rune::text(tab.preedit.as_str()).font(style()).color(color(FG)))
            .child(underline);
    }
    caret
}

/// The cell under a point in the grid's own points, clamped to the screen.
fn cell_at(tab: &Tab, x: f32, y: f32) -> Point {
    let col = (x / CELL_W).max(0.0) as u16;
    let row = (y / CELL_H).max(0.0) as u16;
    let last_row = (tab.rows.len() as u16).saturating_sub(1);
    (col.min(tab.cols.saturating_sub(1)), row.min(last_row))
}

/// A press and drag on the grid, in the grid's own points: reported to the app when it asked
/// for mouse reports and Shift is up, otherwise a selection by cells, words (double click) or
/// lines (triple click).
fn on_drag(tab: &mut Tab, d: &Drag) {
    let at = cell_at(tab, d.x, d.y);
    let mods = d.press_mods();
    if d.phase == Phase::Down && mods.cmd {
        tab.pointer = Some(at);
        if let Some((_, link)) = tab.hovered() {
            tab.selection = None;
            tab.reporting = false;
            links::open(&link.uri);
            return;
        }
    }
    if d.phase == Phase::Down {
        tab.reporting = !mods.shift && tab.term.as_ref().is_some_and(Handle::mouse_tracking);
        tab.selection = (!tab.reporting).then(|| Selection::new(at, Unit::from_clicks(d.clicks)));
    }
    if tab.reporting {
        let action = match d.phase {
            Phase::Down => Action::Press,
            Phase::Move => Action::Motion,
            _ => Action::Release,
        };
        let mut vmods = VMods::empty();
        vmods.set(VMods::CTRL, mods.ctrl);
        vmods.set(VMods::ALT, mods.alt);
        if let Some(term) = &tab.term {
            term.mouse(MouseInput {
                action,
                x: d.x,
                y: d.y,
                mods: vmods,
            });
        }
        return;
    }
    let Some(sel) = &mut tab.selection else { return };
    sel.head = at;
    if d.phase != Phase::Down && d.phase != Phase::Move && sel.is_empty() {
        tab.selection = None;
    }
}

fn view(s: &State, cx: &mut Cx<State>) -> El {
    let tab = &s.tabs[s.active];
    tab.fit(grid_size(cx.window_size(), s.sidebar), cx.env().scale);
    let origin = chrome::grid_origin(s.sidebar);
    let (w, h) = (f32::from(tab.cols) * CELL_W, tab.rows.len() as f32 * CELL_H);
    let screen = grid(tab.cols, CELL_W, CELL_H, tab.visible_rows())
        .key("grid")
        .size(w, h)
        .cursor(if tab.hovered().is_some() {
            Cursor::Pointer
        } else {
            Cursor::Default
        })
        .on_drag(|s: &mut State, d: &mut Drag, _: &mut Tx| on_drag(&mut s.tabs[s.active], d))
        .on_pointer_move_local(|s: &mut State, p, tx: &mut Tx| {
            let tab = &mut s.tabs[s.active];
            let pointer = tx.mods().cmd.then(|| cell_at(tab, p.x, p.y));
            if pointer != tab.pointer {
                tab.pointer = pointer;
            } else {
                tx.live_only();
            }
        })
        .on_hover_change(|s: &mut State, inside, _: &mut Tx| {
            if !inside {
                s.tabs[s.active].pointer = None;
            }
        })
        .on_wheel(|s: &mut State, ev: WheelEvent, _: &mut Tx| s.tabs[s.active].wheel(ev.dy));
    let body = rune::el()
        .key("body")
        .w_full()
        .grow(1.0)
        .padding(chrome::PAD)
        .clip_rounded(0.0)
        .child(screen);
    col()
        .key("root")
        .w_full()
        .h_full()
        .fill(color(s.surface()))
        .child(chrome::view(s, cx, body))
        .child(caret(tab, origin, s.surface()))
        .children(find::view(tab, origin, w))
        .children(scrollbar(tab, origin, w, h))
}

/// A thin thumb along the grid's right edge showing where the screen is in the scrollback,
/// while it is scrolled back.
fn scrollbar(tab: &Tab, origin: (f32, f32), w: f32, h: f32) -> Option<El> {
    let v = tab.viewport;
    if v.at_bottom() || v.total == 0 {
        return None;
    }
    let len = (h * v.len as f32 / v.total as f32).max(12.0);
    let y = (h - len) * v.offset as f32 / (v.total - v.len).max(1) as f32;
    let x = origin.0 + w + chrome::PAD - 4.0;
    Some(
        rune::el()
            .key("scrollbar")
            .anchored_rect([x, origin.1 + y, 0.0, 0.0], Side::Right, Align::Start, 0.0)
            .size(3.0, len)
            .radius(1.5)
            .fill(color(FG).alpha(0.35)),
    )
}

fn main() {
    if std::env::args().any(|a| a == "--bench") {
        bench::run();
        return;
    }
    let spec = AppSpec {
        fonts: FONTS,
        families: (FAMILY, MONO_FAMILIES),
        scenes: SCENES,
        setup: Some(setup),
        poll: Some(poll),
        on_key: Some(on_key),
        ..AppSpec::new(env!("CARGO_PKG_NAME"), SIZE, init, view)
    };
    App::new(spec)
        .titlebar(chrome::titlebar())
        .on_ime(on_ime)
        .settle_ready(Duration::from_secs(5), |s: &State| {
            s.tabs[s.active].term.as_ref().is_none_or(|t| t.is_quiet(QUIET))
        })
        .run();
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Env, Runtime};

    fn frame(scene: fn(&mut State)) -> Runtime<State> {
        let mut state = init();
        scene(&mut state);
        frame_with(state)
    }

    fn frame_with(state: State) -> Runtime<State> {
        let env = Env {
            system_dark: true,
            scale: 2.0,
        };
        let mut rt = Runtime::new(state, view, SIZE, env);
        let mut insets = rune::ChromeInsets::default();
        insets.leading = zoom_button()[0] + zoom_button()[2];
        insets.height = chrome::TOP;
        rt.set_chrome_insets(insets);
        rt.frame(0.0);
        rt
    }

    fn rect(rt: &Runtime<State>, key: &str) -> [f32; 4] {
        rt.presented(key).unwrap_or_else(|| panic!("{key} is presented")).0
    }

    #[test]
    fn the_grid_fits_between_the_bars() {
        let rt = frame(|_| {});
        let grid = rect(&rt, "grid");
        let (cols, rows) = grid_size(SIZE, true);
        assert!((grid[2] - f32::from(cols) * CELL_W).abs() < 0.01);
        assert_eq!(grid[3], f32::from(rows) * CELL_H);
        let title = rect(&rt, "titlebar");
        assert!(grid[1] >= title[1] + title[3]);
        assert!(grid[0] >= rect(&rt, "sidebar")[2]);
        assert!(grid[1] + grid[3] <= rect(&rt, "statusbar")[1]);
    }

    /// Where macOS draws the zoom button for the app's titlebar.
    fn zoom_button() -> [f32; 4] {
        let (x, y) = chrome::titlebar().traffic_lights_origin().unwrap();
        let chrome = rune::Chrome {
            full_size_content: true,
            traffic_lights: Some((x, y)),
            drag_regions: true,
        };
        chrome.traffic_light_rects().unwrap()[2]
    }

    #[test]
    fn tabs_start_after_the_window_buttons() {
        let zoom = zoom_button();
        assert!(zoom[1] + zoom[3] <= chrome::TOP);
        let closed = frame(|s| {
            chrome_scene(s);
            s.sidebar = false;
        });
        assert!(rect(&closed, "tab-0")[0] >= zoom[0] + zoom[2] + 4.0);
        assert!(rect(&closed, "tab-2")[0] > rect(&closed, "tab-1")[0]);
        assert!(closed.presented("sidebar").is_none());
    }

    #[test]
    fn the_sidebar_keeps_clear_of_the_window_buttons() {
        let rt = frame(chrome_scene);
        let zoom = zoom_button();
        assert!(rect(&rt, "titlebar")[0] >= zoom[0] + zoom[2] + 4.0);
        assert!(rect(&rt, "group-0")[1] >= zoom[1] + zoom[3] + 4.0);
        assert!(rect(&rt, "tab-1")[1] > rect(&rt, "tab-0")[1]);
        assert!(rect(&rt, "tab-0")[0] < chrome::SIDEBAR_W);
        assert!(rt.presented("tabbar").is_none());
    }

    #[test]
    fn shortcuts_switch_open_and_wrap_tabs() {
        let mut s = init();
        chrome_scene(&mut s);
        s.tabs.truncate(3);
        assert_eq!(shortcut(&mut s, 'b'), Some(true));
        assert!(!s.sidebar);
        assert_eq!(shortcut(&mut s, '9'), Some(true));
        assert_eq!(s.active, 2);
        shortcut(&mut s, '}');
        assert_eq!(s.active, 0);
        shortcut(&mut s, '{');
        assert_eq!(s.active, 2);
        shortcut(&mut s, '2');
        assert_eq!(s.active, 1);
        shortcut(&mut s, 't');
        assert_eq!((s.tabs.len(), s.active), (4, 2));
        shortcut(&mut s, 'w');
        assert_eq!((s.tabs.len(), s.active), (3, 2));
        assert_eq!(shortcut(&mut s, 'k'), None);
        assert_eq!(shortcut(&mut s, 'w'), Some(true));
        assert_eq!(shortcut(&mut s, 'w'), Some(true));
        assert_eq!((s.tabs.len(), s.active), (1, 0));
        assert_eq!(shortcut(&mut s, 'w'), Some(false));
    }

    #[test]
    fn the_ssh_tint_follows_the_setting() {
        let mut s = init();
        ssh_scene(&mut s);
        assert_eq!(s.surface(), theme::SSH_TINT);
        s.settings.ssh_tint = None;
        assert_eq!(s.surface(), BG);
        s.active = 0;
        s.settings.ssh_tint = Some([1, 2, 3]);
        assert_eq!(s.surface(), BG);
    }

    /// The window point at the middle of a cell.
    fn at(col: f32, row: f32) -> (f32, f32) {
        (
            chrome::grid_origin(true).0 + (col + 0.5) * CELL_W,
            chrome::grid_origin(true).1 + (row + 0.5) * CELL_H,
        )
    }

    #[test]
    fn the_grid_starts_at_its_origin() {
        let rt = frame(|_| {});
        let grid = rect(&rt, "grid");
        assert_eq!((grid[0], grid[1]), chrome::grid_origin(true));
    }

    #[test]
    fn dragging_over_the_grid_selects_and_a_click_clears() {
        let mut rt = frame(|_| {});
        let (x, y) = at(2.0, 1.0);
        rt.pointer_down(x, y);
        rt.frame(0.016);
        for (i, col) in [3.0, 5.0, 6.0].into_iter().enumerate() {
            let (x, y) = at(col, 3.0);
            rt.pointer_move(x, y);
            rt.frame(0.032 + 0.016 * i as f64);
        }
        let (x, y) = at(6.0, 3.0);
        rt.pointer_up(x, y);
        rt.frame(0.1);
        let sel = rt.state.tabs[0].selection.expect("the drag selected");
        assert_eq!((sel.anchor, sel.head, sel.unit), ((2, 1), (6, 3), Unit::Cell));

        let (x, y) = at(9.0, 9.0);
        rt.pointer_down(x, y);
        rt.frame(2.0);
        rt.pointer_up(x, y);
        rt.frame(2.016);
        assert_eq!(
            rt.state.tabs[0].selection, None,
            "a click without a drag clears the selection"
        );
    }

    #[test]
    fn the_input_method_caret_sits_on_the_cursor_cell() {
        let mut state = init();
        state.tabs[0].cursor = (3, 2);
        let mut rt = frame_with(state);
        rt.frame(0.016);
        let caret = rect(&rt, "ime-caret");
        let (x, y) = at(3.0, 2.0);
        assert!((caret[0] - (x - 0.5 * CELL_W)).abs() < 0.01, "caret at {caret:?}");
        assert!((caret[1] - (y - 0.5 * CELL_H)).abs() < 0.01, "caret at {caret:?}");
    }
}
