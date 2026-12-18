//! The context panel on the right of the Full layout: what the focused tab is about, in one
//! glance. Where it is (the folder with its git branch, worktree and changes, or the SSH host),
//! what runs in it (the program, or the coding agent and whether it waits for you), running
//! containers, and the machine (CPU, memory, battery and IP addresses, masked when the settings
//! hide them). It reads only what the probe and the activity tracker already sampled, so drawing
//! it runs no command and costs no more than the status bar.

use rune::{El, Icon, el, icon, row, text};

use super::{TOP, icon_button, icons, mono, statusbar, ui};
use crate::State;
use crate::activity::Activity;
use crate::hosts::tailscale::Tailnet;
use crate::probe::{Battery, Place, System, short_command};
use crate::tab::tilde;
use crate::theme::{Rgb, backdrop, color, p};

/// Width of the panel, its left hairline included.
pub const CONTEXT_W: f32 = 248.0;

/// Whether the panel shows: on in the settings, and not in focus mode.
pub fn shown(s: &State) -> bool {
    s.settings.context_panel && !s.focus
}

/// Width the panel takes from the right edge.
pub fn right(shown: bool) -> f32 {
    if shown { CONTEXT_W } else { 0.0 }
}

/// Shows or hides the panel and remembers the choice in the config.
pub fn toggle(s: &mut State) {
    s.settings.context_panel = !s.settings.context_panel;
    s.changed(&["context-panel"]);
}

/// How a fact is colored: greys, but for what needs you and for a remote host.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ink {
    Fg,
    Dim,
    Faint,
    Warn,
    Ssh,
}

impl Ink {
    fn rgb(self) -> Rgb {
        let pal = p();
        match self {
            Ink::Fg => pal.fg,
            Ink::Dim => pal.dim,
            Ink::Faint => pal.faint,
            Ink::Warn => pal.warn,
            Ink::Ssh => pal.ssh,
        }
    }
}

/// One line of the panel: an icon, a value and, at the end, what the value is.
#[derive(Debug, Clone)]
pub struct Fact {
    pub key: &'static str,
    pub icon: &'static Icon,
    pub value: String,
    pub note: Option<&'static str>,
    pub ink: Ink,
}

fn fact(key: &'static str, icon: &'static Icon, value: impl Into<String>, ink: Ink) -> Fact {
    Fact {
        key,
        icon,
        value: value.into(),
        note: None,
        ink,
    }
}

impl Fact {
    fn note(self, note: &'static str) -> Self {
        Fact {
            note: Some(note),
            ..self
        }
    }
}

/// A titled group of facts.
#[derive(Debug, Clone)]
pub struct Section {
    pub title: &'static str,
    pub facts: Vec<Fact>,
}

/// What the panel says about a tab at `place` doing `activity`, on a machine in `system`.
/// Sections with nothing to say are left out.
pub fn sections(place: &Place, activity: &Activity, system: &System, show_ip: bool) -> Vec<Section> {
    let mut out = Vec::with_capacity(5);
    let mut push = |title, facts: Vec<Fact>| {
        if !facts.is_empty() {
            out.push(Section { title, facts });
        }
    };
    push("Location", location(place));
    push("Process", process(place, activity));
    push(
        "Docker",
        system
            .containers
            .map(|n| fact("docker", &icons::CONTAINER, n.to_string(), Ink::Dim).note("running"))
            .into_iter()
            .collect(),
    );
    push("System", machine(system));
    push("Network", network(system, show_ip));
    out
}

/// The SSH host, or the folder and its git state; a folder describes the local machine, so it
/// hides on SSH, as in the status bar.
fn location(place: &Place) -> Vec<Fact> {
    if let Some(host) = &place.ssh {
        return vec![fact("context-ssh", &icons::SERVER, host.clone(), Ink::Ssh).note("ssh")];
    }
    let mut facts = Vec::new();
    if let Some(cwd) = &place.cwd {
        facts.push(fact("context-cwd", &icons::FOLDER, tilde(cwd), Ink::Fg));
    }
    if let Some(git) = &place.git {
        facts.push(fact("context-branch", &icons::GIT_BRANCH, git.branch.clone(), Ink::Fg).note("branch"));
        if let Some(wt) = &git.worktree {
            facts.push(fact("context-worktree", &icons::FOLDER_GIT, wt.clone(), Ink::Dim).note("worktree"));
        }
        facts.push(changes(git.changed, git.untracked));
        if let Some(pr) = git.pr {
            let failing = pr.state == crate::pr::State::Open && pr.checks == crate::pr::Checks::Failing;
            let ink = if failing { Ink::Warn } else { Ink::Dim };
            facts.push(
                fact(
                    "context-pr",
                    &icons::GIT_PULL_REQUEST,
                    format!("PR #{}", pr.number),
                    ink,
                )
                .note(pr.status()),
            );
        }
    }
    facts
}

/// The work tree's changes, as `2 changed · 1 untracked`, or that it is clean.
fn changes(changed: u32, untracked: u32) -> Fact {
    let mut parts = Vec::with_capacity(2);
    if changed > 0 {
        parts.push(format!("{changed} changed"));
    }
    if untracked > 0 {
        parts.push(format!("{untracked} untracked"));
    }
    if parts.is_empty() {
        fact("context-changes", &icons::FILE_DIFF, "clean", Ink::Faint)
    } else {
        fact("context-changes", &icons::FILE_DIFF, parts.join(" · "), Ink::Warn)
    }
}

/// The coding agent with its task and state, or the program in front, or the idle shell.
fn process(place: &Place, activity: &Activity) -> Vec<Fact> {
    if let Some(agent) = &activity.agent {
        let mut facts = vec![fact("context-agent", &icons::SPARKLES, agent.name.clone(), Ink::Fg).note("agent")];
        if let Some(task) = &agent.title {
            facts.push(fact("context-task", &icons::FILE_CODE, task.clone(), Ink::Dim).note("task"));
        }
        let state = if activity.waiting || activity.reason.is_some() {
            let reason = activity.reason.clone().unwrap_or_else(|| "Waiting for you".into());
            fact("context-state", &icons::BELL, reason, Ink::Warn)
        } else if activity.running {
            fact("context-state", &icons::LOADER_CIRCLE, "Working", Ink::Dim)
        } else {
            fact("context-state", &icons::CLOCK, "Idle", Ink::Faint)
        };
        facts.push(state);
        return facts;
    }
    let command = place.command.as_deref().and_then(short_command);
    let program = command.or_else(|| place.program.clone());
    let mut facts = vec![match program {
        Some(program) => fact("context-program", &icons::SQUARE_TERMINAL, program, Ink::Fg).note("running"),
        None => fact("context-program", &icons::SQUARE_TERMINAL, "Shell", Ink::Dim).note("idle"),
    }];
    match activity.last_exit {
        Some(code) if code != 0 && !activity.running => {
            facts.push(fact(
                "context-exit",
                &icons::CLOCK,
                format!("Exited with {code}"),
                Ink::Warn,
            ));
        }
        _ => {}
    }
    facts
}

/// CPU, memory and battery.
fn machine(system: &System) -> Vec<Fact> {
    let mut facts = Vec::with_capacity(3);
    if let Some(cpu) = system.cpu {
        facts.push(fact("context-cpu", &icons::CPU, format!("{cpu}%"), Ink::Dim).note("cpu"));
    }
    if let Some(ram) = system.ram {
        facts.push(fact("context-ram", &icons::MEMORY_STICK, ram.label(), Ink::Dim).note("memory"));
    }
    if let Some(Battery { percent, charging }) = system.battery {
        let low = percent < statusbar::LOW_BATTERY && !charging;
        let ink = if low { Ink::Warn } else { Ink::Dim };
        let note = if charging { "charging" } else { "battery" };
        facts.push(fact("context-battery", &icons::BATTERY_MEDIUM, format!("{percent}%"), ink).note(note));
    }
    facts
}

/// The local and Tailscale addresses, each masked unless `show`.
fn network(system: &System, show: bool) -> Vec<Fact> {
    let shown = |ip: &String| if show { ip.clone() } else { statusbar::MASK.to_string() };
    let net = &system.network;
    let mut facts = Vec::with_capacity(2);
    if let Some(ip) = &net.local {
        facts.push(fact("context-ip-local", &icons::GLOBE, shown(ip), Ink::Dim).note("local"));
    }
    if let Some(ip) = &net.tailscale {
        facts.push(fact("context-ip-tailscale", &icons::NETWORK, shown(ip), Ink::Dim).note("tailscale"));
    }
    facts
}

/// Adds the tailnet to the Network section: its name and state, and how many peers are online.
pub fn with_tailnet(sections: &mut Vec<Section>, tailnet: Option<&Tailnet>) {
    let Some(t) = tailnet else { return };
    let ink = if t.connected() { Ink::Dim } else { Ink::Faint };
    let name = if t.name.is_empty() {
        "Tailscale"
    } else {
        t.name.as_str()
    };
    let mut facts = vec![fact("context-tailnet", &icons::NETWORK, name, ink).note(t.state_label())];
    if t.connected() {
        facts.push(
            fact(
                "context-peers",
                &icons::SERVER,
                format!("{}/{}", t.online(), t.peers.len()),
                Ink::Dim,
            )
            .note("peers online"),
        );
    }
    match sections.iter_mut().find(|s| s.title == "Network") {
        Some(net) => net.facts.extend(facts),
        None => sections.push(Section {
            title: "Network",
            facts,
        }),
    }
}

/// The panel: a header level with the title bar, then the focused tab's sections, which
/// scroll with the wheel when the window is too short for all of them.
pub fn view(s: &State) -> El {
    let tab = &s.tabs[s.active];
    let mut sections = sections(&super::place::of(tab), tab.activity(), &s.system, s.settings.show_ip);
    with_tailnet(&mut sections, s.hosts.tailnet.as_ref());
    let close = icon_button("context-close", "Hide context panel (⌘⇧B)", &icons::PANEL_RIGHT).on_press(toggle);
    let header = row()
        .key("context-header")
        .w_full()
        .h(TOP)
        .border_sides([0.0, 0.0, 1.0, 0.0], color(p().line))
        .window_drag()
        .center_y()
        .pl(14.0)
        .pr(8.0)
        .child(text("Context").font(ui(12.0, 500.0)).color(color(p().dim)).grow(1.0))
        .child(close);
    rune::col()
        .key("context")
        .w(CONTEXT_W)
        .h_full()
        .fill(backdrop(p().bar))
        .border_sides([0.0, 0.0, 0.0, 1.0], color(p().line))
        .clip_rounded(0.0)
        .child(header)
        .child(
            rune::col()
                .key("context-body")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(rune::ScrollSpec::default())
                .scroll_edge_fade(12.0)
                .child(
                    rune::col()
                        .w_full()
                        .px(12.0)
                        .py(10.0)
                        .gap(14.0)
                        .children(sections.into_iter().map(section)),
                ),
        )
}

fn section(sec: Section) -> El {
    rune::col()
        .w_full()
        .gap(4.0)
        .child(
            text(sec.title)
                .font(ui(10.5, 600.0))
                .color(color(p().faint))
                .max_lines(1)
                .pl(2.0)
                .pb(2.0),
        )
        .children(sec.facts.into_iter().map(line))
}

fn line(f: Fact) -> El {
    let ink = color(f.ink.rgb());
    row()
        .key(f.key)
        .w_full()
        .h(22.0)
        .px(2.0)
        .gap(8.0)
        .center_y()
        .child(icon(f.icon, 13.0).color(ink).icon_stroke_scale(0.875))
        .child(
            text(f.value)
                .font(mono(11.0, 400.0))
                .color(ink)
                .max_lines(1)
                .elide_head()
                .shrink()
                .grow(1.0),
        )
        .children(
            f.note
                .map(|n| el().child(text(n).font(ui(10.5, 400.0)).color(color(p().faint)).max_lines(1))),
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::activity::Agent;
    use crate::probe::{Git, Network};
    use std::path::PathBuf;

    fn values(secs: &[Section], title: &str) -> Vec<String> {
        secs.iter()
            .find(|s| s.title == title)
            .map(|s| s.facts.iter().map(|f| f.value.clone()).collect())
            .unwrap_or_default()
    }

    fn system() -> System {
        System {
            cpu: Some(12),
            battery: Some(Battery {
                percent: 15,
                charging: false,
            }),
            containers: Some(3),
            network: Network {
                local: Some("192.168.1.23".into()),
                tailscale: Some("100.101.7.42".into()),
            },
            ..System::default()
        }
    }

    fn repo() -> Place {
        Place {
            cwd: Some(PathBuf::from("/src/app")),
            git: Some(Git {
                branch: "main".into(),
                dirty: true,
                changed: 2,
                untracked: 1,
                root: PathBuf::from("/src/app"),
                repo: "app".into(),
                worktree: Some("fix".into()),
                pr: None,
            }),
            ..Place::default()
        }
    }

    #[test]
    fn a_repository_shows_its_branch_worktree_and_changes() {
        let secs = sections(&repo(), &Activity::default(), &System::default(), true);
        assert_eq!(
            values(&secs, "Location"),
            ["/src/app", "main", "fix", "2 changed · 1 untracked"]
        );
        assert_eq!(values(&secs, "Process"), ["Shell"]);
        assert!(secs.iter().all(|s| !s.facts.is_empty()), "empty sections are left out");
        assert_eq!(changes(0, 0).value, "clean");
        assert_eq!(changes(0, 0).ink, Ink::Faint);
    }

    #[test]
    fn ssh_hides_the_local_folder() {
        let place = Place {
            ssh: Some("mini".into()),
            command: Some("ssh -p 22 deploy@mini".into()),
            program: Some("ssh".into()),
            ..repo()
        };
        let secs = sections(&place, &Activity::default(), &System::default(), true);
        assert_eq!(values(&secs, "Location"), ["mini"]);
        assert_eq!(secs[0].facts[0].ink, Ink::Ssh);
    }

    #[test]
    fn an_agent_shows_its_task_and_what_it_waits_for() {
        let mut activity = Activity {
            agent: Some(Agent {
                name: "claude".into(),
                title: Some("Fix login".into()),
            }),
            waiting: true,
            ..Activity::default()
        };
        let secs = sections(&repo(), &activity, &System::default(), true);
        assert_eq!(values(&secs, "Process"), ["claude", "Fix login", "Waiting for you"]);
        activity.reason = Some("Needs permission".into());
        let state = |a: &Activity| sections(&repo(), a, &System::default(), true)[1].facts[2].clone();
        assert_eq!(
            (state(&activity).value.as_str(), state(&activity).ink),
            ("Needs permission", Ink::Warn)
        );
        activity.waiting = false;
        activity.reason = None;
        activity.running = true;
        assert_eq!(state(&activity).value, "Working");
    }

    #[test]
    fn programs_read_short_and_failures_show() {
        let place = Place {
            program: Some("cargo".into()),
            command: Some("cargo test -q --workspace".into()),
            ..repo()
        };
        let failed = Activity {
            last_exit: Some(101),
            ..Activity::default()
        };
        let secs = sections(&place, &failed, &System::default(), true);
        assert_eq!(values(&secs, "Process"), ["cargo test", "Exited with 101"]);
    }

    #[test]
    fn the_machine_masks_addresses_and_warns_on_a_low_battery() {
        let secs = sections(&Place::default(), &Activity::default(), &system(), false);
        assert_eq!(values(&secs, "Docker"), ["3"]);
        assert_eq!(values(&secs, "System"), ["12%", "15%"]);
        assert_eq!(
            secs.iter().find(|s| s.title == "System").unwrap().facts[1].ink,
            Ink::Warn
        );
        assert_eq!(values(&secs, "Network"), [statusbar::MASK, statusbar::MASK]);
        let shown = sections(&Place::default(), &Activity::default(), &system(), true);
        assert_eq!(values(&shown, "Network"), ["192.168.1.23", "100.101.7.42"]);
    }

    #[test]
    fn the_tailnet_joins_the_network_section_with_its_peers_online() {
        let mut secs = sections(&Place::default(), &Activity::default(), &system(), true);
        let mut t = crate::hosts::tailscale::sample();
        with_tailnet(&mut secs, Some(&t));
        assert_eq!(
            values(&secs, "Network"),
            ["192.168.1.23", "100.101.7.42", "me@example.com", "2/3"]
        );
        t.state = "Stopped".into();
        let mut secs = Vec::new();
        with_tailnet(&mut secs, Some(&t));
        assert_eq!(values(&secs, "Network"), ["me@example.com"]);
        assert_eq!(secs[0].facts[0].note, Some("stopped"));
    }
}
