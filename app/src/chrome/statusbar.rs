//! The status bar across the window's foot: where the active tab is on the left (the SSH host,
//! or the folder, git branch with its changes and worktree, which describe the local machine and
//! so hide on SSH) and running containers, the machine on the right (IP address, CPU, memory as
//! used/installed, battery, clock). Each part opens its panel, but the address, which a press
//! copies. Only SSH, changes and a low battery take color. The Full layout adds the local address beside the
//! Tailscale one, and the date.
//! While the context panel is open it lists the addresses, so the bar leaves them out.

use rune::{El, Icon, el, icon, row, text};

use super::{BOTTOM, Tool, icons, mono, on_open_tool};
use crate::State;
use crate::hosts::tailscale::Tailnet;
use crate::pr::{self, Checks, Pr};
use crate::probe::{Battery, Network};
use crate::settings::Layout;
use crate::tab::tilde;
use crate::theme::{Rgb, backdrop, color, p};

/// Below this a discharging battery shows in the warning color.
pub(super) const LOW_BATTERY: u8 = 20;

pub fn view(s: &State) -> El {
    let place = &*super::place::of(&s.tabs[s.active]);
    let system = &s.system;
    let local = place.ssh.is_none();
    let ssh = place
        .ssh
        .as_ref()
        .map(|host| segment("ssh", &icons::SERVER, Tool::System, p().ssh).child(value(host, p().ssh)));
    let cwd = place.cwd.as_deref().filter(|_| local).map(|cwd| {
        segment("cwd", &icons::FOLDER, Tool::GitView, p().faint).shrink().child(
            text(tilde(cwd))
                .font(mono(11.0, 400.0))
                .color(color(p().faint))
                .max_lines(1)
                .elide_head()
                .shrink(),
        )
    });
    let git = place.git.as_ref().filter(|_| local).map(|git| {
        let mut changes = Vec::new();
        if git.changed > 0 {
            changes.push(format!("!{}", git.changed));
        }
        if git.untracked > 0 {
            changes.push(format!("?{}", git.untracked));
        }
        let changes = (!changes.is_empty()).then(|| value(&changes.join(" "), p().warn));
        let worktree = git.worktree.as_ref().map(|wt| value(wt, p().faint));
        segment("git", &icons::GIT_BRANCH, Tool::GitView, p().dim)
            .child(value(&git.branch, p().dim))
            .children(changes)
            .children(worktree)
    });
    let pr = place
        .git
        .as_ref()
        .filter(|_| local)
        .and_then(|g| g.pr)
        .map(pull_request);
    let docker = system
        .containers
        .map(|n| segment("docker", &icons::CONTAINER, Tool::Docker, p().faint).child(value(&n.to_string(), p().faint)));
    let percent = |key, glyph, v: Option<u8>| {
        v.map(|v| segment(key, glyph, Tool::System, p().faint).child(value(&format!("{v}%"), p().faint)))
    };
    let ram = system
        .ram
        .map(|m| segment("ram", &icons::MEMORY_STICK, Tool::System, p().faint).child(value(&m.label(), p().faint)));
    let battery = system.battery.map(|Battery { percent, charging }| {
        let ink = if percent < LOW_BATTERY && !charging {
            p().warn
        } else {
            p().faint
        };
        segment("battery", &icons::BATTERY_MEDIUM, Tool::System, ink).child(value(&format!("{percent}%"), ink))
    });
    let full = s.settings.layout == Layout::Full;
    let time = if full && !system.date.is_empty() {
        format!("{} {}", system.date, system.clock)
    } else {
        system.clock.clone()
    };
    let clock = (!system.clock.is_empty())
        .then(|| segment("clock", &icons::CLOCK, Tool::System, p().faint).child(value(&time, p().dim)));
    // The context panel lists both addresses; the bar does not say them twice.
    let ip = (!super::context::shown(s))
        .then(|| network(&system.network, s.hosts.tailnet.as_ref(), full, s.settings.show_ip))
        .flatten();
    row()
        .key("statusbar")
        .w_full()
        .h(BOTTOM)
        .fill(backdrop(p().bar))
        .border_sides([1.0, 0.0, 0.0, 0.0], color(p().line))
        .center_y()
        .px(8.0)
        .gap(6.0)
        .children(ssh)
        .children(cwd)
        .children(git)
        .children(pr)
        .children(docker)
        .child(el().grow(1.0))
        .children(ip)
        .children(percent("cpu", &icons::CPU, system.cpu))
        .children(ram)
        .children(battery)
        .children(clock)
}

/// What the address segment shows: the Tailscale address while connected, else the local one;
/// both with `both`. Each is masked unless `show`.
pub fn addresses(net: &Network, both: bool, show: bool) -> Vec<String> {
    let shown = |ip: &String| if show { ip.clone() } else { MASK.to_string() };
    match (&net.local, &net.tailscale) {
        (Some(local), Some(ts)) if both => vec![shown(local), shown(ts)],
        (_, Some(ts)) => vec![shown(ts)],
        (Some(local), None) => vec![shown(local)],
        (None, None) => Vec::new(),
    }
}

/// An IP address while the setting hides them.
pub(super) const MASK: &str = "•••.•••";

/// The address segment: a network icon while on Tailscale, a globe otherwise. A press copies
/// the address shown first, even while masked.
fn network(net: &Network, tailnet: Option<&Tailnet>, both: bool, show: bool) -> Option<El> {
    let mut shown = addresses(net, both, show);
    let tailnet = tailnet.map(tailnet_label);
    let copy = net.tailscale.clone().or_else(|| net.local.clone())?;
    let glyph = if net.tailscale.is_some() {
        &icons::NETWORK
    } else {
        &icons::GLOBE
    };
    let label = match &tailnet {
        Some(t) if net.tailscale.is_some() => format!("Tailscale address on {t}, click to copy"),
        _ if net.tailscale.is_some() => "Tailscale address, click to copy".into(),
        _ => "IP address, click to copy".into(),
    };
    shown.extend(tailnet);
    Some(
        row()
            .key("network")
            .h(20.0)
            .px(5.0)
            .gap(5.0)
            .radius(4.0)
            .center_y()
            .hover(color(p().hover))
            .label(label.clone())
            .help(label)
            .on_press(move |_: &mut State, tx: &mut rune::Tx| tx.copy(copy.clone()))
            .child(icon(glyph, 12.0).color(color(p().faint)).icon_stroke_scale(0.875))
            .child(value(&shown.join(" · "), p().faint)),
    )
}

/// The tailnet as the address segment names it: its name without the `.ts.net` suffix, and its
/// state when it is not connected.
pub fn tailnet_label(t: &Tailnet) -> String {
    let name = t.name.strip_suffix(".ts.net").unwrap_or(&t.name);
    let name = if name.is_empty() { "Tailscale" } else { name };
    if t.connected() {
        name.to_string()
    } else {
        format!("{name} {}", t.state_label())
    }
}

/// The branch's pull request: its number, then a mark for its checks. Only failing checks take
/// color; a merged or closed one stays faint.
fn pull_request(pr: Pr) -> El {
    let open = pr.state == pr::State::Open;
    let ink = if open { p().dim } else { p().faint };
    let mark = match pr.checks {
        _ if !open => None,
        Checks::None => None,
        Checks::Passing => Some((&icons::CIRCLE_CHECK, p().dim)),
        Checks::Pending => Some((&icons::CIRCLE_DASHED, p().faint)),
        Checks::Failing => Some((&icons::CIRCLE_X, p().warn)),
    };
    segment("pr", &icons::GIT_PULL_REQUEST, Tool::PullRequests, ink)
        .label(pr.summary())
        .help(pr.summary())
        .child(value(&format!("#{}", pr.number), ink))
        .children(mark.map(|(glyph, ink)| icon(glyph, 12.0).color(color(ink)).icon_stroke_scale(0.875)))
}

/// A part of the bar: an icon, then what the caller adds; a press opens `tool`.
fn segment(key: &'static str, glyph: &'static Icon, tool: Tool, ink: Rgb) -> El {
    row()
        .key(key)
        .h(20.0)
        .px(5.0)
        .gap(5.0)
        .radius(4.0)
        .center_y()
        .hover(color(p().hover))
        .on_press(move |s: &mut State| on_open_tool(s, tool))
        .child(icon(glyph, 12.0).color(color(ink)).icon_stroke_scale(0.875))
}

fn value(v: &str, ink: Rgb) -> El {
    text(v.to_string())
        .font(mono(11.0, 400.0))
        .color(color(ink))
        .max_lines(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_address_prefers_tailscale_and_masks_on_request() {
        let both = Network {
            local: Some("192.168.1.23".into()),
            tailscale: Some("100.101.7.42".into()),
        };
        assert_eq!(addresses(&both, false, true), ["100.101.7.42"]);
        assert_eq!(addresses(&both, true, true), ["192.168.1.23", "100.101.7.42"]);
        assert_eq!(addresses(&both, false, false), [MASK]);
        let local = Network {
            local: Some("10.0.0.5".into()),
            tailscale: None,
        };
        assert_eq!(addresses(&local, true, true), ["10.0.0.5"]);
        assert!(addresses(&Network::default(), true, true).is_empty());
    }

    #[test]
    fn the_tailnet_names_itself_and_says_when_it_is_not_connected() {
        let mut t = Tailnet {
            name: "corp.ts.net".into(),
            state: "Running".into(),
            ..Tailnet::default()
        };
        assert_eq!(tailnet_label(&t), "corp");
        t.state = "NeedsLogin".into();
        assert_eq!(tailnet_label(&t), "corp needs login");
        t.name.clear();
        t.state = "Stopped".into();
        assert_eq!(tailnet_label(&t), "Tailscale stopped");
    }
}
