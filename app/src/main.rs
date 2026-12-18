//! The terminal's macOS app: one Rune window with a tab per shell, each on its own PTY.
//!
//! `cargo run` opens the window. With `--features tooling`, `cargo run --features tooling --
//! --snap out.png --scene basics --realtime --settle` renders a scene headless; see `cargo xtask
//! snapshot`. `cargo run --release -- --bench` measures frame cost; see `bench`.

mod actions;
mod activity;
mod bench;
mod blocks;
mod bundle;
mod chrome;
mod copymode;
mod docker;
mod find;
mod fuzzy;
mod gitview;
mod groups;
mod gutter;
mod hosts;
mod keymap;
mod keys;
mod links;
mod mux;
mod notify;
mod panes;
mod passwords;
mod picker;
mod pr;
mod probe;
mod quick;
mod selection;
mod settings;
mod shell;
mod sysmon;
mod tab;
mod theme;
mod update;
mod vt;

use std::path::PathBuf;
use std::time::Duration;

use ghostty_vt::key::Mods as VMods;
use ghostty_vt::mouse::{Action as MouseAction, Button as MouseButton};
use rune::{
    Align, App, AppSpec, Cursor, Cx, Drag, El, Ime, ImePurpose, Key, KeyEvent, MaterialParams, OptionAsAlt, Phase,
    Side, SystemMaterial, Tx, Waker, WheelEvent, col, grid,
};

use actions::Action;
use activity::{Activity, Agent};
use panes::{Pane, Rect, Split, Tool};
use picker::{Picker, Response};
use probe::{Battery, Git, Place, Probe, System};
use selection::{Point, Selection, Unit};
use settings::Settings;
use tab::{Tab, style};
use theme::{Rgb, backdrop, cell_h, cell_w, color, p};
use vt::{Handle, MouseInput};

/// Blur radius behind a translucent window, in points.
const BLUR: f32 = 30.0;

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
    ("sidebar-hidden", |s| {
        chrome_scene(s);
        s.sidebar = false;
    }),
    ("tabs-overflow", tabs_overflow_scene),
    ("ssh", ssh_scene),
    ("terminal-only", |s| {
        chrome_scene(s);
        s.focus = true;
    }),
    ("terminal-only-hover", |s| {
        chrome_scene(s);
        s.focus = true;
        s.lights = true;
    }),
    ("groups-home", groups_home_scene),
    ("status-settings", chrome::statusbar::settings_scene),
    ("status-default", chrome::statusbar::default_scene),
    ("status-minimal", chrome::statusbar::minimal_scene),
    ("status-all", chrome::statusbar::all_scene),
    ("hover", hover_scene),
    ("settings", |s| {
        chrome_scene(s);
        s.modal = true;
    }),
    ("full", |s| {
        chrome_scene(s);
        s.settings.layout = settings::Layout::Full;
        s.settings.context_panel = true;
        s.settings.show_ip = false;
    }),
    ("context", context_scene),
    ("pull-request", pull_request_scene),
    ("translucent", |s| {
        chrome_scene(s);
        s.settings.opacity = 0.93;
    }),
    ("light", |s| {
        chrome_scene(s);
        s.settings.theme = theme::Theme::GraphiteLight;
    }),
    ("scrollback", |s| scene(s, SCROLLBACK)),
    ("flood", |s| scene(s, "seq -f '%.0f' 1 1000000; exec cat")),
    ("flood-cat", |s| scene(s, FLOOD_CAT)),
    ("split", split_scene),
    ("system-a", sysmon::strip_scene),
    ("system-b", sysmon::rail_scene),
    ("ports", sysmon::ports_scene),
    ("quick-select", |s| scene(s, QUICK)),
    ("blocks", |s| {
        scene(s, BLOCKS);
        s.tabs[0].block = Some(0);
    }),
    ("help", |s| {
        chrome_scene(s);
        s.help = Some(chrome::help::Help::default());
        s.update = update::Status::NoReleases;
    }),
    ("git-a", |s| git_scene(s, "git-a")),
    ("git-a-split", |s| git_scene(s, "git-a-split")),
    ("git-b", |s| git_scene(s, "git-b")),
    ("git-prs", |s| git_scene(s, "git-prs")),
    ("git-clean", |s| git_scene(s, "git-clean")),
    ("git-norepo", |s| git_scene(s, "git-norepo")),
    ("git-nogit", |s| git_scene(s, "git-nogit")),
    ("git-nogh", |s| git_scene(s, "git-nogh")),
    ("docker", |s| docker_scene(s, docker::sample())),
    ("docker-missing", |s| {
        docker_scene(s, docker::state(docker::Engine::Missing))
    }),
    ("docker-stopped", |s| {
        let engine = docker::Engine::Stopped {
            runtime: Some(docker::Runtime::OrbStack),
            host: "unix:///Users/me/.orbstack/run/docker.sock".into(),
        };
        docker_scene(s, docker::state(engine));
    }),
    ("docker-empty", |s| {
        let engine = docker::Engine::Ready {
            context: "orbstack".into(),
        };
        docker_scene(s, docker::state(engine));
    }),
    ("groups", groups::scene),
    ("hosts", hosts_scene),
    ("hosts-settings", |s| {
        chrome_scene(s);
        s.hosts = hosts::sample();
        s.modal = true;
        s.section = chrome::settings::Section::SshHosts;
    }),
    ("passwords", |s| {
        chrome_scene(s);
        s.vault = passwords::sample();
        s.modal = true;
        s.section = chrome::settings::Section::Passwords;
    }),
    ("password-prompt", |s| {
        scene(s, SUDO);
        s.vault = passwords::sample();
    }),
    ("palette", |s| {
        scene(s, PROMPT);
        s.picker = Some(Picker::palette());
        if let Some(p) = &mut s.picker {
            p.type_text("split");
        }
    }),
];

/// The chrome's tabs and two more in the home folder, one of them active: Home gathers the
/// tabs outside a repository, and names the folder only where it is not the home folder.
fn groups_home_scene(s: &mut State) {
    chrome_scene(s);
    let home = tab::home().unwrap_or_else(|| PathBuf::from("/Users/me"));
    let at = |cwd: PathBuf, command: Option<&str>| Place {
        cwd: Some(cwd),
        program: command.and_then(|c| c.split_whitespace().next()).map(Into::into),
        command: command.map(Into::into),
        ..Place::default()
    };
    s.tabs.push(fixed(sh(PROMPT), at(home.clone(), None)));
    s.tabs
        .push(fixed(sh(IDLE), at(home.join(".config"), Some("nvim zshrc"))));
    s.active = s.tabs.len() - 2;
    s.groups.sync(&mut s.tabs);
}

/// The top tabs with more tabs than fit: the chrome's tabs twice over with the sidebar closed,
/// a tab near the end active.
fn tabs_overflow_scene(s: &mut State) {
    chrome_scene(s);
    let more = std::mem::take(&mut s.tabs);
    let again = |tab: &Tab| fixed(tab.argv.clone(), tab.place.clone());
    s.tabs = more.iter().map(again).chain(more.iter().map(again)).collect();
    for (i, tab) in more.into_iter().enumerate() {
        s.tabs[i] = tab;
    }
    s.sidebar = false;
    s.active = 9;
    s.groups.sync(&mut s.tabs);
}

/// Three panes: the basics on the left, a prompt over an idle shell on the right, the top one
/// focused so the other two are dimmed.
fn split_scene(s: &mut State) {
    scene(s, BASICS);
    let tab = &mut s.tabs[0];
    tab.split(Split::Right, None);
    tab.argv = sh(GIT_STATUS);
    tab.split(Split::Down, None);
    tab.argv = sh(IDLE);
    tab.layout.focus = 1;
    tab.fit(
        area_with(SIZE, s.sidebar, s.settings.status_bar, false),
        vt::DEFAULT_SCALE,
    );
}

/// The Docker panel zoomed over a shell, showing `d`.
fn docker_scene(s: &mut State, d: docker::Docker) {
    scene(s, IDLE);
    let tab = &mut s.tabs[0];
    tab.open_tool(Tool::Docker, Split::Right, None);
    tab.layout.toggle_zoom();
    tab.fit(
        area_with(SIZE, s.sidebar, s.settings.status_bar, false),
        vt::DEFAULT_SCALE,
    );
    s.docker = d;
}

/// A short prompt with `git status`, then `cat` to stay open.
const GIT_STATUS: &str = r#"printf '\033[1m$\033[0m git status\r\nOn branch \033[35mfeat/splits\033[0m\r\nnothing to commit, working tree clean\r\n\033[1m$\033[0m '
exec cat"#;

/// Four commands at prompts marked with OSC 133, as the shell integration marks them: one that
/// succeeds (picked, so lit), one that fails, one slow enough to show its time, then a prompt.
const BLOCKS: &str = r#"p() { printf '\033]133;A\007\033[32m~/Codes/terminal\033[0m \033[1m$\033[0m \033]133;B\007%s\r\n\033]133;C\007' "$1"; }
p 'ls'
printf 'AGENTS.md  Cargo.lock  Cargo.toml  \033[34mapp\033[0m  \033[34mdocs\033[0m  \033[34mxtask\033[0m\r\n\033]133;D;0\007'
p 'cargo test -p terminal blocks'
printf '   Compiling terminal v0.1.0\r\ntest blocks::tests::trimmed ... \033[31mFAILED\033[0m\r\n\r\ntest result: \033[31mFAILED\033[0m. 7 passed; 1 failed\r\n\033[31merror\033[0m: test failed\r\n\033]133;D;101\007'
p 'sleep 2 && echo done'
i=0; while [ $i -lt 15 ]; do printf '.'; sleep 0.2; i=$((i + 1)); done
printf '\r\ndone\r\n\033]133;D;0\007'
printf '\033]133;A\007\033[32m~/Codes/terminal\033[0m \033[1m$\033[0m \033]133;B\007'
exec cat"#;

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
            pr: None,
        })
    };
    let place = |cwd: &str, command: Option<&str>, git: Option<Git>| Place {
        cwd: Some(PathBuf::from(cwd)),
        program: command.and_then(|c| c.split_whitespace().next()).map(Into::into),
        command: command.map(Into::into),
        ssh: None,
        git,
    };
    // Under the real home folder, so the chrome shows it as `~` on every machine.
    let home = tab::home().unwrap_or_else(|| PathBuf::from("/Users/me"));
    let at = |rel: &str| home.join(rel).display().to_string();
    let (repo, tree) = (at("Codes/terminal"), at("Codes/terminal-fix"));
    let (repo, tree) = (repo.as_str(), tree.as_str());
    s.tabs = vec![
        fixed(
            sh(PROMPT),
            place(repo, None, git(repo, "feat/window-chrome", 2, 1, None)),
        ),
        fixed(
            sh(IDLE),
            place(
                &format!("{repo}/app"),
                Some("nvim src/chrome/sidebar.rs"),
                git(repo, "feat/window-chrome", 2, 1, None),
            ),
        ),
        fixed(
            sh(IDLE),
            place(repo, Some("claude"), git(repo, "feat/window-chrome", 2, 1, None)),
        ),
        fixed(
            sh(IDLE),
            place(tree, Some("cargo test -q"), git(tree, "fix/scroll", 0, 0, Some("fix"))),
        ),
        fixed(sh(IDLE), place(&at("Downloads"), Some("docker compose up"), None)),
        fixed(
            sh(IDLE),
            Place {
                cwd: Some(home.clone()),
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
        ram: Some(probe::Memory {
            used: (112 << 30) / 10,
            total: 24 << 30,
        }),
        battery: Some(Battery {
            percent: 84,
            charging: false,
        }),
        clock: "14:32".into(),
        containers: Some(3),
        date: "Wed 16 Dec".into(),
        network: probe::Network {
            local: Some("192.168.1.23".into()),
            tailscale: Some("100.101.7.42".into()),
        },
        rate: Some((1_600_000, 220_000)),
        disk: Some((312 << 30, 994 << 30)),
        cpu_hot: false,
    };
    s.probing = false;
    s.groups.sync(&mut s.tabs);
}

/// The chrome scene with the pointer resting on the waiting agent's row, its preview card open.
fn hover_scene(s: &mut State) {
    chrome_scene(s);
    s.tabs[2].argv = sh(AGENT);
    let mut activity = s.tabs[2].activity().clone();
    activity.reason = Some("Claude needs your permission to run cargo test".into());
    s.tabs[2].set_activity(activity);
    s.hovered = Some(2);
}

/// An agent's last lines, asking for permission, then `cat` to stay open.
const AGENT: &str = r#"printf '\342\217\272 Update(app/src/tab.rs)\r\n  Added 12 lines, removed 3\r\n\r\n'
printf 'Bash command: cargo test --workspace\r\nDo you want to proceed? 1. Yes  2. No\r\n'
exec cat"#;

/// The Full layout's context panel beside the waiting agent's tab, addresses shown.
fn context_scene(s: &mut State) {
    hover_scene(s);
    s.hovered = None;
    s.active = 2;
    s.settings.layout = settings::Layout::Full;
    s.settings.context_panel = true;
}

/// The context scene with the branch's pull request open and a check failing, in the status
/// bar and the context panel.
fn pull_request_scene(s: &mut State) {
    context_scene(s);
    if let Some(git) = &mut s.tabs[2].place.git {
        git.pr = Some(pr::Pr {
            number: 128,
            state: pr::State::Open,
            checks: pr::Checks::Failing,
        });
    }
}

/// The chrome scene with the native git view zoomed over the first tab, showing `name`'s
/// fixed view (see [`gitview::scene`]).
fn git_scene(s: &mut State, name: &str) {
    chrome_scene(s);
    s.open_tool(Tool::GitView, Split::Right);
    let tab = &mut s.tabs[s.active];
    tab.layout.zoomed = true;
    tab.focused_mut().git = Some(Box::new(gitview::scene(name)));
}

/// The connect picker over the Full layout, with hosts from every source and the tailnet in
/// the context panel.
fn hosts_scene(s: &mut State) {
    chrome_scene(s);
    s.settings.layout = settings::Layout::Full;
    s.settings.context_panel = true;
    s.hosts = hosts::sample();
    s.picker = Some(Picker::hosts(&s.hosts));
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

/// `sudo` asking for a password; the scene's saved passwords offer one.
const SUDO: &str = r#"printf '\033[1m$\033[0m sudo softwareupdate -l\r\n[sudo] password for me: '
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

/// A commit, a URL, paths, an address and references to pick with quick select; its script
/// presses ⌘⇧Space.
const QUICK: &str = r#"printf '\033[1m$\033[0m git log --oneline -2\r\n\033[33m4be1d59\033[0m test: snapshot a tab split into three panes\r\n\033[33m3e7262e\033[0m feat(app): split a tab into panes (ABC-42)\r\n'
printf '\033[1m$\033[0m cargo run\r\n   Compiling terminal v0.0.0 (/Users/me/Codes/terminal/app)\r\nerror: see app/src/main.rs:120 and https://doc.rust-lang.org/error-index.html\r\n'
printf 'listening on 127.0.0.1:8080, fixes Zovaris/terminal#12\r\n\033[1m$\033[0m '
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
    /// Set when the last tab closed on purpose, so quitting ends its shells rather than
    /// detaching from them.
    ending: bool,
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
    /// Terminal only (⌘.): no sidebar, tabs, captions or status bar, only the terminal.
    focus: bool,
    /// Whether the pointer is at (or just left) the window buttons' corner in Terminal only.
    lights: bool,
    /// The tab whose preview card is open, while the pointer rests on its row.
    hovered: Option<usize>,
    /// The top tab whose close button the pointer is on; an inactive tab's button only shows
    /// then, so only then does it close the tab.
    over_close: Option<usize>,
    /// Whether the settings modal is open, and the section it shows.
    modal: bool,
    section: chrome::settings::Section,
    /// The config file the settings modal writes to; `None` in scenes and tests.
    config: Option<PathBuf>,
    /// The projects picker or the command palette, while one is open.
    picker: Option<Picker>,
    /// The help overlay (⌘/), while it is open.
    help: Option<chrome::help::Help>,
    /// The system monitor's readings, sampled while a system pane shows.
    monitor: sysmon::Monitor,
    /// The Docker panel's containers and logs, asked for while a docker pane shows.
    docker: docker::Docker,
    /// The last update check's answer, and the check while it runs.
    update: update::Status,
    check: Option<update::Check>,
    /// The hosts to connect to, and the Tailscale status.
    hosts: hosts::Hosts,
    /// The saved passwords' labels; their secrets stay in the Keychain.
    vault: passwords::Vault,
    /// The tab groups.
    groups: groups::Groups,
    /// A message shown at the bottom of the window until it expires, such as a keybinding that
    /// took over a default shortcut.
    notice: Option<(String, std::time::Instant)>,
}

impl State {
    /// The window background: the SSH tint while the active tab is on SSH, if set.
    fn surface(&self) -> Rgb {
        match (&self.tabs[self.active].place.ssh, self.settings.ssh_tint()) {
            (Some(_), Some(tint)) => tint,
            _ => p().bg,
        }
    }

    /// Applies the settings after `keys` changed in the modal or from a shortcut: the theme,
    /// font and opacity for every pane of every tab, then writes those keys to the config.
    pub fn changed(&mut self, keys: &[&str]) {
        apply(&self.settings);
        for tab in &mut self.tabs {
            for pane in &mut tab.panes {
                pane.restyle();
            }
        }
        if let Some(path) = &self.config
            && let Err(e) = settings::save(path, &self.settings, keys)
        {
            eprintln!("lena: cannot save {}: {e}", path.display());
        }
    }

    /// Picks a layout preset: Minimal closes the sidebar and keeps a short status bar, Terminal
    /// only hides both, the others show both.
    pub fn set_layout(&mut self, layout: settings::Layout) {
        use settings::Layout::{Full, Minimal, TerminalOnly};
        let full = !matches!(layout, Minimal | TerminalOnly);
        self.settings.layout = layout;
        self.settings.status_bar = layout != TerminalOnly;
        self.settings.context_panel = layout == Full;
        self.sidebar = full;
        self.focus = layout == TerminalOnly;
        self.changed(&["layout", "status-bar", "context-panel"]);
    }

    /// Changes the font size by `by` points, within the allowed range.
    pub fn step_font_size(&mut self, by: f32) {
        self.set_font_size(self.settings.font_size + by);
    }

    pub fn set_font_size(&mut self, size: f32) {
        let size = size.round().clamp(theme::MIN_SIZE, theme::MAX_SIZE);
        if size != self.settings.font_size {
            self.settings.font_size = size;
            self.changed(&["font-size"]);
        }
    }

    /// Changes the window opacity by `by`, from 0.5 to 1.
    pub fn step_opacity(&mut self, by: f32) {
        let opacity = ((self.settings.opacity + by) * 100.0).round() / 100.0;
        self.settings.opacity = opacity.clamp(0.5, 1.0);
        self.changed(&["opacity"]);
    }

    /// Whether each pane shows its caption: on in the settings, and not in Terminal only.
    fn captions_shown(&self) -> bool {
        self.settings.pane_captions && !self.focus
    }

    /// What the chrome takes from each side of the window.
    fn insets(&self) -> chrome::Insets {
        if self.focus {
            chrome::Insets::NONE
        } else {
            chrome::Insets::new(self.sidebar, self.status_bar_shown(), chrome::context::shown(self))
        }
    }

    /// Whether the status bar shows: on in the settings, and not in Terminal only.
    fn status_bar_shown(&self) -> bool {
        self.settings.status_bar && !self.focus
    }

    /// The tabs' indices in the order the sidebar and the top tabs show them.
    fn order(&self) -> Vec<usize> {
        self.groups.order(&self.tabs, self.settings.group_tabs)
    }

    /// Goes to the tab `by` places from the active one in the shown order, wrapping around.
    fn step_tab(&mut self, by: isize) {
        let order = self.order();
        let n = order.len() as isize;
        let at = order.iter().position(|&i| i == self.active).unwrap_or(0) as isize;
        self.active = order[(at + by).rem_euclid(n) as usize];
    }

    /// Opens a tab after the active one, in the active tab's folder, and switches to it.
    fn open_tab(&mut self) {
        let here = self.tabs.get(self.active).and_then(|t| t.place.cwd.clone());
        self.open_tab_with(Vec::new(), here);
    }

    /// Opens a tab after the active one in `here` (the app's folder when `None`) and switches
    /// to it.
    /// The tab joins the group for the project `here` is in.
    fn open_tab_in(&mut self, here: Option<PathBuf>) {
        let origin = groups::Origin::at(here.as_deref());
        self.open_tab_with(Vec::new(), here);
        self.tabs[self.active].group.id = self.groups.for_origin(origin);
    }

    /// Opens a tab after the active one running `argv` (an `ssh` command, say) and switches to it.
    fn open_tab_running(&mut self, argv: Vec<String>) {
        self.open_tab_with(argv, None);
    }

    fn open_tab_with(&mut self, argv: Vec<String>, here: Option<PathBuf>) {
        let mut tab = Tab::new(argv, here, self.tabs[self.active].requested.get());
        tab.scrollback = self.settings.scrollback;
        tab.group.id = self.current_group();
        if let Some(wake) = &self.wake {
            tab.start(wake.clone());
        }
        self.active += 1;
        self.tabs.insert(self.active, tab);
        self.hovered = None;
        self.watch();
    }

    /// Opens a tab after the active one attached to server session `id`, and switches to it.
    fn attach_tab(&mut self, id: u64) {
        let mut tab = Tab::new(Vec::new(), None, self.tabs[self.active].requested.get());
        tab.scrollback = self.settings.scrollback;
        tab.panes[0].session = Some(id);
        if let Some(wake) = &self.wake {
            tab.start(wake.clone());
        }
        self.active += 1;
        self.tabs.insert(self.active, tab);
        self.hovered = None;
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
            self.hovered = None;
            if self.active > i || self.active == self.tabs.len() {
                self.active -= 1;
            }
            self.watch();
        }
        true
    }

    /// Opens the settings, closing the help overlay or a picker first: one modal at a time.
    pub fn open_settings(&mut self) {
        self.help = None;
        self.picker = None;
        self.modal = true;
    }

    /// [`Self::close`], quitting after the last tab.
    pub fn close_or_quit(&mut self, i: usize, tx: &mut Tx) {
        if !self.close(i) {
            self.ending = true;
            tx.quit();
        }
    }

    /// Tells the probe which shells to sample.
    fn watch(&self) {
        if let Some(probe) = &self.probe {
            probe.watch(self.tabs.iter().flat_map(Tab::pids).collect());
        }
    }

    /// Opens `tool` in a pane split off the active tab's focused pane in `split`'s direction, or
    /// closes it when the tab already shows it.
    pub fn open_tool(&mut self, tool: Tool, split: Split) {
        self.tabs[self.active].open_tool(tool, split, self.wake.as_ref());
        self.watch();
    }

    /// Runs `action`; the outcome says what is left for the window to do.
    pub fn run(&mut self, action: Action) -> Outcome {
        let n = self.tabs.len();
        let tab = &mut self.tabs[self.active];
        match action {
            Action::NewTab => self.open_tab(),
            Action::NewGroup => self.open_tab_in_new_group(),
            Action::MoveToGroup => {
                (self.modal, self.help) = (false, None);
                self.picker = Some(Picker::groups(&self.groups, self.current_group()));
            }
            Action::RenameGroup => self.start_rename(self.current_group()),
            Action::CloseGroup => return Outcome::CloseGroup(self.current_group()),
            Action::ClosePane => {
                let focus = tab.layout.focus;
                if !tab.close_pane(focus) {
                    return if self.close(self.active) {
                        Outcome::Done
                    } else {
                        self.ending = true;
                        Outcome::Quit
                    };
                }
                self.watch();
            }
            // Tabs go by the order the sidebar and the top tabs show them.
            Action::NextTab => self.step_tab(1),
            Action::PrevTab => self.step_tab(-1),
            Action::GoToTab(i) => self.active = self.order()[i.min(n - 1)],
            Action::LastTab => self.active = self.order()[n - 1],
            Action::MoveTab(by) => self.move_tab_by(by),
            Action::ToggleSidebar => self.sidebar = !self.sidebar,
            Action::ContextPanel => chrome::context::toggle(self),
            Action::StatusBar => {
                self.settings.status_bar = !self.settings.status_bar;
                self.changed(&["status-bar"]);
            }
            Action::FocusMode => {
                self.focus = !self.focus;
                self.lights = false;
                self.hovered = None;
            }
            Action::Settings => self.open_settings(),
            Action::Help => {
                self.modal = false;
                self.picker = None;
                chrome::help::toggle(self);
            }
            Action::CheckUpdates => chrome::help::check_updates(self),
            Action::Sessions => {
                let Some(socket) = mux::active() else {
                    return Outcome::Unhandled;
                };
                self.modal = false;
                self.help = None;
                self.picker = match mux::client::list(socket) {
                    Ok(list) => Some(Picker::sessions(list)),
                    Err(e) => {
                        eprintln!("lena: cannot list the sessions: {e}");
                        None
                    }
                };
            }
            Action::DetachTab => {
                if mux::active().is_none() {
                    return Outcome::Unhandled;
                }
                if n == 1 {
                    return Outcome::Quit;
                }
                for term in tab.panes.iter().filter_map(|p| p.term.as_ref()) {
                    term.detach();
                }
                self.close(self.active);
            }
            Action::Find => find::open(tab.focused_mut()),
            Action::FindNext => find::step(tab.focused(), false),
            Action::FindPrev => find::step(tab.focused(), true),
            Action::Copy => {
                let pane = tab.focused();
                return pane.selected_text().map_or(Outcome::Unhandled, Outcome::Copy);
            }
            Action::Paste => return Outcome::Paste,
            Action::Split(split) => {
                tab.split(split, self.wake.as_ref());
                self.watch();
            }
            Action::Focus(dir) => {
                tab.layout.move_focus(dir);
            }
            Action::Resize(dir) => {
                tab.layout.resize(dir, panes::STEP);
            }
            Action::Zoom => {
                tab.layout.toggle_zoom();
            }
            Action::RotatePanes => {
                tab.layout.rotate();
            }
            Action::Drawer => {
                tab.toggle_drawer(self.wake.as_ref());
                self.watch();
            }
            Action::Tool(tool) => self.open_tool(tool, Split::Right),
            Action::Ports => sysmon::open_ports(self),
            Action::Projects | Action::Palette | Action::Connect | Action::PastePassword => {
                let host = tab.place.ssh.clone();
                let kind = match action {
                    Action::Projects => picker::Kind::Projects,
                    Action::Connect => picker::Kind::Hosts,
                    Action::PastePassword => picker::Kind::Passwords,
                    _ => picker::Kind::Palette,
                };
                self.modal = false;
                self.help = None;
                self.picker = match &self.picker {
                    Some(p) if p.kind == kind => None,
                    _ => Some(match kind {
                        picker::Kind::Projects => Picker::projects(),
                        picker::Kind::Hosts => Picker::hosts(&self.hosts),
                        picker::Kind::Passwords => Picker::passwords(&self.vault, host.as_deref()),
                        picker::Kind::Palette | picker::Kind::Sessions | picker::Kind::Groups => Picker::palette(),
                    }),
                };
            }
            Action::CopyMode => {
                let pane = tab.focused_mut();
                if pane.copy.is_some() {
                    copymode::close(pane);
                } else {
                    pane.quick = None;
                    copymode::open(pane);
                }
            }
            Action::QuickSelect => {
                let pane = tab.focused_mut();
                if pane.quick.take().is_none() {
                    copymode::close(pane);
                    quick::open(pane);
                }
            }
            Action::ScrollPage(pages) if !tab.focused_mut().page(pages) => return Outcome::Unhandled,
            Action::ScrollPage(_) => {}
            Action::ScrollToEdge(bottom) => {
                let pane = tab.focused_mut();
                let Some(term) = pane.term.as_ref().filter(|t| t.scrollable()) else {
                    return Outcome::Unhandled;
                };
                // Past the longest history the setting allows, so it lands on the edge.
                term.scroll(vt::Scroll::Lines(if bottom { 1 } else { -1 } * 2_000_000));
            }
            Action::PrevPrompt | Action::NextPrompt => {
                let pane = tab.focused_mut();
                if let Some(term) = pane.term.as_ref().filter(|t| t.scrollable()) {
                    let n = if action == Action::PrevPrompt { -1 } else { 1 };
                    term.scroll(vt::Scroll::Prompts(n));
                }
            }
            Action::CopyOutput | Action::CopyCommand | Action::Rerun | Action::PrevFailed | Action::NextFailed => {
                return gutter::act(tab.focused_mut(), action);
            }
            Action::Clear => {
                let pane = tab.focused_mut();
                pane.selection = None;
                if let Some(term) = &pane.term {
                    term.clear();
                }
            }
            Action::Send(bytes) => {
                let pane = tab.focused_mut();
                pane.selection = None;
                if let Some(term) = &pane.term {
                    term.text(bytes.into());
                }
            }
        }
        Outcome::Done
    }
}

/// What an action leaves for the window to do once the state has changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Done,
    /// The action did not apply, so the key goes on.
    Unhandled,
    /// The last tab closed.
    Quit,
    Copy(String),
    /// Paste the clipboard into the focused pane.
    Paste,
    /// Close this group, asking first when something runs in it.
    CloseGroup(groups::GroupId),
}

/// The room for the panes in a window of `w` × `h` points, inside what the chrome takes, in the
/// body's own points.
fn body_area((w, h): (f32, f32), i: chrome::Insets) -> Rect {
    [
        0.0,
        0.0,
        (w - i.left - i.right).max(0.0),
        (h - i.top - i.bottom).max(0.0),
    ]
}

/// The room for the panes with the sidebar (else the tab row), the status bar and the context
/// panel as given.
fn area_with(size: (f32, f32), sidebar: bool, status_bar: bool, context: bool) -> Rect {
    body_area(size, chrome::Insets::new(sidebar, status_bar, context))
}

/// The grid that fits a window of `w` × `h` points with a single pane and the status bar.
fn grid_size(size: (f32, f32), sidebar: bool) -> (u16, u16) {
    panes::cells(area_with(size, sidebar, true, false))
}

/// Points the settings at the theme, the font and the window opacity, which the terminal
/// threads read too.
fn apply(settings: &Settings) {
    theme::set_theme(settings.theme);
    theme::set_font(settings.font, settings.font_size);
    theme::set_opacity(settings.opacity);
    theme::set_translucent(settings.translucent_chrome);
    tab::LIGATURES.store(settings.ligatures, std::sync::atomic::Ordering::Relaxed);
    shell::ENABLED.store(settings.shell_integration, std::sync::atomic::Ordering::Relaxed);
    links::set_issue_url(settings.issue_url.clone());
}

fn init() -> State {
    let mut s = State {
        // Scenes and tests draw an opaque window, so they don't depend on the desktop behind.
        settings: Settings {
            opacity: 1.0,
            ..Settings::default()
        },
        tabs: vec![Tab::new(Vec::new(), None, grid_size(SIZE, true))],
        active: 0,
        system: System::default(),
        probing: true,
        probe: None,
        wake: None,
        title: String::new(),
        channels: Vec::new(),
        sidebar: true,
        focus: false,
        lights: false,
        hovered: None,
        over_close: None,
        modal: false,
        section: chrome::settings::Section::default(),
        config: None,
        picker: None,
        help: None,
        monitor: sysmon::Monitor::default(),
        docker: docker::Docker::default(),
        update: update::Status::default(),
        check: None,
        hosts: hosts::Hosts::default(),
        vault: passwords::Vault::default(),
        ending: false,
        groups: groups::Groups::default(),
        notice: None,
    };
    s.groups.sync(&mut s.tabs);
    s
}

fn setup(s: &mut State, wake: Waker) {
    if s.probing {
        s.settings = Settings::load();
        s.config = settings::path();
        s.sidebar = !matches!(
            s.settings.layout,
            settings::Layout::Minimal | settings::Layout::TerminalOnly
        );
        s.focus = s.settings.layout == settings::Layout::TerminalOnly;
        for tab in &mut s.tabs {
            tab.scrollback = s.settings.scrollback;
        }
    }
    apply(&s.settings);
    if s.probing {
        let conflicts = keymap::install(&s.settings.keybinds);
        for c in &conflicts {
            eprintln!("lena: keybind: {}", c.message());
        }
        s.notice = match conflicts.as_slice() {
            [] => None,
            [one] => Some(one.message()),
            [first, rest @ ..] => Some(format!("{} (and {} more; see the log)", first.message(), rest.len())),
        }
        .map(|m| (m, std::time::Instant::now()));
    }
    if s.probing && s.settings.persist_sessions && mux::enable() {
        restore(s);
    }
    for tab in &mut s.tabs {
        tab.start(wake.clone());
    }
    if s.probing {
        match Probe::start(wake.clone()) {
            Ok(probe) => s.probe = Some(probe),
            Err(e) => eprintln!("lena: cannot start the status probe: {e}"),
        }
        notify::listen(wake.clone());
        s.hosts = hosts::Hosts::load(wake.clone());
        s.vault = passwords::Vault::load();
        s.channels.push(Box::new(notify::System));
    }
    s.wake = Some(wake);
    s.watch();
}

/// Puts back the tabs and splits saved when the app last quit with its shells detached; each
/// pane attaches to its session when it starts.
fn restore(s: &mut State) {
    let Some(saved) = mux::layout::path()
        .and_then(|p| mux::layout::take(&p))
        .or_else(|| mux::layout::legacy_path().and_then(|p| mux::layout::take(&p)))
    else {
        return;
    };
    let size = s.tabs[0].requested.get();
    s.active = saved.active;
    let (saved_groups, members) = (saved.groups.clone(), saved.members());
    s.tabs = saved.into_tabs(size, s.settings.scrollback);
    s.groups.restore(saved_groups, &mut s.tabs, &members);
}

/// When the window closes: with sessions in the server, saves the layout and detaches from its
/// shells, unless the last tab closed on purpose, which ends them.
fn on_close(s: &mut State, _: &mut Tx) {
    let Some(socket) = mux::active() else { return };
    let panes = || s.tabs.iter().flat_map(|t| t.panes.iter());
    if s.ending {
        for id in panes().filter_map(|p| p.term.as_ref()?.session) {
            let _ = mux::client::kill(socket, id);
        }
        return;
    }
    for term in panes().filter_map(|p| p.term.as_ref()) {
        term.detach();
    }
    if let Some(path) = mux::layout::path() {
        let saved = mux::layout::Saved::of(&s.tabs, s.active).with_groups(&s.groups, &s.tabs);
        if let Err(e) = mux::layout::save(&path, &saved) {
            eprintln!("lena: cannot save the layout: {e}");
        }
    }
}

fn poll(s: &mut State, _: f64, tx: &mut Tx) -> bool {
    let mut changed = false;
    for tab in &mut s.tabs {
        changed |= tab.pump();
    }
    if s.tabs.iter().any(|t| t.panes.iter().any(Pane::exited)) {
        if let Some(i) = s.tabs.iter_mut().position(|t| !t.reap()) {
            s.close_or_quit(i, tx);
        }
        s.watch();
        changed = true;
    }
    if let Some(report) = s.probe.as_ref().and_then(Probe::latest) {
        for pane in s.tabs.iter_mut().flat_map(|t| t.panes.iter_mut()) {
            if let Some(place) = pane.pid().and_then(|pid| report.places.get(&pid)) {
                if let Some(host) = place.ssh.as_deref().filter(|_| place.ssh != pane.place.ssh) {
                    s.hosts.remember(host);
                }
                pane.place = place.clone();
            }
        }
        s.system = report.system;
        changed = true;
    }
    changed |= track(s);
    if s.notice.as_ref().is_some_and(|(_, at)| at.elapsed() > NOTICE_FOR) {
        s.notice = None;
        changed = true;
    }
    changed |= groups::poll(s) | s.groups.sync(&mut s.tabs);
    changed |= chrome::help::poll(s);
    changed |= sysmon::poll(s);
    changed |= docker::poll(s);
    changed |= s.hosts.poll();
    let title = s.tabs[s.active].title();
    if title != s.title {
        tx.set_title(title.clone());
        s.title = title;
    }
    changed
}

/// Updates each pane's activity, posts the notifications they ask for, and switches to the
/// pane whose notification was clicked; true when any activity changed. A tab shows its focused
/// pane's activity.
fn track(s: &mut State) -> bool {
    let clicked = notify::take_clicks();
    if let Some((i, id)) = clicked.iter().rev().find_map(|pid| {
        s.tabs
            .iter()
            .enumerate()
            .find_map(|(i, t)| t.panes.iter().find(|p| p.pid() == Some(*pid)).map(|p| (i, p.id)))
    }) {
        s.active = i;
        s.tabs[i].layout.focus = id;
        notify::bring_to_front();
    }
    let now = std::time::Instant::now();
    let mut changed = !clicked.is_empty();
    let mut focused = None;
    for (i, tab) in s.tabs.iter_mut().enumerate() {
        let focus = tab.layout.focus;
        for pane in &mut tab.panes {
            let before = pane.activity().clone();
            let active = i == s.active && pane.id == focus;
            for notice in pane.track(active, now) {
                if !s.channels.is_empty()
                    && notify::should_post(active, *focused.get_or_insert_with(notify::app_focused))
                {
                    notify::post(&s.channels, &notice, pane.pid());
                }
            }
            changed |= *pane.activity() != before;
        }
    }
    changed
}

fn on_key(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if s.groups.renaming.is_some() && ev.key == Key::Escape {
        s.finish_rename(false);
        return true;
    }
    if let Key::Command(c) = ev.key
        && !ev.mods.ctrl
        && !ev.mods.alt
        && let Some(done) = window_shortcut(s, c, tx)
    {
        return done;
    }
    if s.modal {
        return false;
    }
    if s.help.is_some() {
        if actions::of(ev) == Some(Action::Help) {
            return perform(s, Action::Help, tx);
        }
        return chrome::help::on_key(s, ev, tx);
    }
    if s.picker.is_some() {
        return on_picker_key(s, ev, tx);
    }
    if sysmon::focused(s) && sysmon::on_key(s, ev) {
        return true;
    }
    if docker::focused(s) && docker::on_key(s, ev, tx) {
        return true;
    }
    let tab = s.tabs[s.active].focused_mut();
    if let Some(hits) = tab.quick.take() {
        if let Key::Text(t) = &ev.key
            && !ev.mods.cmd
            && let Some((text, paste)) = quick::pick(&hits, t)
        {
            if paste && let Some(term) = &tab.term {
                term.paste(text.clone());
            }
            tx.copy(text);
            return true;
        }
        if actions::of(ev) == Some(Action::QuickSelect) {
            return true;
        }
    }
    if tab.copy.is_some() && !ev.mods.cmd {
        if let copymode::Outcome::Copy(text) = copymode::on_key(tab, ev) {
            tx.copy(text);
        }
        return true;
    }
    if let Some(Action::ScrollPage(pages)) = actions::of(ev)
        && tab.page(pages)
    {
        return true;
    }
    if tab.find.is_some() && !ev.mods.cmd {
        find::on_key(tab, ev);
        return true;
    }
    // The commit box keeps the editing keys a field has, ⌘ ones included.
    if let Some(git) = tab.git.as_deref_mut()
        && let Some(copy) = git.commit_key(ev)
    {
        if let Some(text) = copy {
            tx.copy(text);
        }
        return true;
    }
    // Shift+PageUp/PageDown scrolled above when they could; otherwise the program gets them.
    if let Some(action) = actions::of(ev).filter(|a| !matches!(a, Action::ScrollPage(_))) {
        return perform(s, action, tx);
    }
    let tab = s.tabs[s.active].focused_mut();
    if let Some(git) = &mut tab.git {
        let took = git.on_key(ev);
        gitview::serve(s, tx);
        return took;
    }
    match (&tab.term, keys::input(ev, tx.key_base())) {
        (Some(term), Some(input)) => {
            term.key(input);
            true
        }
        _ => false,
    }
}

/// Shortcuts that also work while the settings are open: ⌘, opens and closes them, ⌘+ and ⌘−
/// change the font size, ⌘0 resets it.
fn window_shortcut(s: &mut State, c: char, tx: &mut Tx) -> Option<bool> {
    match c {
        ',' if s.modal => chrome::settings::close(s, tx),
        ',' => s.open_settings(),
        '=' | '+' => s.step_font_size(1.0),
        '-' | '_' => s.step_font_size(-1.0),
        '0' => s.set_font_size(theme::DEFAULT_SIZE),
        _ => return None,
    }
    Some(true)
}

/// A key while a picker is open: ⌘P and ⌘⇧P switch or close it, any other key stays in it.
/// Picking a project opens it in a new tab; picking an action closes the picker and runs it.
fn on_picker_key(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if let Some(action @ (Action::Projects | Action::Palette | Action::Connect | Action::PastePassword)) =
        actions::of(ev)
    {
        return perform(s, action, tx);
    }
    let Some(picker) = &mut s.picker else { return false };
    match picker.on_key(ev) {
        Response::Keep => {}
        Response::Close => s.picker = None,
        Response::Pick(picker::Pick::Kill(id)) => {
            // The picker stays open on the rest.
            if let Some(socket) = mux::active()
                && let Err(e) = mux::client::kill(socket, id)
            {
                eprintln!("lena: cannot end session {id}: {e}");
            }
        }
        Response::Pick(pick) => {
            s.picker = None;
            match pick {
                picker::Pick::Open(dir) => s.open_tab_in(Some(dir)),
                picker::Pick::Attach(id) => s.attach_tab(id),
                picker::Pick::Kill(_) => {}
                picker::Pick::Run(action) => {
                    perform(s, action, tx);
                }
                picker::Pick::Connect { argv, split: false } => s.open_tab_running(argv),
                picker::Pick::Connect { argv, split: true } => {
                    s.tabs[s.active].split_running(argv, Split::Right, s.wake.as_ref());
                    s.watch();
                }
                picker::Pick::Password(label) => passwords::paste(s, &label),
                picker::Pick::Group(Some(id)) => s.move_tab(s.active, id, None),
                picker::Pick::Group(None) => s.move_to_new_group(),
            }
        }
    }
    true
}

/// Runs `action` and does what it leaves for the window; false when it did not apply.
fn perform(s: &mut State, action: Action, tx: &mut Tx) -> bool {
    match s.run(action) {
        Outcome::Done => true,
        Outcome::Unhandled => false,
        Outcome::Quit => {
            tx.quit();
            true
        }
        Outcome::Copy(text) => {
            tx.copy(text);
            true
        }
        Outcome::CloseGroup(id) => {
            s.ask_close_group(id, tx);
            true
        }
        Outcome::Paste => {
            tx.read_clipboard(|s: &mut State, content, _| {
                let tab = s.tabs[s.active].focused_mut();
                if tab.find.is_some() {
                    find::type_text(tab, content.text());
                } else if let Some(git) = &mut tab.git {
                    git.type_text(content.text());
                } else if let Some(term) = &tab.term
                    && !content.text().is_empty()
                {
                    tab.selection = None;
                    term.paste(content.text().to_owned());
                }
            });
            true
        }
    }
}

/// Dead keys and other compositions: the preedit is drawn at the cursor, the commit is typed.
fn on_ime(s: &mut State, ev: &Ime, _: &mut Tx) -> bool {
    let tab = s.tabs[s.active].focused_mut();
    match ev {
        Ime::Preedit(text, ..) => tab.preedit.clone_from(text),
        Ime::Commit(text) => {
            tab.preedit.clear();
            if let Some(picker) = &mut s.picker {
                picker.type_text(text);
            } else if tab.find.is_some() {
                find::type_text(tab, text);
            } else if let Some(git) = &mut tab.git {
                git.type_text(text);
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
fn caret(tab: &Pane, origin: (f32, f32), surface: Rgb) -> El {
    let x = origin.0 + f32::from(tab.cursor.0) * cell_w();
    let y = origin.1 + f32::from(tab.cursor.1) * cell_h();
    let cols = tab.preedit.chars().count() as f32;
    let mut caret = rune::col()
        .key("ime-caret")
        .anchored_rect([x, y, 0.0, cell_h()], Side::Right, Align::Start, 0.0)
        .size((cols * cell_w()).max(1.0), cell_h())
        .ime_cursor()
        .ime_option_as_alt_mode(OptionAsAlt::Left)
        .ime_purpose(ImePurpose::Terminal);
    if !tab.preedit.is_empty() {
        let underline = rune::el().size(cols * cell_w(), 1.0).fill(color(p().fg));
        caret = caret
            .fill(color(surface))
            .child(rune::text(tab.preedit.as_str()).font(style()).color(color(p().fg)))
            .child(underline);
    }
    caret
}

/// The cell under a point in the grid's own points, clamped to the screen.
fn cell_at(tab: &Pane, x: f32, y: f32) -> Point {
    let col = (x / cell_w()).max(0.0) as u16;
    let row = (y / cell_h()).max(0.0) as u16;
    let last_row = (tab.rows.len() as u16).saturating_sub(1);
    (col.min(tab.cols.saturating_sub(1)), row.min(last_row))
}

/// Whether a press goes to the app as a mouse report: only while the app asked for reports,
/// and never with Shift held, which always selects locally.
fn reports_to_app(shift: bool, tracking: bool) -> bool {
    tracking && !shift
}

/// A press and drag on the grid, in the grid's own points: reported to the app when it asked
/// for mouse reports and Shift is up, otherwise a selection by cells, words (double click) or
/// lines (triple click).
fn on_drag(tab: &mut Pane, d: &Drag) {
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
        tab.reporting = reports_to_app(mods.shift, tab.term.as_ref().is_some_and(Handle::mouse_tracking));
        tab.selection = (!tab.reporting).then(|| Selection::new(at, Unit::from_clicks(d.clicks)));
    }
    if tab.reporting {
        let action = match d.phase {
            Phase::Down => MouseAction::Press,
            Phase::Move => MouseAction::Motion,
            _ => MouseAction::Release,
        };
        let mut vmods = VMods::empty();
        vmods.set(VMods::CTRL, mods.ctrl);
        vmods.set(VMods::ALT, mods.alt);
        if let Some(term) = &tab.term {
            term.mouse(MouseInput {
                action,
                button: Some(MouseButton::Left),
                x: d.x,
                y: d.y,
                mods: vmods,
            });
        }
        return;
    }
    let Some(sel) = &mut tab.selection else { return };
    sel.head = at;
    // A click that slid over a cell or two of empty screen would otherwise leave a lone
    // highlighted square with nothing to copy.
    if d.phase != Phase::Down && d.phase != Phase::Move && (sel.is_empty() || blank(sel, &tab.lines)) {
        tab.selection = None;
    }
}

/// Whether `sel` covers only blank cells.
fn blank(sel: &Selection, lines: &[Vec<char>]) -> bool {
    sel.text_with(lines, |_, _| None).trim().is_empty()
}

fn view(s: &State, cx: &mut Cx<State>) -> El {
    cx.set_titlebar(chrome::titlebar_for(s));
    let tab = &s.tabs[s.active];
    let insets = s.insets();
    // Captions mark the focused pane; without them, the others dim.
    let captions = s.captions_shown();
    theme::set_captions(captions);
    let area = body_area(cx.window_size(), insets);
    tab.fit(area, cx.env().scale);
    let (rects, dividers) = tab.layout.layout(area);
    let surface = s.surface();
    let focus = tab.layout.focus;
    let dim = !captions && rects.len() > 1;
    let shown: Vec<panes::PaneId> = tab
        .layout
        .all()
        .into_iter()
        .filter(|&id| tab.layout.hidden != Some(id))
        .collect();
    let mut body = rune::el()
        .key("body")
        .w_full()
        .grow(1.0)
        .clip_rounded(0.0)
        .fill(backdrop(surface));
    let mut bars = Vec::new();
    let mut focus_rect = area;
    for &(id, rect) in &rects {
        let Some(pane) = tab.pane(id) else { continue };
        let inner = if captions {
            let at = shown.iter().position(|&p| p == id).map_or(1, |i| i + 1);
            body = body.child(chrome::caption::view(pane, rect, at, shown.len(), id == focus));
            let h = theme::CAPTION_H;
            [rect[0], rect[1] + h, rect[2], (rect[3] - h).max(0.0)]
        } else {
            rect
        };
        if id == focus {
            focus_rect = inner;
        }
        let dim = (dim && id != focus).then_some(surface);
        body = body.child(match pane.kind {
            panes::PaneKind::Tool(Tool::GitView) => match &pane.git {
                Some(git) => gitview::view(git, id, inner, dim),
                None => pane_view(pane, inner, dim),
            },
            panes::PaneKind::Tool(Tool::Docker) => docker::view::view(&s.docker, id, inner, dim),
            panes::PaneKind::Tool(tool) if tool.native() => sysmon::view::view(s, id, inner, dim),
            _ => pane_view(pane, inner, dim),
        });
        bars.extend(scrollbar(pane, grid_origin(insets, inner)));
    }
    for d in dividers {
        body = body.children(divider(d));
    }
    let pane = tab.focused();
    let origin = grid_origin(insets, focus_rect);
    let w = f32::from(pane.cols) * cell_w();
    // Each part of the window fills its own background, so a translucent window shows the
    // desktop through all of them evenly; the text over them stays opaque.
    col()
        .key("root")
        .w_full()
        .h_full()
        .children(vibrancy())
        .child(chrome::view(s, cx, body))
        .child(caret(pane, origin, surface))
        .children(find::view(pane, origin, w))
        .children(copymode::view(pane, origin, w))
        .children(quick::view(pane, origin))
        .children(chrome::passwords::prompt_hint(s, pane, origin))
        .children(bars)
        .children(chrome::hover_card(s))
        .children(
            s.picker
                .as_ref()
                .map(|p| picker::view(p, cx.window_size(), chrome::left(s.sidebar)))
                .into_iter()
                .flatten(),
        )
        .children(chrome::settings::view(s))
        .children(chrome::help::view(s))
        .children(notice(s, cx.window_size()))
}

/// How long a notice stays.
const NOTICE_FOR: Duration = Duration::from_secs(8);

/// The notice at the bottom of the window, if any; a click dismisses it.
fn notice(s: &State, (w, h): (f32, f32)) -> Option<El> {
    let (message, _) = s.notice.as_ref()?;
    let card_w = (w - 24.0).clamp(0.0, 520.0);
    Some(
        rune::row()
            .key("notice")
            .absolute((w - card_w) / 2.0, h - 56.0)
            .w(card_w)
            .min_h(32.0)
            .px(12.0)
            .py(8.0)
            .radius(8.0)
            .center_y()
            .fill(color(p().bar))
            .border(1.0, color(p().line))
            .role("status")
            .on_press(|s: &mut State, _: &mut Tx| s.notice = None)
            .child(
                rune::text(message.clone())
                    .font(chrome::ui(12.0, 400.0))
                    .color(color(p().fg))
                    .max_lines(2)
                    .shrink(),
            ),
    )
}

/// A blur of the desktop behind the window while it is translucent, as WezTerm's
/// `macos_window_background_blur`.
fn vibrancy() -> Option<El> {
    (theme::opacity() < 1.0).then(|| {
        rune::el()
            .key("vibrancy")
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .system_material_with(SystemMaterial::Backdrop, MaterialParams::new().blur(BLUR))
    })
}

/// Where the grid of a pane laid out at `rect` in the body sits in the window.
fn grid_origin(insets: chrome::Insets, rect: Rect) -> (f32, f32) {
    (
        insets.left + rect[0] + panes::PAD_X,
        insets.top + rect[1] + panes::PAD_Y,
    )
}

/// A pane at `rect` in the body (under its caption): its grid inside the padding, dimmed to
/// 85% with `dim` over it while captions are off and another pane has focus. A press focuses it.
fn pane_view(pane: &Pane, rect: Rect, dim: Option<Rgb>) -> El {
    let id = pane.id;
    let (w, h) = (f32::from(pane.cols) * cell_w(), pane.rows.len() as f32 * cell_h());
    let screen = grid(pane.cols, cell_w(), cell_h(), pane.visible_rows())
        .key(format!("grid-{id}"))
        .size(w, h)
        .cursor(if pane.hovered().is_some() {
            Cursor::Pointer
        } else {
            Cursor::Default
        })
        .on_drag(move |s: &mut State, d: &mut Drag, _: &mut Tx| {
            let tab = &mut s.tabs[s.active];
            if d.phase == Phase::Down {
                tab.layout.focus = id;
            }
            if let Some(pane) = tab.pane_mut(id) {
                on_drag(pane, d);
            }
        })
        .on_pointer_move_local(move |s: &mut State, p, tx: &mut Tx| {
            let Some(pane) = s.tabs[s.active].pane_mut(id) else {
                return;
            };
            let pointer = tx.mods().cmd.then(|| cell_at(pane, p.x, p.y));
            if pointer != pane.pointer {
                pane.pointer = pointer;
            } else {
                tx.live_only();
            }
        })
        .on_hover_change(move |s: &mut State, inside, _: &mut Tx| {
            if !inside && let Some(pane) = s.tabs[s.active].pane_mut(id) {
                pane.pointer = None;
            }
        })
        .on_wheel(move |s: &mut State, ev: WheelEvent, _: &mut Tx| {
            s.tabs[s.active]
                .pane_mut(id)
                .is_some_and(|p| p.wheel(ev.dy, ev.x, ev.y))
        });
    let el = rune::el()
        .key(format!("pane-{id}"))
        .absolute(rect[0], rect[1])
        .size(rect[2], rect[3])
        .px(panes::PAD_X)
        .py(panes::PAD_Y)
        .clip_rounded(0.0)
        .child(screen)
        .children(gutter::view(pane));
    match dim {
        Some(surface) => el.child(
            rune::el()
                .key(format!("dim-{id}"))
                .absolute(0.0, 0.0)
                .size(rect[2], rect[3])
                .fill(color(surface).alpha(0.15)),
        ),
        None => el,
    }
}

/// Half the width of the band around a divider that a drag grabs.
const GRAB: f32 = 3.0;

/// The line between two panes, and the wider band over it that a drag moves.
fn divider(d: panes::Divider) -> [El; 2] {
    let name: String = d.path.iter().map(|&b| if b { '1' } else { '0' }).collect();
    let [x, y, w, h] = d.rect;
    let line = rune::el()
        .key(format!("divider-{name}"))
        .absolute(x, y)
        .size(w, h)
        .fill(color(p().line2));
    let (band, cursor) = match d.split {
        Split::Right => ([x - GRAB, y, w + 2.0 * GRAB, h], Cursor::ResizeColumn),
        Split::Down => ([x, y - GRAB, w, h + 2.0 * GRAB], Cursor::ResizeRow),
    };
    let (path, room, split) = (d.path, d.room.max(1.0), d.split);
    let grab = rune::el()
        .key(format!("divider-grab-{name}"))
        .absolute(band[0], band[1])
        .size(band[2], band[3])
        .cursor(cursor)
        .on_drag(move |s: &mut State, g: &mut Drag, _: &mut Tx| {
            let layout = &mut s.tabs[s.active].layout;
            if g.phase == Phase::Down {
                g.data = layout.ratio(&path).unwrap_or(0.5);
            }
            let travel = match split {
                Split::Right => g.dx,
                Split::Down => g.dy,
            };
            layout.set_ratio(&path, g.data + travel / room);
        });
    [line, grab]
}

/// A thin thumb along a pane's right edge showing where its screen is in the scrollback, while
/// it is scrolled back; `origin` is where the pane's grid sits in the window.
fn scrollbar(pane: &Pane, origin: (f32, f32)) -> Option<El> {
    let v = pane.viewport;
    if v.at_bottom() || v.total == 0 {
        return None;
    }
    let h = pane.rows.len() as f32 * cell_h();
    let len = (h * v.len as f32 / v.total as f32).max(12.0);
    let y = (h - len) * v.offset as f32 / (v.total - v.len).max(1) as f32;
    let x = origin.0 + f32::from(pane.cols) * cell_w() + panes::PAD_X - 4.0;
    Some(
        rune::el()
            .key(format!("scrollbar-{}", pane.id))
            .anchored_rect([x, origin.1 + y, 0.0, 0.0], Side::Right, Align::Start, 0.0)
            .size(3.0, len)
            .radius(1.5)
            .fill(color(p().fg).alpha(0.35)),
    )
}

/// The app's name, as the window and the menu bar show it.
const APP_NAME: &str = "Lena";

fn main() {
    let mut args = std::env::args().skip(1);
    if args.next().as_deref() == Some(mux::SUBCOMMAND) {
        let path = args.next().map_or_else(mux::socket_path, PathBuf::from);
        mux::server::main(path);
        return;
    }
    if std::env::args().any(|a| a == "--bench") {
        bench::run();
        return;
    }
    bundle::adopt_login_env();
    let spec = AppSpec {
        fonts: bundle::fonts(FONTS),
        families: (theme::FAMILY, theme::Font::JetBrainsMono.families()),
        scenes: SCENES,
        setup: Some(setup),
        poll: Some(poll),
        on_key: Some(on_key),
        ..AppSpec::new(APP_NAME, SIZE, init, view)
    };
    App::new(spec)
        .titlebar(chrome::titlebar())
        .transparent(true)
        .on_ime(on_ime)
        .on_close(on_close)
        .settle_ready(Duration::from_secs(5), |s: &State| {
            s.tabs[s.active]
                .panes
                .iter()
                .all(|p| p.term.as_ref().is_none_or(|t| t.is_quiet(QUIET)))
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

    /// A git scene at the size `cargo xtask snapshot` draws it.
    fn git_frame(scene: &str) -> Runtime<State> {
        let mut state = init();
        git_scene(&mut state, scene);
        let env = Env {
            system_dark: true,
            scale: 2.0,
        };
        let mut rt = Runtime::new(state, view, (1600.0, 900.0), env);
        rt.frame(0.0);
        rt
    }

    fn rect(rt: &Runtime<State>, key: &str) -> [f32; 4] {
        rt.presented(key).unwrap_or_else(|| panic!("{key} is presented")).0
    }

    #[test]
    fn every_settings_section_fits_inside_the_dialog() {
        for section in chrome::settings::Section::ALL {
            let mut state = init();
            state.open_settings();
            state.section = section;
            let rt = frame_with(state);
            let [x, ..] = rect(&rt, "settings-nav");
            let w = chrome::settings::W;
            let [cx, _, cw, _] = rect(&rt, "settings-content");
            assert!(cx + cw <= x + w + 0.5, "{section:?}: content runs past the dialog");
            for key in ["ssh-tint", "show-ip", "shell-integration", "status-bar", "ligatures"] {
                if let Some(([rx, _, rw, _], _)) = rt.presented(key) {
                    assert!(rx + rw <= x + w - 8.0, "{section:?}: {key} is clipped");
                }
            }
        }
    }

    #[test]
    fn a_notice_shows_until_it_expires() {
        let mut state = init();
        state.notice = Some(("⌘D was Split right".into(), std::time::Instant::now()));
        assert!(frame_with(state).presented("notice").is_some());
        assert!(frame(|_| {}).presented("notice").is_none());
    }

    #[test]
    fn the_grid_fits_between_the_bars() {
        let rt = frame(|_| {});
        let grid = rect(&rt, "grid-0");
        let (cols, rows) = grid_size(SIZE, true);
        assert!((grid[2] - f32::from(cols) * cell_w()).abs() < 0.01);
        assert_eq!(grid[3], f32::from(rows) * cell_h());
        assert!(rt.presented("titlebar").is_none(), "no title bar");
        assert!(grid[1] < chrome::TOP, "the terminal starts at the top");
        assert!(grid[0] >= rect(&rt, "sidebar")[2]);
        assert!(grid[1] + grid[3] <= rect(&rt, "statusbar")[1]);
    }

    /// Where macOS draws the zoom button for the app's titlebar.
    fn zoom_button() -> [f32; 4] {
        window_buttons()[2]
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
    fn many_top_tabs_keep_a_min_width_and_the_active_one_in_view() {
        let rt = frame(tabs_overflow_scene);
        let order = rt.state.order();
        let shown: Vec<usize> = order
            .iter()
            .copied()
            .filter(|i| rt.presented(&format!("tab-{i}")).is_some())
            .collect();
        assert!(shown.len() < order.len(), "some tabs go to the overflow list");
        assert!(shown.contains(&rt.state.active), "the active tab stays in view");
        for i in &shown {
            assert!(rect(&rt, &format!("tab-{i}"))[2] >= chrome::tabbar::TAB_MIN - 0.5);
        }
        let last = rect(&rt, &format!("tab-{}", shown.last().unwrap()));
        let overflow = rect(&rt, "tab-overflow");
        assert!(overflow[0] >= last[0] + last[2], "the overflow button follows the tabs");
        assert!(rect(&rt, "new-tab")[0] >= overflow[0] + overflow[2]);
        assert!(rect(&rt, "settings")[0] + rect(&rt, "settings")[2] <= SIZE.0);
        let zoom = zoom_button();
        let first = rect(&rt, &format!("tab-{}", shown[0]));
        assert!(first[0] >= zoom[0] + zoom[2] + 4.0);
    }

    #[test]
    fn only_the_active_top_tab_keeps_room_for_its_close_button() {
        let rt = frame(tabs_overflow_scene);
        let active = rt.state.active;
        let other = rt
            .state
            .order()
            .into_iter()
            .filter(|&i| i != active && rt.presented(&format!("tab-{i}")).is_some())
            // The longest title, which runs to the end of its tab.
            .max_by_key(|&i| chrome::label(&rt.state.tabs[i]).len())
            .unwrap();
        for i in [active, other] {
            let tab = rect(&rt, &format!("tab-{i}"));
            let close = rect(&rt, &format!("close-{i}"));
            assert!(close[0] + close[2] <= tab[0] + tab[2] + 0.5, "tab {i}: inside its tab");
            assert!(close[0] >= tab[0], "tab {i}");
        }
        let title = |i: usize| {
            rt.elements()
                .into_iter()
                .find(|e| e.path.contains(&format!("tab-{i}")) && e.text.is_some())
                .map(|e| e.visible)
                .unwrap()
        };
        let tab = rect(&rt, &format!("tab-{other}"));
        assert!(
            // An elided title ends on a whole glyph, a few points short of where it may.
            title(other)[0] + title(other)[2] > rect(&rt, &format!("close-{other}"))[0] - 4.0,
            "an inactive title runs under its hidden close button"
        );
        assert!(title(other)[0] + title(other)[2] <= tab[0] + tab[2]);
    }

    #[test]
    fn the_overflow_list_opens_and_picks_a_tab() {
        let mut rt = frame(tabs_overflow_scene);
        let [x, y, w, h] = rect(&rt, "tab-overflow");
        rt.pointer_down(x + w / 2.0, y + h / 2.0);
        rt.pointer_up(x + w / 2.0, y + h / 2.0);
        rt.frame(0.1);
        rt.resolve_popup(Some("0")).expect("the list is open");
        rt.frame(0.2);
        assert_eq!(rt.state.active, 0);
        assert!(rt.presented("tab-0").is_some(), "the picked tab scrolls into view");
    }

    #[test]
    fn a_hidden_close_button_takes_no_press() {
        let mut rt = frame(|s| {
            chrome_scene(s);
            s.sidebar = false;
        });
        let tabs = rt.state.tabs.len();
        let other = rt.state.order().into_iter().find(|&i| i != rt.state.active).unwrap();
        let tab = rect(&rt, &format!("tab-{other}"));
        let (x, y) = (tab[0] + tab[2] - 13.0, tab[1] + tab[3] / 2.0);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.016);
        assert_eq!(
            rt.state.tabs.len(),
            tabs,
            "a press where the hidden button sits keeps the tab"
        );
        assert_eq!(rt.state.active, other, "and picks it");
        let next = rt.state.order().into_iter().find(|&i| i != rt.state.active).unwrap();
        let tab = rect(&rt, &format!("tab-{next}"));
        let (x, y) = (tab[0] + tab[2] - 13.0, tab[1] + tab[3] / 2.0);
        rt.pointer_move(x, y);
        rt.frame(0.1);
        rt.pointer_move(x, y + 0.5);
        rt.frame(0.3);
        rt.frame(0.4);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.45);
        assert_eq!(rt.state.tabs.len(), tabs - 1, "once shown, it closes the tab");
    }

    #[test]
    fn a_crowded_top_tab_shows_its_title_once_in_the_preview_card() {
        let mut rt = frame(tabs_overflow_scene);
        let tab = rect(&rt, &format!("tab-{}", rt.state.active));
        let (x, y) = (tab[0] + 30.0, tab[1] + tab[3] / 2.0);
        rt.pointer_move(x, y);
        rt.frame(0.1);
        for k in 1..30 {
            rt.pointer_move(x, y + (k % 2) as f32 * 0.5);
            rt.frame(0.1 + f64::from(k) * 0.1);
        }
        assert!(rt.presented("hover-card-title").is_some(), "the card shows the title");
        assert_eq!(
            rt.help_tooltip().map(|(tip, _)| tip.to_string()),
            None,
            "no tooltip repeats it"
        );
    }

    #[test]
    fn the_top_tabs_fit_the_room_they_have() {
        use chrome::tabbar::{TAB_MIN, fit};
        assert_eq!(fit(3, 1, 1000.0), (0, 3, None), "all fit at their own width");
        let (first, shown, width) = fit(20, 0, 800.0);
        assert_eq!(first, 0);
        assert!(shown > 1 && shown < 20);
        assert!(width.unwrap() >= TAB_MIN);
        let (first, shown, _) = fit(20, 15, 800.0);
        assert!(first <= 15 && 15 < first + shown, "the active tab is shown");
        let (first, shown, _) = fit(20, 19, 800.0);
        assert_eq!(first + shown, 20, "the run ends at the last tab");
        assert_eq!(fit(5, 3, 10.0).1, 1, "at least the active tab");
    }

    #[test]
    fn the_sidebar_keeps_clear_of_the_window_buttons() {
        let rt = frame(chrome_scene);
        let zoom = zoom_button();
        assert!(rect(&rt, "group-0")[1] >= zoom[1] + zoom[3] + 4.0);
        assert!(rect(&rt, "toggle-sidebar")[0] >= zoom[0] + zoom[2] + 4.0);
        assert!(rect(&rt, "tab-1")[1] > rect(&rt, "tab-0")[1]);
        assert!(rect(&rt, "tab-0")[0] < chrome::SIDEBAR_W);
        assert!(rt.presented("tabbar").is_none());
    }

    /// Where macOS draws the three window buttons.
    fn window_buttons() -> [[f32; 4]; 3] {
        let (x, y) = chrome::titlebar().traffic_lights_origin().unwrap();
        let chrome = rune::Chrome {
            full_size_content: true,
            traffic_lights: Some((x, y)),
            drag_regions: true,
        };
        chrome.traffic_light_rects().unwrap()
    }

    /// Nothing visible in any scene (text, icons, controls) comes within 4 pt of the window
    /// buttons.
    #[test]
    fn no_scene_draws_near_the_window_buttons() {
        let lights = window_buttons();
        let zone = [
            lights.iter().map(|r| r[0]).fold(f32::INFINITY, f32::min) - 4.0,
            lights.iter().map(|r| r[1]).fold(f32::INFINITY, f32::min) - 4.0,
            lights.iter().map(|r| r[0] + r[2]).fold(f32::NEG_INFINITY, f32::max) + 4.0,
            lights.iter().map(|r| r[1] + r[3]).fold(f32::NEG_INFINITY, f32::max) + 4.0,
        ];
        for (name, scene) in SCENES {
            let rt = frame(*scene);
            let near: Vec<String> = rt
                .elements()
                .into_iter()
                .filter(|e| {
                    let v = e.visible;
                    let drawn = e.text.is_some() || matches!(e.role, "icon" | "button" | "textbox");
                    drawn
                        && e.opacity > 0.01
                        && v[2] > 0.0
                        && v[3] > 0.0
                        && v[0] < zone[2]
                        && v[0] + v[2] > zone[0]
                        && v[1] < zone[3]
                        && v[1] + v[3] > zone[1]
                })
                .map(|e| e.path)
                .collect();
            assert!(near.is_empty(), "{name}: {near:?} near the window buttons");
        }
    }

    #[test]
    fn the_help_overlay_toggles_and_filters() {
        let mut s = init();
        chrome_scene(&mut s);
        assert_eq!(s.run(Action::Help), Outcome::Done);
        let rt = frame_with(s);
        assert!(rt.presented("help").is_some());
        assert!(rt.presented("help-group-tabs").is_some());
        assert!(rt.presented("help-check-updates").is_some());
        let mut s = rt.state;
        s.help.as_mut().unwrap().query = "check for updates".into();
        let rt = frame_with(s);
        assert!(
            rt.presented("help-group-no-shortcut-check-for-updates").is_some(),
            "a palette-only action says it has no shortcut"
        );
        let mut s = rt.state;
        s.help.as_mut().unwrap().query = "split".into();
        let rt = frame_with(s);
        assert!(rt.presented("help-group-tabs").is_none());
        assert!(rt.presented("help-group-panes").is_some());
        let mut s = rt.state;
        s.run(Action::Help);
        assert!(frame_with(s).presented("help").is_none());
    }

    #[test]
    fn only_one_modal_is_open_at_a_time() {
        let modals = |s: &State| (s.modal, s.help.is_some(), s.picker.is_some());
        let mut rt = frame(chrome_scene);
        rt.update(|s, tx| {
            s.run(Action::Help);
            assert_eq!(modals(s), (false, true, false));
            let comma = KeyEvent {
                key: Key::Command(','),
                mods: rune::Mods {
                    cmd: true,
                    ..rune::Mods::default()
                },
            };
            on_key(s, &comma, tx);
            assert_eq!(modals(s), (true, false, false), "⌘, closes help, then opens settings");
        });
        let mut s = rt.state;
        s.run(Action::Palette);
        assert_eq!(modals(&s), (false, false, true));
        s.run(Action::Settings);
        assert_eq!(modals(&s), (true, false, false));
        s.run(Action::Help);
        assert_eq!(modals(&s), (false, true, false));
        s.run(Action::Projects);
        assert_eq!(modals(&s), (false, false, true));
    }

    #[test]
    fn shortcuts_switch_open_and_wrap_tabs() {
        let mut s = init();
        chrome_scene(&mut s);
        s.tabs.truncate(3);
        assert_eq!(s.run(Action::ToggleSidebar), Outcome::Done);
        assert!(!s.sidebar);
        s.run(Action::LastTab);
        assert_eq!(s.active, 2);
        s.run(Action::NextTab);
        assert_eq!(s.active, 0);
        s.run(Action::PrevTab);
        assert_eq!(s.active, 2);
        s.run(Action::GoToTab(1));
        assert_eq!(s.active, 1);
        s.run(Action::GoToTab(7));
        assert_eq!(s.active, 2, "a tab past the last goes to the last");
        s.run(Action::GoToTab(1));
        s.run(Action::NewTab);
        assert_eq!((s.tabs.len(), s.active), (4, 2));
        s.run(Action::ClosePane);
        assert_eq!((s.tabs.len(), s.active), (3, 2));
        assert_eq!(s.run(Action::Copy), Outcome::Unhandled, "nothing selected to copy");
        assert_eq!(s.run(Action::ClosePane), Outcome::Done);
        assert_eq!(s.run(Action::ClosePane), Outcome::Done);
        assert_eq!((s.tabs.len(), s.active), (1, 0));
        assert_eq!(s.run(Action::ClosePane), Outcome::Quit);
    }

    /// The chrome scene with one more tab in the first repository, opened last: it shows third
    /// of that group, before the other groups.
    fn interleaved(s: &mut State) {
        chrome_scene(s);
        let mut tab = Tab::new(Vec::new(), None, grid_size(SIZE, true));
        tab.place = s.tabs[1].place.clone();
        s.tabs.push(tab);
        s.groups.sync(&mut s.tabs);
    }

    #[test]
    fn the_status_bar_leaves_the_addresses_to_the_open_context_panel() {
        let full = |panel: bool| {
            frame_with({
                let mut s = init();
                chrome_scene(&mut s);
                s.settings.layout = settings::Layout::Full;
                s.settings.context_panel = panel;
                // Room for both addresses in the bar's narrow window.
                for item in [settings::Item::Branch, settings::Item::Docker, settings::Item::Memory] {
                    s.settings.status_items.set(item, false);
                }
                s
            })
        };
        let open = full(true);
        assert!(open.presented("context-ip-local").is_some());
        assert!(open.presented("tailscale-ip").is_none(), "not twice");
        let closed = full(false);
        assert!(closed.presented("tailscale-ip").is_some(), "back in the bar");
        assert!(
            closed.presented("local-ip").is_some(),
            "both addresses, each its own part"
        );
    }

    #[test]
    fn the_context_panel_scrolls_in_a_short_window() {
        // Room for the sidebar's tabs, not for every section of the panel.
        const H: f32 = 390.0;
        let mut s = init();
        context_scene(&mut s);
        let env = Env {
            system_dark: true,
            scale: 2.0,
        };
        let mut rt = Runtime::new(s, view, (960.0, H), env);
        rt.frame(0.0);
        let body = rect(&rt, "context-body");
        assert!(body[1] + body[3] <= H - chrome::BOTTOM + 0.5, "{body:?}");
        let bar = rect(&rt, "statusbar");
        assert!(bar[1] + bar[3] <= H + 0.5, "the status bar stays in the window");
        let last = rect(&rt, "context-ip-tailscale");
        assert!(
            last[1] + last[3] > body[1] + body[3],
            "the last section is scrolled out of view"
        );
    }

    #[test]
    fn tab_shortcuts_follow_the_shown_order() {
        let mut s = init();
        interleaved(&mut s);
        assert_eq!(s.order(), [0, 1, 2, 6, 3, 4, 5]);
        s.run(Action::GoToTab(3));
        assert_eq!(s.active, 6);
        s.run(Action::NextTab);
        assert_eq!(s.active, 3);
        s.run(Action::PrevTab);
        s.run(Action::PrevTab);
        assert_eq!(s.active, 2);
        s.run(Action::LastTab);
        assert_eq!(s.active, 5);
        s.run(Action::NextTab);
        assert_eq!(s.active, 0);
        s.settings.group_tabs = false;
        s.run(Action::GoToTab(3));
        assert_eq!(s.active, 3);
    }

    #[test]
    fn the_top_tabs_show_the_sidebar_order() {
        let open = frame(interleaved);
        let closed = frame(|s| {
            interleaved(s);
            s.sidebar = false;
        });
        let order = open.state.order();
        for pair in order.windows(2) {
            let (a, b) = (format!("tab-{}", pair[0]), format!("tab-{}", pair[1]));
            assert!(rect(&open, &a)[1] < rect(&open, &b)[1], "{a} above {b}");
            assert!(rect(&closed, &a)[0] < rect(&closed, &b)[0], "{a} left of {b}");
        }
    }

    #[test]
    fn resting_on_a_tab_opens_its_preview_card_beside_the_sidebar() {
        let mut rt = frame(chrome_scene);
        let row = rect(&rt, "tab-2");
        let (x, y) = (row[0] + row[2] / 2.0, row[1] + row[3] / 2.0);
        rt.pointer_move(x, y);
        rt.frame(0.1);
        assert!(rt.presented("hover-card").is_none(), "not before the delay");
        rt.pointer_move(x + 1.0, y);
        rt.frame(0.2);
        rt.frame(0.45);
        rt.frame(0.5);
        let card = rect(&rt, "hover-card");
        assert!(card[0] >= chrome::SIDEBAR_W, "beside the sidebar at {card:?}");
        assert_eq!(rt.state.hovered, Some(2));
        rt.pointer_move(chrome::SIDEBAR_W + 300.0, 500.0);
        rt.frame(0.6);
        rt.frame(0.7);
        assert!(rt.presented("hover-card").is_none(), "closed on leave");
    }

    #[test]
    fn the_preview_card_sits_under_a_top_tab() {
        let rt = frame(|s| {
            hover_scene(s);
            s.sidebar = false;
        });
        let (card, tab) = (rect(&rt, "hover-card"), rect(&rt, "tab-2"));
        assert!(card[1] >= tab[1] + tab[3], "under the tab at {card:?}");
        assert!(rt.presented("hover-card-waiting").is_some());
    }

    #[test]
    fn the_context_panel_sits_right_of_the_grid_and_toggles() {
        let mut rt = frame(context_scene);
        let (panel, grid, status) = (rect(&rt, "context"), rect(&rt, "grid-0"), rect(&rt, "statusbar"));
        assert_eq!(panel[0] + panel[2], SIZE.0, "flush with the right edge");
        assert_eq!(panel[2], chrome::context::CONTEXT_W);
        assert!(grid[0] < panel[0]);
        let (cols, _) = rt.state.tabs[2].focused().requested.get();
        assert_eq!(
            cols,
            panes::cells(area_with(SIZE, true, true, true)).0,
            "the grid asks for the room left of the panel"
        );
        assert!(
            grid_origin(
                chrome::Insets::new(true, true, false),
                [0.0, theme::CAPTION_H, 0.0, 0.0]
            )
            .0 + f32::from(cols) * cell_w()
                <= panel[0],
            "the grid ends before the panel"
        );
        assert!(panel[1] + panel[3] <= status[1], "the panel ends above the status bar");
        assert!(rt.presented("context-needs-you").is_some(), "the waiting agent on top");
        assert!(rt.presented("context-allow").is_some());
        rt.update(|s, _| assert_eq!(s.run(Action::ContextPanel), Outcome::Done));
        rt.frame(0.1);
        rt.frame(0.2);
        assert!(rt.presented("context").is_none());
        assert_eq!(
            rt.state.tabs[2].focused().requested.get(),
            panes::cells(area_with(SIZE, true, true, false)),
            "the terminal takes the room back"
        );
        rt.update(|s, _| s.set_layout(settings::Layout::Balanced));
        assert!(!rt.state.settings.context_panel);
        rt.update(|s, _| s.set_layout(settings::Layout::Full));
        assert!(rt.state.settings.context_panel);
    }

    #[test]
    fn terminal_only_leaves_only_the_terminal_and_restores_the_chrome() {
        let mut rt = frame(chrome_scene);
        rt.update(|s, _| assert_eq!(s.run(Action::FocusMode), Outcome::Done));
        rt.frame(0.1);
        rt.frame(0.2);
        assert!(rt.state.focus);
        for gone in ["sidebar", "tabbar", "statusbar", "caption-0", "window-buttons-plate"] {
            assert!(rt.presented(gone).is_none(), "{gone} hides in Terminal only");
        }
        let grid = rect(&rt, "grid-0");
        assert_eq!(
            [grid[0], grid[1]],
            [chrome::PAD_X, chrome::PAD_Y],
            "the terminal at the top"
        );
        assert!(
            !chrome::titlebar_for(&rt.state).has_controls(),
            "the window buttons wait"
        );
        assert!(rt.presented("window-drag-strip").is_some(), "the window still moves");
        rt.update(|s, _| s.lights = true);
        rt.frame(0.3);
        assert!(rt.presented("window-buttons-plate").is_some());
        assert!(chrome::titlebar_for(&rt.state).has_controls());
        assert_eq!(
            rt.state.tabs[0].focused().requested.get(),
            panes::cells(body_area(SIZE, chrome::Insets::NONE)),
            "the terminal takes the room"
        );
        rt.update(|s, _| {
            s.run(Action::FocusMode);
        });
        rt.frame(0.3);
        rt.frame(0.4);
        assert!(!rt.state.focus && rt.state.sidebar);
        rect(&rt, "sidebar");
        rect(&rt, "statusbar");
    }

    #[test]
    fn the_settings_open_from_the_gear_apply_live_and_close_on_escape() {
        let mut rt = frame(chrome_scene);
        rt.click("settings");
        rt.frame(0.1);
        assert!(rt.state.modal);
        rect(&rt, "settings");
        rt.click("preset-minimal");
        rt.frame(0.2);
        assert!(
            !rt.state.sidebar && rt.state.settings.status_bar,
            "Minimal keeps a short bar"
        );
        rt.click("settings-nav-appearance");
        rt.frame(0.3);
        rt.click("font-size-up");
        rt.frame(0.4);
        assert_eq!(rt.state.settings.font_size, theme::DEFAULT_SIZE + 1.0);
        rt.key(KeyEvent {
            key: Key::Escape,
            mods: rune::Mods::default(),
        });
        rt.frame(0.5);
        assert!(!rt.state.modal);
    }

    #[test]
    fn font_size_shortcuts_step_and_reset_within_range() {
        let mut s = init();
        s.set_font_size(theme::MAX_SIZE);
        s.step_font_size(1.0);
        assert_eq!(s.settings.font_size, theme::MAX_SIZE);
        s.set_font_size(1.0);
        assert_eq!(s.settings.font_size, theme::MIN_SIZE);
        s.step_opacity(-1.0);
        assert_eq!(s.settings.opacity, 0.5);
    }

    #[test]
    fn the_palette_toggles_and_runs_what_is_picked() {
        let mut s = init();
        s.run(Action::Palette);
        assert_eq!(s.picker.as_ref().map(|p| p.kind), Some(picker::Kind::Palette));
        s.run(Action::Projects);
        assert_eq!(s.picker.as_ref().map(|p| p.kind), Some(picker::Kind::Projects));
        s.run(Action::Projects);
        assert!(s.picker.is_none(), "the same shortcut closes it");

        s.run(Action::Palette);
        let mut rt = frame_with(s);
        rt.frame(0.016);
        assert!(rt.presented("picker").is_some());
        assert!(rt.presented("picker-item-0").is_some());
        rt.pointer_down(20.0, 300.0);
        rt.frame(0.032);
        rt.pointer_up(20.0, 300.0);
        rt.frame(0.048);
        assert!(rt.state.picker.is_none(), "a press outside closes it");
    }

    #[test]
    fn the_ssh_tint_follows_the_setting() {
        let mut s = init();
        ssh_scene(&mut s);
        assert_eq!(s.surface(), p().ssh_tint);
        s.settings.ssh_tint = settings::Tint::Off;
        assert_eq!(s.surface(), p().bg);
        s.active = 0;
        s.settings.ssh_tint = settings::Tint::Color([1, 2, 3]);
        assert_eq!(s.surface(), p().bg);
    }

    /// The window point at the middle of a cell.
    fn at(col: f32, row: f32) -> (f32, f32) {
        (
            grid_origin(
                chrome::Insets::new(true, true, false),
                [0.0, theme::CAPTION_H, 0.0, 0.0],
            )
            .0 + (col + 0.5) * cell_w(),
            grid_origin(
                chrome::Insets::new(true, true, false),
                [0.0, theme::CAPTION_H, 0.0, 0.0],
            )
            .1 + (row + 0.5) * cell_h(),
        )
    }

    #[test]
    fn the_grid_starts_at_its_origin() {
        let rt = frame(|_| {});
        let grid = rect(&rt, "grid-0");
        assert_eq!(
            (grid[0], grid[1]),
            grid_origin(
                chrome::Insets::new(true, true, false),
                [0.0, theme::CAPTION_H, 0.0, 0.0]
            )
        );
    }

    #[test]
    fn dragging_over_the_grid_selects_and_a_click_clears() {
        let mut rt = frame(|s| {
            let pane = s.tabs[0].focused_mut();
            pane.lines = vec![vec!['x'; usize::from(pane.cols)]; pane.rows.len()];
        });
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
    fn a_selection_of_blank_cells_is_dropped_on_release() {
        let lines = vec!["ab  ".chars().collect::<Vec<_>>(), vec![' '; 4]];
        let mut sel = Selection::new((2, 1), Unit::Cell);
        sel.head = (3, 1);
        assert!(blank(&sel, &lines), "a stray square over empty screen");
        let mut sel = Selection::new((0, 0), Unit::Cell);
        sel.head = (1, 0);
        assert!(!blank(&sel, &lines));
    }

    #[test]
    fn shift_keeps_a_press_for_local_selection_while_the_app_reports_the_mouse() {
        assert!(reports_to_app(false, true));
        assert!(!reports_to_app(true, true), "Shift bypasses mouse reports");
        assert!(!reports_to_app(false, false));
    }

    #[test]
    fn the_input_method_caret_sits_on_the_cursor_cell() {
        let mut state = init();
        state.tabs[0].cursor = (3, 2);
        let mut rt = frame_with(state);
        rt.frame(0.016);
        let caret = rect(&rt, "ime-caret");
        let (x, y) = at(3.0, 2.0);
        assert!((caret[0] - (x - 0.5 * cell_w())).abs() < 0.01, "caret at {caret:?}");
        assert!((caret[1] - (y - 0.5 * cell_h())).abs() < 0.01, "caret at {caret:?}");
    }

    #[test]
    fn panes_split_the_body_and_a_click_focuses_a_dimmed_pane() {
        let mut rt = frame(split_scene);
        rt.frame(0.016);
        let (left, top, bottom) = (rect(&rt, "pane-0"), rect(&rt, "pane-1"), rect(&rt, "pane-2"));
        let cap = theme::CAPTION_H;
        assert_eq!(left[0] + left[2] + panes::DIVIDER, top[0]);
        assert_eq!(top[1] + top[3] + panes::DIVIDER + cap, bottom[1]);
        assert_eq!(rect(&rt, "caption-1")[1] + cap, top[1], "each pane under its caption");
        assert!(rt.presented("dim-0").is_none(), "captions mark focus, nothing dims");
        let outer = [top[0], top[1] - cap, top[2], top[3] + cap];
        assert_eq!(rt.state.tabs[0].focused().requested.get(), panes::cells(outer));
        rt.update(|s, _| s.settings.pane_captions = false);
        rt.frame(0.03);
        rt.frame(1.0);
        assert!(rt.presented("caption-1").is_none());
        assert!(rt.presented("dim-0").is_some() && rt.presented("dim-1").is_none());

        let g = rect(&rt, "grid-2");
        rt.pointer_down(g[0] + 4.0, g[1] + 4.0);
        rt.frame(1.032);
        rt.pointer_up(g[0] + 4.0, g[1] + 4.0);
        rt.frame(1.048);
        assert_eq!(rt.state.tabs[0].layout.focus, 2, "a click through the dimming focuses");
    }

    #[test]
    fn dragging_a_divider_resizes_the_split() {
        let mut rt = frame(split_scene);
        rt.frame(0.016);
        let line = rect(&rt, "divider-");
        let (x, y) = (line[0], line[1] + 100.0);
        rt.pointer_down(x, y);
        rt.frame(0.032);
        for (i, dx) in [20.0, 60.0, 96.0].into_iter().enumerate() {
            rt.pointer_move(x - dx, y);
            rt.frame(0.048 + 0.016 * i as f64);
        }
        rt.pointer_up(x - 96.0, y);
        rt.frame(0.2);
        rt.frame(0.216);
        let moved = rect(&rt, "divider-");
        assert!((moved[0] - (line[0] - 96.0)).abs() < 1.0, "divider at {moved:?}");
    }

    #[test]
    fn closing_panes_then_the_tab() {
        let mut s = init();
        s.tabs[0].split(Split::Right, None);
        s.tabs[0].split(Split::Down, None);
        assert_eq!(s.run(Action::ClosePane), Outcome::Done);
        assert_eq!((s.tabs[0].panes(), s.tabs[0].layout.focus), (2, 1));
        s.run(Action::ClosePane);
        s.run(Action::ClosePane);
        assert_eq!(
            s.run(Action::ClosePane),
            Outcome::Quit,
            "the last pane closes the last tab"
        );
    }

    #[test]
    fn the_git_view_draws_natively_and_a_click_picks_a_file() {
        let mut rt = git_frame("git-a");
        assert!(
            rt.state.tabs[rt.state.active].focused().term.is_none(),
            "no terminal behind it"
        );
        for key in [
            "git-switch",
            "git-pr",
            "git-title-staged",
            "git-diff-head",
            "git-commit-button",
            "git-keys",
        ] {
            assert!(rt.presented(key).is_some(), "{key}");
        }
        let [x, y, w, h] = rect(&rt, "git-file-0");
        rt.pointer_down(x + w / 2.0, y + h / 2.0);
        rt.pointer_up(x + w / 2.0, y + h / 2.0);
        rt.frame(0.1);
        let git = rt.state.tabs[rt.state.active].focused().git.as_ref().unwrap();
        assert_eq!((git.sel, git.focus), (0, gitview::Focus::Files));
    }

    #[test]
    fn the_git_view_header_lives_in_the_caption() {
        let rt = git_frame("git-a");
        let id = rt.state.tabs[rt.state.active].layout.focus;
        let caption = rect(&rt, &format!("caption-{id}"));
        for key in [
            format!("caption-branch-{id}"),
            "git-pr".into(),
            format!("git-layout-{id}"),
        ] {
            let [_, y, _, h] = rect(&rt, &key);
            assert!(
                y >= caption[1] && y + h <= caption[1] + caption[3] + 0.5,
                "{key} is in the caption"
            );
        }
        assert!(rt.presented("git-header").is_none(), "no second header row");
    }

    #[test]
    fn git_view_buttons_share_a_height_and_center_their_labels() {
        use chrome::controls::CONTROL_H;
        let groups: [(&str, &[&str]); 4] = [
            ("git-a", &["git-commit-button", "git-pull", "git-push"]),
            ("git-prs", &["git-pr-checkout", "git-pr-open", "git-pr-merge"]),
            ("git-nogit", &["git-run", "git-check-again", "git-copy-0"]),
            ("git-norepo", &["git-run", "git-clone", "git-check-again"]),
        ];
        for (scene, keys) in groups {
            let rt = git_frame(scene);
            for key in keys {
                let [x, y, w, h] = rect(&rt, key);
                assert!((h - CONTROL_H).abs() < 0.5, "{scene}: {key} is {h} high");
                let [lx, ly, lw, lh] = rect(&rt, &format!("{key}-label"));
                assert!(
                    ((ly + lh / 2.0) - (y + h / 2.0)).abs() < 1.0,
                    "{scene}: {key}'s label is centered across"
                );
                assert!(lx >= x && lx + lw <= x + w, "{scene}: {key}'s label fits");
            }
            let row_y = rect(&rt, keys[0])[1];
            if scene != "git-a" {
                for key in keys {
                    assert!(
                        (rect(&rt, key)[1] - row_y).abs() < 0.5 || key.starts_with("git-copy"),
                        "{scene}: {key} on the row"
                    );
                }
            }
            let [.., sh] = rect(&rt, "git-keys");
            assert!((sh - gitview::KEY_ROW).abs() < 0.5);
        }
        let rt = git_frame("git-a");
        assert!((rect(&rt, "git-switch")[3] - CONTROL_H).abs() < 0.5);
        assert!((rect(&rt, "git-mode")[3] - CONTROL_H).abs() < 0.5);
        let [_, py, _, ph] = rect(&rt, "git-pull");
        let [_, qy, _, qh] = rect(&rt, "git-push");
        assert_eq!((py, ph), (qy, qh), "Pull and Push line up");
    }

    #[test]
    fn every_git_scene_draws_its_parts() {
        for (scene, keys) in [
            ("git-a-split", &["git-pair-0", "git-mode-split"][..]),
            ("git-b", &["git-stream", "git-commit-field", "git-switch"]),
            ("git-prs", &["git-prs", "git-pr-detail", "git-pr-blocked"]),
            ("git-clean", &["git-clean", "git-commit-panel", "git-commit-file-0"]),
            ("git-norepo", &["git-missing", "git-command-0"]),
            ("git-nogit", &["git-missing", "git-command-1"]),
            ("git-nogh", &["git-missing", "git-command-1", "git-switch"]),
        ] {
            let rt = git_frame(scene);
            for key in keys {
                assert!(rt.presented(key).is_some(), "{scene}: {key}");
            }
        }
        // Too narrow for two columns: unified, and it says why.
        let mut state = init();
        git_scene(&mut state, "git-a-split");
        let rt = frame_with(state);
        assert!(rt.presented("git-pair-0").is_none());
        assert!(rt.presented("git-row-0").is_some() || rt.presented("git-row-1").is_some());
    }

    #[test]
    fn cmd_shift_l_opens_the_git_view_and_lazygit_stays_in_the_palette() {
        assert_eq!(
            actions::ACTIONS
                .iter()
                .find(|e| e.action == Action::Tool(Tool::GitView))
                .and_then(|e| e.chord)
                .map(|c| c.label()),
            Some("⇧⌘L".into())
        );
        let mut s = init();
        s.run(Action::Tool(Tool::GitView));
        assert_eq!(s.tabs[0].focused().kind, panes::PaneKind::Tool(Tool::GitView));
    }

    #[test]
    fn cmd_w_closes_the_focused_pane_whatever_it_runs() {
        let cmd_w = KeyEvent {
            key: Key::Command('w'),
            mods: rune::Mods {
                cmd: true,
                ..rune::Mods::default()
            },
        };
        for tool in [Tool::GitView, Tool::System, Tool::Git, Tool::Docker, Tool::Btop] {
            let mut rt = frame(|_| {});
            rt.update(|s, tx| {
                s.run(Action::Tool(tool));
                let id = s.tabs[0].layout.focus;
                assert!(on_key(s, &cmd_w, tx), "{tool:?}");
                assert!(s.tabs[0].pane(id).is_none(), "{tool:?}");
                assert_eq!(s.tabs[0].panes(), 1, "{tool:?}");
            });
        }
    }

    #[test]
    fn a_press_on_the_git_view_header_focuses_it() {
        let mut state = init();
        state.run(Action::Tool(Tool::GitView));
        let id = state.tabs[0].layout.focus;
        state.tabs[0].focused_mut().git = Some(Box::new(gitview::sample()));
        state.tabs[0].layout.focus = 0;
        let mut rt = frame_with(state);
        let [x, y, w, h] = rect(&rt, "git-keys");
        rt.pointer_down(x + w / 2.0, y + h / 2.0);
        rt.pointer_up(x + w / 2.0, y + h / 2.0);
        rt.frame(0.1);
        assert_eq!(rt.state.tabs[0].layout.focus, id);
    }

    #[test]
    fn a_tool_panel_toggles() {
        let mut s = init();
        s.open_tool(Tool::Git, Split::Right);
        let tab = &s.tabs[0];
        assert_eq!((tab.panes(), tab.focused().kind), (2, panes::PaneKind::Tool(Tool::Git)));
        assert_eq!(tab.title(), "lazygit");
        s.open_tool(Tool::System, Split::Down);
        assert_eq!(s.tabs[0].panes(), 3);
        s.open_tool(Tool::Git, Split::Right);
        assert_eq!(s.tabs[0].panes(), 2);
        assert!(
            s.tabs[0]
                .panes
                .iter()
                .all(|p| p.kind != panes::PaneKind::Tool(Tool::Git))
        );
    }
}
