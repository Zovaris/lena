//! The window chrome's scenes: tabs, sidebar, status bar, hover card and context panel.

use std::path::PathBuf;

use super::{fixed, scripts::*, sh};
use crate::activity::{Activity, Agent};
use crate::probe::{self, Battery, Git, Place, System};
use crate::tab::{self, Tab};
use crate::{State, pr, settings};

/// Tabs in two repositories (one a linked worktree), a folder and on SSH, with fixed probe
/// readings and activity, the first one active.
pub fn chrome_scene(s: &mut State) {
    let git = |root: &str, branch: &str, changed, untracked, worktree: Option<&str>| {
        Some(Git {
            branch: branch.into(),
            dirty: changed + untracked > 0,
            changed,
            untracked,
            root: PathBuf::from(root),
            repo: "terminal".into(),
            worktree: worktree.map(Into::into),
            ahead_behind: None,
            pr: None,
        })
    };
    let place = |cwd: &str, command: Option<&str>, git: Option<Git>| Place {
        cwd: Some(PathBuf::from(cwd)),
        program: command.and_then(|c| c.split_whitespace().next()).map(Into::into),
        command: command.map(Into::into),
        process: None,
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
                process: None,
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
        ports: vec![
            ("postgres".into(), "5432".into()),
            ("redis".into(), "6379".into()),
            ("worker".into(), String::new()),
        ],
        date: crate::probe::short_date(
            &chrono::TimeZone::with_ymd_and_hms(&chrono::Local, 2026, 12, 16, 14, 32, 0).unwrap(),
        ),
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

/// The chrome's tabs and two more in the home folder, one of them active: Home gathers the
/// tabs outside a repository, and names the folder only where it is not the home folder.
pub fn groups_home_scene(s: &mut State) {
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
pub fn tabs_overflow_scene(s: &mut State) {
    chrome_scene(s);
    let more = std::mem::take(&mut s.tabs);
    let again = |tab: &Tab| fixed(tab.argv.clone(), tab.place.clone());
    s.tabs = more.iter().map(again).chain(more.iter().map(again)).collect();
    let n = more.len();
    for (i, tab) in more.into_iter().enumerate() {
        s.tabs[i] = tab;
    }
    // The second agent works in another folder, so the two `claude` tabs say where they are.
    if let Some(agent) = s.tabs.iter().skip(n).position(|t| crate::chrome::label(t) == "claude") {
        let tab = &mut s.tabs[n + agent];
        tab.place.cwd = tab.place.cwd.as_ref().and_then(|c| c.parent()).map(|c| c.join("api"));
    }
    s.sidebar = false;
    s.active = 9;
    s.groups.sync(&mut s.tabs);
}

/// The chrome scene with the pointer resting on the waiting agent's row, its preview card open.
pub fn hover_scene(s: &mut State) {
    chrome_scene(s);
    s.tabs[2].argv = sh(AGENT);
    let mut activity = s.tabs[2].activity().clone();
    activity.reason = Some("Claude needs your permission to run cargo test".into());
    s.tabs[2].set_activity(activity);
    s.hovered = Some(2);
}

/// The Full layout's context panel beside the waiting agent's tab, addresses shown.
pub fn context_scene(s: &mut State) {
    hover_scene(s);
    s.hovered = None;
    s.active = 2;
    s.settings.layout = settings::Layout::Full;
    s.settings.context_panel = true;
}

/// The context scene with the branch's pull request open and a check failing, in the status
/// bar and the context panel.
pub fn pull_request_scene(s: &mut State) {
    context_scene(s);
    if let Some(git) = &mut s.tabs[2].place.git {
        git.pr = Some(pr::Pr {
            number: 128,
            state: pr::State::Open,
            checks: pr::Checks::Failing,
        });
    }
}

/// The chrome scene with the active tab on SSH and a low battery.
pub fn ssh_scene(s: &mut State) {
    chrome_scene(s);
    s.tabs[5].argv = sh(REMOTE);
    s.active = 5;
    s.system.battery = Some(Battery {
        percent: 15,
        charging: false,
    });
}

/// The chrome with three toasts at the bottom right: a command that finished in another tab,
/// one that failed, and an agent waiting. The pointer holds them, so they stay for the capture.
pub fn toasts_scene(s: &mut State) {
    use crate::activity::{Notice, Reason};
    use crate::chrome::toast::Draft;
    use std::time::{Duration, Instant};
    chrome_scene(s);
    let now = Instant::now();
    let notices = [
        (1, Reason::Finished(Some(0)), "cargo build --release", 42),
        (
            2,
            Reason::Finished(Some(101)),
            "cargo test --workspace -- --nocapture --test-threads=1",
            95,
        ),
        (3, Reason::Waiting, "claude", 0),
    ];
    for (tab, reason, title, secs) in notices {
        let notice = Notice {
            reason,
            title: title.into(),
            body: None,
            folder: None,
            took: Some(Duration::from_secs(secs)),
        };
        let id = s.tabs[tab].layout.focus;
        let name = s.tabs[tab].title();
        s.toasts.push(Draft::of(&notice, name, None, (s.tabs[tab].id, id)), now);
    }
    s.toasts.hold(true, now);
}

/// Three agents in the sidebar: claude waiting on its task, codex working in the worktree and
/// aider finished out of sight in another folder; the shell tab active.
pub fn agents_scene(s: &mut State) {
    use crate::activity::{AgentState, Run};
    use std::time::{Duration, Instant};
    chrome_scene(s);
    let now = Instant::now();
    let ago = |mins: u64| now - Duration::from_secs(mins * 60);
    let agent = |name: &str, task: Option<&str>| {
        Some(Agent {
            name: name.into(),
            title: task.map(Into::into),
        })
    };
    s.tabs[2].argv = sh(AGENT);
    s.tabs[2].set_activity(Activity {
        agent: agent("claude", Some("Refactor sidebar groups")),
        waiting: true,
        run: Some(Run {
            state: AgentState::Waiting,
            since: now,
            ..Run::new("claude", Some("Refactor sidebar groups".into()), ago(12))
        }),
        ..Activity::default()
    });
    s.tabs[3].place.command = Some("codex".into());
    s.tabs[3].place.program = Some("codex".into());
    s.tabs[3].set_activity(Activity {
        agent: agent("codex", Some("Fix flaky snapshot test")),
        run: Some(Run::new("codex", Some("Fix flaky snapshot test".into()), ago(4))),
        ..Activity::default()
    });
    let home = tab::home().unwrap_or_else(|| PathBuf::from("/Users/me"));
    s.tabs.insert(
        4,
        fixed(
            sh(IDLE),
            Place {
                cwd: Some(home.join("Codes/site")),
                ..Place::default()
            },
        ),
    );
    s.tabs[4].set_activity(Activity {
        run: Some(Run {
            state: AgentState::Finished,
            since: ago(2),
            ended: true,
            unseen: true,
            ..Run::new("aider", None, ago(20))
        }),
        ..Activity::default()
    });
    s.groups.sync(&mut s.tabs);
}

/// The agents in the Full layout's context panel, under the waiting agent's question.
pub fn agents_context_scene(s: &mut State) {
    agents_scene(s);
    s.active = 2;
    s.settings.layout = settings::Layout::Full;
    s.settings.context_panel = true;
    s.settings.show_ip = false;
}

/// The agents on the top tabs of the Minimal layout, the sidebar closed.
pub fn agents_minimal_scene(s: &mut State) {
    agents_scene(s);
    s.settings.layout = settings::Layout::Minimal;
    s.sidebar = false;
}
