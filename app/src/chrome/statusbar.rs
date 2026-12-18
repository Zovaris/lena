//! The status bar across the window's foot: where the active tab is on the left (the SSH host,
//! or the folder, the git branch and worktree, how many files changed, the pull request, which
//! describe the local machine and so hide on SSH) and running containers; the machine on the
//! right (local and Tailscale addresses, CPU, memory as used/installed, battery, clock), then the
//! context panel's button. Each part has its own switch in Settings → Status bar, and opens its
//! panel on a press but the addresses, which copy themselves. A part with nothing to say (no
//! docker, no containers, Tailscale not connected) is left out. Only SSH, changes, failing checks
//! and a low battery take color. The Full layout adds the date; while the context panel is open
//! it lists the addresses, so the bar leaves them out.

use rune::{El, Icon, el, icon, row, text};

use super::{BOTTOM, Tool, icons, mono, on_open_tool};
use crate::State;
use crate::hosts::tailscale::Tailnet;
use crate::pr::{self, Checks, Pr};
use crate::probe::Battery;
use crate::settings::{Item, Layout};
use crate::tab::tilde;
use crate::theme::{Rgb, backdrop, color, p};

/// Below this a discharging battery shows in the warning color.
pub(super) const LOW_BATTERY: u8 = 20;

pub fn view(s: &State) -> El {
    let place = &*super::place::of(&s.tabs[s.active]);
    let system = &s.system;
    let items = s.settings.status_items;
    let on = |item| items.shows(item);
    let local = place.ssh.is_none();
    let (faint, dim) = (p().faint, p().dim);
    let mut left: Vec<El> = Vec::new();
    if on(Item::Folder) {
        if let Some(host) = &place.ssh {
            left.push(segment("ssh", &icons::SERVER, Tool::System, p().ssh).child(value(host, p().ssh)));
        } else if let Some(cwd) = &place.cwd {
            left.push(
                segment("cwd", &icons::FOLDER, Tool::GitView, faint).shrink().child(
                    text(tilde(cwd))
                        .font(mono(12.0, 400.0))
                        .color(color(dim))
                        .truncate_head()
                        .shrink(),
                ),
            );
        }
    }
    if let Some(git) = place.git.as_ref().filter(|_| local && on(Item::Git)) {
        let worktree = git.worktree.as_ref().map(|wt| value(wt, faint));
        left.push(
            segment("git", &icons::GIT_BRANCH, Tool::GitView, faint)
                .child(value(&git.branch, dim))
                .children(worktree),
        );
        let changed = git.changed + git.untracked;
        if changed > 0 {
            left.push(
                row()
                    .key("changes")
                    .h(22.0)
                    .px(4.0)
                    .radius(4.0)
                    .center_y()
                    .hover(color(p().hover))
                    .label(format!("{} changed, {} untracked", git.changed, git.untracked))
                    .on_press(|s: &mut State| on_open_tool(s, Tool::GitView))
                    .child(value(&format!("{changed} changed"), p().warn)),
            );
        }
    }
    if let Some(pr) = place
        .git
        .as_ref()
        .filter(|_| local && on(Item::PullRequest))
        .and_then(|g| g.pr)
    {
        left.push(pull_request(pr));
    }
    // Docker shows while containers run; without docker, or with none running, it says nothing.
    if let Some(n) = system.containers.filter(|&n| n > 0 && on(Item::Docker)) {
        left.push(segment("docker", &icons::CONTAINER, Tool::Docker, faint).child(value(&n.to_string(), dim)));
    }
    let mut right: Vec<El> = Vec::new();
    // The context panel lists both addresses; the bar does not say them twice.
    if !super::context::shown(s) {
        let net = &system.network;
        let shown = |ip: &String| {
            if s.settings.show_ip {
                ip.clone()
            } else {
                MASK.to_string()
            }
        };
        if let Some(ip) = net.local.as_ref().filter(|_| on(Item::LocalIp)) {
            right.push(address(
                "local-ip",
                &icons::GLOBE,
                shown(ip),
                ip.clone(),
                "Local IP address".into(),
            ));
        }
        // Only while Tailscale is installed and connected.
        if let Some(ip) = net.tailscale.as_ref().filter(|_| on(Item::TailscaleIp)) {
            let about = match s.hosts.tailnet.as_ref().map(tailnet_label) {
                Some(t) => format!("Tailscale address on {t}"),
                None => "Tailscale address".into(),
            };
            right.push(address("tailscale-ip", &icons::NETWORK, shown(ip), ip.clone(), about));
        }
    }
    if let Some(v) = system.cpu.filter(|_| on(Item::Cpu)) {
        right.push(segment("cpu", &icons::CPU, Tool::System, faint).child(value(&format!("{v}%"), dim)));
    }
    if let Some(m) = system.ram.filter(|_| on(Item::Memory)) {
        right.push(segment("ram", &icons::MEMORY_STICK, Tool::System, faint).child(value(&m.label(), dim)));
    }
    if let Some(Battery { percent, charging }) = system.battery.filter(|_| on(Item::Battery)) {
        let low = percent < LOW_BATTERY && !charging;
        let (glyph, text) = if low { (p().warn, p().warn) } else { (faint, dim) };
        right.push(
            segment("battery", &icons::BATTERY_MEDIUM, Tool::System, glyph).child(value(&format!("{percent}%"), text)),
        );
    }
    if on(Item::Clock) && !system.clock.is_empty() {
        let full = s.settings.layout == Layout::Full;
        let time = if full && !system.date.is_empty() {
            format!("{} {}", system.date, system.clock)
        } else {
            system.clock.clone()
        };
        right.push(
            row()
                .key("clock")
                .h(22.0)
                .px(4.0)
                .radius(4.0)
                .center_y()
                .hover(color(p().hover))
                .on_press(|s: &mut State| on_open_tool(s, Tool::System))
                .child(value(&time, p().fg)),
        );
    }
    let panel = super::context::shown(s);
    let toggle = el()
        .key("context-toggle")
        .w(22.0)
        .h(22.0)
        .radius(4.0)
        .center()
        .hover(color(p().hover))
        .label("Context panel (⇧⌘B)")
        .help("Context panel (⇧⌘B)")
        .on_press(super::context::toggle)
        .child(icon(&icons::PANEL_RIGHT, 13.0).color(color(if panel { p().fg } else { faint })));
    let toggle = if panel { toggle.fill(color(p().raised)) } else { toggle };
    row()
        .key("statusbar")
        .w_full()
        .h(BOTTOM)
        .fill(backdrop(p().bar))
        .border_sides([1.0, 0.0, 0.0, 0.0], color(p().line))
        .center_y()
        // The first item's text starts 12 points in, the last control ends 12 points short of
        // the edge, clear of the window's rounded corners.
        .pl(8.0)
        .pr(12.0)
        .gap(GAP)
        .children(left)
        .child(el().grow(1.0))
        .children(right)
        .child(toggle)
}

/// Space between the bar's items: 18 points between their contents, less their 4-point pads.
const GAP: f32 = 10.0;

/// An IP address while the setting hides them.
pub(super) const MASK: &str = "•••.•••";

/// An address segment; a press copies the address, even while masked.
fn address(key: &'static str, glyph: &'static Icon, shown: String, copy: String, about: String) -> El {
    let label = format!("{about}, click to copy");
    row()
        .key(key)
        .h(22.0)
        .px(4.0)
        .gap(6.0)
        .radius(4.0)
        .center_y()
        .hover(color(p().hover))
        .label(label.clone())
        .help(label)
        .on_press(move |_: &mut State, tx: &mut rune::Tx| tx.copy(copy.clone()))
        .child(icon(glyph, 13.0).color(color(p().faint)).icon_stroke_scale(0.875))
        .child(value(&shown, p().dim))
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

/// The branch's pull request: its number, then a mark for its checks: passing in green,
/// failing in the warning color. A merged or closed one stays faint.
fn pull_request(pr: Pr) -> El {
    let open = pr.state == pr::State::Open;
    let ink = if open { p().dim } else { p().faint };
    let mark = match pr.checks {
        _ if !open => None,
        Checks::None => None,
        Checks::Passing => Some((&icons::CIRCLE_CHECK, p().green)),
        Checks::Pending => Some((&icons::CIRCLE_DASHED, p().faint)),
        Checks::Failing => Some((&icons::CIRCLE_X, p().warn)),
    };
    segment("pr", &icons::GIT_PULL_REQUEST, Tool::PullRequests, p().faint)
        .label(pr.summary())
        .help(pr.summary())
        .child(value(&format!("#{}", pr.number), ink))
        .children(mark.map(|(glyph, ink)| icon(glyph, 12.0).color(color(ink)).icon_stroke_scale(0.875)))
}

/// A part of the bar: a 13-point icon, then what the caller adds; a press opens `tool`.
fn segment(key: &'static str, glyph: &'static Icon, tool: Tool, ink: Rgb) -> El {
    row()
        .key(key)
        .h(22.0)
        .px(4.0)
        .gap(6.0)
        .radius(4.0)
        .center_y()
        .hover(color(p().hover))
        .on_press(move |s: &mut State| on_open_tool(s, tool))
        .child(icon(glyph, 13.0).color(color(ink)).icon_stroke_scale(0.875))
}

/// Numbers, paths and branches in the bar: mono 12, so they do not jump.
fn value(v: &str, ink: Rgb) -> El {
    text(v.to_string())
        .font(mono(12.0, 400.0))
        .color(color(ink))
        .max_lines(1)
}

#[cfg(test)]
mod tests {
    use super::*;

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
