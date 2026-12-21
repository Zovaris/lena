//! The context panel on the right of the Full layout: what the focused tab is about, calmly. On
//! top, while an agent waits, a "needs you" block with its question and buttons that answer it.
//! Under it, while any agent has run and the sidebar (which already shows every agent) is hidden,
//! the Agents section lists every one of them (see `agents`). Then one section per subject, each
//! with one header, separated by space alone: Git (branch, changes, pull request, commits ahead of
//! and behind the upstream) or the SSH host, Docker (every running container and the ports it
//! publishes),
//! System (CPU, memory and battery with meters) and Network (the Tailscale and local addresses,
//! masked when the settings hide them). A section with nothing to say is not drawn. It reads only
//! what the probe and the activity tracker already sampled, so drawing it runs no command. When
//! the sections are taller than the window, the body scrolls and its cut edge fades out.

use crate::chrome::Surface;
use crate::chrome::tokens::{font, radius};
use rune::{El, Icon, el, icon, row, text};

use crate::State;
use crate::activity::Activity;
use crate::chrome::{icons, mono, statusbar, ui};
use crate::hosts::tailscale::Tailnet;
use crate::probe::{Battery, Place, System};
use crate::settings::Key;
use crate::theme::{Rgb, color, p};

/// Width of the panel, its left hairline included.
pub const CONTEXT_W: f32 = 304.0;

/// Whether the panel shows: on in the settings, and not in Terminal only.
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
    s.changed(&[Key::ContextPanel]);
}

/// How a value is colored: greys, but for what needs you, what failed and a remote host.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ink {
    Fg,
    Dim,
    Warn,
    Error,
    Ssh,
}

impl Ink {
    fn rgb(self) -> Rgb {
        let pal = p();
        match self {
            Ink::Fg => pal.fg,
            Ink::Dim => pal.dim,
            Ink::Warn => pal.warn,
            Ink::Error => pal.ansi[1],
            Ink::Ssh => pal.ssh,
        }
    }
}

/// One row: what it is (or the value itself) on the left, a note or a number on the right, and
/// a meter between them for a share.
#[derive(Debug, Clone, PartialEq)]
pub struct Fact {
    pub key: &'static str,
    pub left: String,
    /// The left side is a value (a branch, a container) set in mono `fg`, not a label.
    pub mono: bool,
    pub ink: Ink,
    pub right: Option<String>,
    pub meter: Option<f32>,
}

fn label(key: &'static str, left: impl Into<String>, right: Option<String>) -> Fact {
    Fact {
        key,
        left: left.into(),
        mono: false,
        ink: Ink::Dim,
        right,
        meter: None,
    }
}

/// A section: an icon and a title, a note at the right of the header, and its rows.
#[derive(Clone)]
pub struct Section {
    /// Stable id for the element key, whatever the language.
    pub id: &'static str,
    pub title: &'static str,
    pub icon: &'static Icon,
    pub note: Option<String>,
    pub facts: Vec<Fact>,
}

/// What the panel says about a tab at `place` on a machine in `system`. Sections with nothing to
/// say are left out.
pub fn sections(place: &Place, system: &System, show_ip: bool, tailnet: Option<&Tailnet>) -> Vec<Section> {
    let mut out = Vec::with_capacity(4);
    if let Some(host) = &place.ssh {
        let mut f = label("context-ssh", host.clone(), Some("ssh".into()));
        (f.mono, f.ink) = (true, Ink::Ssh);
        out.push(Section {
            id: "host",
            title: crate::t!("context.host"),
            icon: &icons::SERVER,
            note: None,
            facts: vec![f],
        });
    } else if let Some(git) = &place.git {
        let mut facts = Vec::with_capacity(3);
        let mut branch = label("context-branch", git.branch.clone(), git.worktree.clone());
        (branch.mono, branch.ink) = (true, Ink::Fg);
        facts.push(branch);
        facts.push(changes(git.changed, git.untracked));
        if let Some(pr) = git.pr {
            let failing = pr.state == crate::pr::State::Open && pr.checks == crate::pr::Checks::Failing;
            let mut f = label(
                "context-pr",
                crate::t!("context.pull-request", number = pr.number),
                Some(pr.status().into()),
            );
            if failing {
                f.ink = Ink::Error;
            }
            facts.push(f);
        }
        out.push(Section {
            id: "git",
            title: "Git",
            icon: &icons::GIT_BRANCH,
            note: git.ahead_behind.and_then(|(a, b)| sync(a, b)),
            facts,
        });
    }
    if let Some(n) = system.containers.filter(|&n| n > 0) {
        out.push(Section {
            id: "docker",
            title: "Docker",
            icon: &icons::CONTAINER,
            note: Some(crate::tn!("context.running", n)),
            facts: system
                .ports
                .iter()
                .map(|(name, ports)| {
                    let ports = (!ports.is_empty()).then(|| ports.clone());
                    let mut f = label("context-container", name.clone(), ports);
                    (f.mono, f.ink) = (true, Ink::Fg);
                    f
                })
                .collect(),
        });
    }
    let machine = machine(system);
    if !machine.is_empty() {
        out.push(Section {
            id: "system",
            title: crate::t!("context.system"),
            icon: &icons::CPU,
            note: None,
            facts: machine,
        });
    }
    let net = network(system, show_ip);
    let peers = tailnet
        .filter(|t| t.connected())
        .map(|t| crate::t!("context.peers-online", online = t.online(), total = t.peers.len()));
    if !net.is_empty() {
        out.push(Section {
            id: "network",
            title: crate::t!("context.network"),
            icon: &icons::NETWORK,
            note: peers,
            facts: net,
        });
    }
    out
}

/// How far the branch is from its upstream, as `↑2 ↓1`; nothing when in step.
fn sync(ahead: u32, behind: u32) -> Option<String> {
    let mut parts = Vec::new();
    if ahead > 0 {
        parts.push(format!("↑{ahead}"));
    }
    if behind > 0 {
        parts.push(format!("↓{behind}"));
    }
    (!parts.is_empty()).then(|| parts.join(" "))
}

/// The work tree's changes, as `3 changed` over `2 modified, 1 new`, or that it is clean.
fn changes(changed: u32, untracked: u32) -> Fact {
    if changed + untracked == 0 {
        return label("context-changes", crate::t!("context.clean"), None);
    }
    let mut parts = Vec::with_capacity(2);
    if changed > 0 {
        parts.push(crate::tn!("context.modified", changed));
    }
    if untracked > 0 {
        parts.push(crate::tn!("context.new", untracked));
    }
    let mut f = label(
        "context-changes",
        crate::tn!("context.changed", changed + untracked),
        Some(parts.join(", ")),
    );
    f.ink = Ink::Warn;
    f
}

/// CPU, memory and battery, each with a meter.
fn machine(system: &System) -> Vec<Fact> {
    let meter = |key, name: &str, share: f32, value: String, ink| Fact {
        key,
        left: name.into(),
        mono: false,
        ink,
        right: Some(value),
        meter: Some(share.clamp(0.0, 1.0)),
    };
    let mut facts = Vec::with_capacity(3);
    if let Some(cpu) = system.cpu {
        facts.push(meter(
            "context-cpu",
            "CPU",
            f32::from(cpu) / 100.0,
            format!("{cpu}%"),
            Ink::Dim,
        ));
    }
    if let Some(ram) = system.ram {
        let share = ram.used as f32 / ram.total.max(1) as f32;
        facts.push(meter(
            "context-ram",
            crate::t!("context.memory"),
            share,
            ram.label(),
            Ink::Dim,
        ));
    }
    if let Some(Battery { percent, charging }) = system.battery {
        let low = percent < statusbar::LOW_BATTERY && !charging;
        let ink = if low { Ink::Warn } else { Ink::Dim };
        let name = if charging {
            crate::t!("context.charging")
        } else {
            crate::t!("context.battery")
        };
        facts.push(meter(
            "context-battery",
            name,
            f32::from(percent) / 100.0,
            format!("{percent}%"),
            ink,
        ));
    }
    facts
}

/// The Tailscale and local addresses, each masked unless `show`.
fn network(system: &System, show: bool) -> Vec<Fact> {
    let shown = |ip: &String| if show { ip.clone() } else { statusbar::MASK.to_string() };
    let net = &system.network;
    let mut facts = Vec::with_capacity(2);
    if let Some(ip) = &net.tailscale {
        facts.push(label("context-ip-tailscale", "Tailscale", Some(shown(ip)))); // i18n: verbatim
    }
    if let Some(ip) = &net.local {
        facts.push(label("context-ip-local", crate::t!("context.local"), Some(shown(ip))));
    }
    facts
}

/// The panel: what needs you, then the focused tab's sections, which scroll with the wheel when
/// the window is too short for all of them.
pub fn view(s: &State) -> El {
    let tab = &s.tabs[s.active];
    let place = crate::chrome::place::of(tab);
    let sections = sections(&place, &s.system, s.settings.show_ip, s.hosts.tailnet.as_ref());
    rune::col()
        .key("context")
        .w(CONTEXT_W)
        .h_full()
        .surface()
        .border_sides([0.0, 0.0, 0.0, 1.0], color(p().line))
        .clip_rounded(0.0)
        .child(
            rune::col()
                .key("context-body")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(rune::ScrollSpec::default())
                // Wide enough that a section cut at the bottom edge reads as "more below".
                .scroll_edge_fade(40.0)
                .child(
                    rune::col()
                        .w_full()
                        .px(20.0)
                        .py(16.0)
                        .gap(28.0)
                        .children(needs_you(tab.activity()))
                        .children((!s.sidebar).then(|| crate::chrome::agents::section(s)).flatten())
                        .children(sections.into_iter().map(section)),
                ),
        )
}

/// The agent's question while it waits, with buttons that answer it as its keys would: `1`
/// allows, `3` declines, Escape cancels.
fn needs_you(a: &Activity) -> Option<El> {
    let agent = a.agent.as_ref().filter(|_| a.waiting || a.reason.is_some())?;
    let question = a
        .reason
        .clone()
        .unwrap_or_else(|| crate::t!("context.waiting-for-you").into());
    let answer = |key: &'static str, cap: &'static str, name: &'static str, bytes: &'static str| {
        row()
            .key(key)
            .h(22.0)
            .px(4.0)
            .gap(6.0)
            .radius(radius::SM)
            .center_y()
            .hover(color(p().hover))
            .label(name)
            .on_press(crate::chrome::intent(crate::actions::Action::Send(bytes)))
            .child(crate::chrome::controls::keycap(cap))
            .child(text(name).font(ui(font::LABEL, 400.0)).color(color(p().dim)))
    };
    Some(
        rune::col()
            .key("context-needs-you")
            .w_full()
            .px(12.0)
            .py(10.0)
            .gap(6.0)
            .corners([0.0, 6.0, 6.0, 0.0])
            .fill(color(p().attn_bg))
            .border_sides([0.0, 0.0, 0.0, 2.0], color(p().warn))
            .child(
                row()
                    .gap(8.0)
                    .center_y()
                    .child(el().w(7.0).h(7.0).radius(radius::pill(7.0)).fill(color(p().warn)))
                    .child(
                        text(crate::t!("context.agent-waiting", agent = agent.name))
                            .font(ui(font::BODY, 600.0))
                            .color(color(p().warn))
                            .max_lines(1),
                    ),
            )
            .child(
                text(question)
                    .font(ui(font::BODY, 400.0))
                    .color(color(p().fg))
                    .max_lines(3),
            )
            .child(
                row()
                    .gap(6.0)
                    .center_y()
                    .child(answer("context-allow", "1", crate::t!("context.yes"), "1"))
                    .child(answer("context-deny", "3", crate::t!("context.no"), "3"))
                    .child(answer("context-cancel", "esc", crate::t!("context.cancel"), "\x1b")),
            ),
    )
}

fn section(sec: Section) -> El {
    let header = row()
        .w_full()
        .h(22.0)
        .gap(8.0)
        .center_y()
        .child(icon(sec.icon, 14.0).color(color(p().faint)).icon_stroke_scale(0.875))
        .child(
            text(sec.title)
                .font(ui(font::BODY, 600.0))
                .color(color(p().fg))
                .max_lines(1),
        )
        .child(el().grow(1.0))
        .children(sec.note.map(|n| {
            text(n)
                .font(ui(font::LABEL, 400.0))
                .color(color(p().faint))
                .max_lines(1)
        }));
    rune::col()
        .key(format!("context-section-{}", sec.id))
        .w_full()
        .gap(0.0)
        .child(header.mb(4.0))
        .children(sec.facts.into_iter().map(line))
}

fn line(f: Fact) -> El {
    let ink = color(f.ink.rgb());
    let left = if f.mono {
        text(f.left).font(mono(font::LABEL, 400.0)).color(ink)
    } else {
        let ink = if f.ink == Ink::Dim { color(p().dim) } else { ink };
        text(f.left).font(ui(font::BODY, 400.0)).color(ink)
    }
    .max_lines(1)
    .shrink();
    let mut r = row().key(f.key).w_full().h(26.0).gap(12.0).center_y();
    match f.meter {
        Some(share) => {
            let numbers = f.ink == Ink::Warn;
            r = r
                .child(el().w(64.0).child(left))
                .child(
                    el().grow(1.0)
                        .h(4.0)
                        .radius(radius::pill(4.0))
                        .fill(color(p().raised))
                        .child(
                            el().w_frac(share)
                                .h_full()
                                .radius(radius::pill(4.0))
                                .fill(color(p().accent)),
                        ),
                )
                .child(row().w(68.0).child(el().grow(1.0)).children(f.right.map(|v| {
                    text(v)
                        .font(mono(font::LABEL, 400.0))
                        .color(color(if numbers { p().warn } else { p().dim }))
                        .max_lines(1)
                })));
        }
        None => {
            r = r.child(left).child(el().grow(1.0)).children(f.right.map(|v| {
                // Addresses and numbers in mono; notes ("2 modified, 1 new") in the UI font.
                let numeric = v.chars().all(|c| c.is_ascii_digit() || matches!(c, '.' | '•' | ':'));
                let font = if numeric {
                    mono(font::LABEL, 400.0)
                } else {
                    ui(font::LABEL, 400.0)
                };
                let ink = match f.ink {
                    Ink::Error => p().ansi[1],
                    _ if numeric => p().dim,
                    _ => p().faint,
                };
                text(v).font(font).color(color(ink)).max_lines(1).truncate_head()
            }));
        }
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::probe::{Git, Network};
    use std::path::PathBuf;

    fn lefts(secs: &[Section], title: &str) -> Vec<String> {
        secs.iter()
            .find(|s| s.title == title)
            .map(|s| s.facts.iter().map(|f| f.left.clone()).collect())
            .unwrap_or_default()
    }

    fn rights(secs: &[Section], title: &str) -> Vec<String> {
        secs.iter()
            .find(|s| s.title == title)
            .map(|s| s.facts.iter().filter_map(|f| f.right.clone()).collect())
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
            ports: vec![
                ("db".into(), "5432".into()),
                ("worker".into(), String::new()),
                ("cache".into(), "6379".into()),
            ],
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
                ahead_behind: Some((2, 0)),
                pr: None,
            }),
            ..Place::default()
        }
    }

    #[test]
    fn git_says_the_branch_and_the_changes_in_three_rows_at_most() {
        let secs = sections(&repo(), &System::default(), true, None);
        assert_eq!(lefts(&secs, "Git"), ["main", "3 changed"]);
        assert_eq!(rights(&secs, "Git"), ["fix", "2 modified, 1 new"]);
        assert!(secs.iter().all(|s| s.facts.len() <= 3));
        assert_eq!(secs[0].note.as_deref(), Some("↑2"));
        assert_eq!(sync(0, 0), None);
        assert_eq!(sync(1, 3).as_deref(), Some("↑1 ↓3"));
        assert_eq!(changes(0, 0).left, "Clean");
        assert!(lefts(&secs, "Docker").is_empty() && !secs.iter().any(|s| s.title == "Docker"));
    }

    #[test]
    fn ssh_shows_the_host_and_no_local_repository() {
        let place = Place {
            ssh: Some("mini".into()),
            ..repo()
        };
        let secs = sections(&place, &System::default(), true, None);
        assert_eq!(lefts(&secs, "Host"), ["mini"]);
        assert!(!secs.iter().any(|s| s.title == "Git"));
    }

    #[test]
    fn the_machine_has_meters_masks_addresses_and_warns_on_a_low_battery() {
        let secs = sections(&Place::default(), &system(), false, None);
        let docker = secs.iter().find(|s| s.title == "Docker").unwrap();
        assert_eq!(docker.note.as_deref(), Some("3 running"));
        assert_eq!(lefts(&secs, "Docker"), ["db", "worker", "cache"]);
        assert_eq!(rights(&secs, "Docker"), ["5432", "6379"]);
        assert_eq!(lefts(&secs, "System"), ["CPU", "Battery"]);
        let battery = &secs.iter().find(|s| s.title == "System").unwrap().facts[1];
        assert_eq!((battery.ink, battery.meter), (Ink::Warn, Some(0.15)));
        assert_eq!(rights(&secs, "Network"), [statusbar::MASK, statusbar::MASK]);
        let shown = sections(&Place::default(), &system(), true, None);
        assert_eq!(rights(&shown, "Network"), ["100.101.7.42", "192.168.1.23"]);
    }

    #[test]
    fn failing_checks_read_in_the_error_color() {
        let mut place = repo();
        place.git.as_mut().unwrap().pr = Some(crate::pr::Pr {
            number: 128,
            state: crate::pr::State::Open,
            checks: crate::pr::Checks::Failing,
        });
        let secs = sections(&place, &System::default(), true, None);
        let pr = secs[0].facts.iter().find(|f| f.key == "context-pr").unwrap();
        assert_eq!(pr.ink, Ink::Error);
    }

    #[test]
    fn the_tailnet_counts_its_peers_online() {
        let t = crate::hosts::tailscale::sample();
        let secs = sections(&Place::default(), &system(), true, Some(&t));
        let net = secs.iter().find(|s| s.title == "Network").unwrap();
        assert_eq!(net.note.as_deref(), Some("3 of 4 peers online"));
    }
}
