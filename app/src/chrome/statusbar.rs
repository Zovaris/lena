//! The status bar across the window's foot. Left of the gap is about the focused pane and
//! changes with focus: the SSH host, the folder, the branch, how many files changed, the pull
//! request and the command that runs long or failed. Right of the gap is about this Mac: an agent
//! waiting in any tab, running containers, the network rate, the local and Tailscale addresses,
//! CPU, memory, free disk, battery and the clock, then the context panel's button.
//!
//! Each part has its own switch in Settings → Status bar; the Minimal layout keeps only its own
//! few. A part with nothing to say takes no room. When the window is too narrow the parts leave in
//! the order [`Item::rank`] gives, right group first; nothing is cut in the middle. Only SSH,
//! changes, failures, a waiting agent and the warnings take color.

use std::time::{Duration, Instant};

use super::Surface;
use rune::{El, Icon, el, icon, row, text};

use super::{BOTTOM, Tool, icons, mono, on_open_tool};
use crate::State;
use crate::hosts::tailscale::Tailnet;
use crate::pr::{self, Checks, Pr};
use crate::probe::Battery;
use crate::settings::{Item, Items, Layout};
use crate::tab::tilde;
use crate::theme::{Rgb, color, p};

/// Below this a discharging battery shows in the warning color.
pub(super) const LOW_BATTERY: u8 = 20;

/// A command shows in the bar once it has run this long.
const SLOW_COMMAND: Duration = Duration::from_secs(3);

/// A mono 12 character's advance, for measuring a part before it is laid out.
const CHAR_W: f32 = 7.2;

/// Space between the bar's items: 18 points between their contents, less their 4-point pads.
const GAP: f32 = 10.0;

/// What the bar takes besides its parts: its padding, the context panel's button and a little
/// room in the middle.
const FRAME_W: f32 = 8.0 + 12.0 + 22.0 + GAP + 16.0;

/// The status bar for a window `width` points wide.
pub fn view(s: &State, width: f32) -> El {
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
        .child(icon(&icons::PANEL_RIGHT, 13.0).color(color(if panel { p().fg } else { p().faint })));
    let toggle = if panel { toggle.fill(color(p().raised)) } else { toggle };
    bar(s, s.settings.bar_items(), width - FRAME_W, !panel)
        .key("statusbar")
        .w_full()
        .h(BOTTOM)
        .surface()
        .border_sides([1.0, 0.0, 0.0, 0.0], color(p().line))
        // The first item's text starts 12 points in, the last control ends 12 points short of
        // the edge, clear of the window's rounded corners.
        .pl(8.0)
        .pr(12.0)
        .child(toggle)
}

/// The bar's parts in `items` that fit in `room` points, as a row with the gap between the two
/// groups. `addresses` is false while the context panel lists them.
pub fn bar(s: &State, items: Items, room: f32, addresses: bool) -> El {
    let parts: Vec<Part> = parts(s, items, addresses, Instant::now());
    let widths: Vec<(Item, f32)> = parts.iter().map(|p| (p.item, p.w)).collect();
    let kept = fit(&widths, room);
    let mut left = Vec::new();
    let mut right = Vec::new();
    for part in parts.into_iter().filter(|p| kept.contains(&p.item)) {
        if part.item.left() {
            left.push(part.el);
        } else {
            right.push(part.el);
        }
    }
    row()
        .center_y()
        .gap(GAP)
        .children(left)
        .child(el().grow(1.0))
        .children(right)
}

/// The parts of `widths` (each with its measured width) that fit in `room` points with the gap
/// between them: the lowest rank leaves first, and the parts without a rank always stay.
pub fn fit(widths: &[(Item, f32)], room: f32) -> Vec<Item> {
    let mut kept: Vec<(Item, f32)> = widths.to_vec();
    let total =
        |kept: &[(Item, f32)]| kept.iter().map(|(_, w)| w).sum::<f32>() + GAP * kept.len().saturating_sub(1) as f32;
    while total(&kept) > room {
        let Some(at) = kept
            .iter()
            .enumerate()
            .filter_map(|(i, (item, _))| item.rank().map(|r| (i, r)))
            .min_by_key(|(_, r)| *r)
            .map(|(i, _)| i)
        else {
            break;
        };
        kept.remove(at);
    }
    kept.into_iter().map(|(item, _)| item).collect()
}

/// One part of the bar and its width before layout.
struct Part {
    item: Item,
    el: El,
    w: f32,
}

impl Part {
    /// A part whose content is an optional 13-point icon and `texts` in mono 12.
    fn new(item: Item, el: El, glyph: bool, texts: &[&str]) -> Part {
        let chars: usize = texts.iter().map(|t| t.chars().count()).sum();
        let gaps = texts.len().saturating_sub(1) + usize::from(glyph && !texts.is_empty());
        let w = 8.0 + if glyph { 13.0 } else { 0.0 } + chars as f32 * CHAR_W + gaps as f32 * 6.0;
        Part { item, el, w }
    }
}

/// Every part with something to say, in the bar's order.
fn parts(s: &State, items: Items, addresses: bool, now: Instant) -> Vec<Part> {
    let tab = &s.tabs[s.active];
    let place = &*super::place::of(tab);
    let system = &s.system;
    let on = |item| items.shows(item);
    let local = place.ssh.is_none();
    let (faint, dim) = (p().faint, p().dim);
    let mut out: Vec<Part> = Vec::new();

    if let Some(host) = place.ssh.as_ref().filter(|_| on(Item::Ssh)) {
        let el = segment("ssh", &icons::SERVER, None, p().ssh).child(value(host, p().ssh));
        out.push(Part::new(Item::Ssh, el, true, &[host]));
    }
    if let Some(cwd) = place.cwd.as_ref().filter(|_| local && on(Item::Folder)) {
        let path = tilde(cwd);
        let el = segment("cwd", &icons::FOLDER, Some(Tool::GitView), faint)
            .shrink()
            .child(
                text(path.clone())
                    .font(mono(12.0, 400.0))
                    .color(color(dim))
                    .truncate_head()
                    .shrink(),
            );
        out.push(Part::new(Item::Folder, el, true, &[&path]));
    }
    let git = place.git.as_ref().filter(|_| local);
    if let Some(git) = git.filter(|_| on(Item::Branch)) {
        let el = segment("git", &icons::GIT_BRANCH, Some(Tool::GitView), faint)
            .child(value(&git.branch, dim))
            .children(git.worktree.as_ref().map(|wt| value(wt, faint)));
        let mut texts = vec![git.branch.as_str()];
        texts.extend(git.worktree.as_deref());
        out.push(Part::new(Item::Branch, el, true, &texts));
    }
    if let Some(git) = git.filter(|g| on(Item::Changes) && g.changed + g.untracked > 0) {
        let said = format!("{} changed", git.changed + git.untracked);
        let el = plain("changes")
            .label(format!("{} changed, {} untracked", git.changed, git.untracked))
            .on_press(|s: &mut State| on_open_tool(s, Tool::GitView))
            .child(value(&said, p().warn));
        out.push(Part::new(Item::Changes, el, false, &[&said]));
    }
    if let Some(pr) = git.and_then(|g| g.pr).filter(|_| on(Item::PullRequest)) {
        let number = format!("#{}", pr.number);
        // The check mark is about as wide as two characters.
        out.push(Part::new(Item::PullRequest, pull_request(pr), true, &[&number, "  "]));
    }
    if on(Item::Command)
        && local
        && let Some(part) = command(tab, now)
    {
        out.push(part);
    }

    if on(Item::Agent)
        && let Some(part) = agent(s, now)
    {
        out.push(part);
    }
    // Docker shows while containers run; without docker, or with none running, it says nothing.
    if let Some(n) = system.containers.filter(|&n| n > 0 && on(Item::Docker)) {
        let n = n.to_string();
        let el = segment("docker", &icons::CONTAINER, Some(Tool::Docker), faint).child(value(&n, dim));
        out.push(Part::new(Item::Docker, el, true, &[&n]));
    }
    if let Some((down, up)) = system.rate.filter(|_| on(Item::Network)) {
        let (down, up) = (size(down), size(up));
        let el = segment("network", &icons::ARROW_DOWN_UP, Some(Tool::System), faint)
            .label("Network, down and up a second")
            .child(value(&down, dim))
            .child(value(&up, faint));
        out.push(Part::new(Item::Network, el, true, &[&down, &up]));
    }
    // The context panel lists both addresses; the bar does not say them twice.
    if addresses {
        let net = &system.network;
        let shown = |ip: &String| {
            if s.settings.show_ip {
                ip.clone()
            } else {
                MASK.to_string()
            }
        };
        if let Some(ip) = net.local.as_ref().filter(|_| on(Item::LocalIp)) {
            let said = shown(ip);
            let el = address(
                "local-ip",
                &icons::WIFI,
                said.clone(),
                ip.clone(),
                "Local IP address".into(),
            );
            out.push(Part::new(Item::LocalIp, el, true, &[&said]));
        }
        // Only while Tailscale is installed and connected.
        if let Some(ip) = net.tailscale.as_ref().filter(|_| on(Item::TailscaleIp)) {
            let about = match s.hosts.tailnet.as_ref().map(tailnet_label) {
                Some(t) => format!("Tailscale address on {t}"),
                None => "Tailscale address".into(),
            };
            let said = shown(ip);
            let el = address("tailscale-ip", &icons::NETWORK, said.clone(), ip.clone(), about);
            out.push(Part::new(Item::TailscaleIp, el, true, &[&said]));
        }
    }
    if let Some(v) = system.cpu.filter(|_| on(Item::Cpu)) {
        let said = format!("{v}%");
        let ink = if system.cpu_hot { p().warn } else { dim };
        let el = segment("cpu", &icons::CPU, Some(Tool::System), faint).child(value(&said, ink));
        out.push(Part::new(Item::Cpu, el, true, &[&said]));
    }
    if let Some(m) = system.ram.filter(|_| on(Item::Memory)) {
        let said = m.label();
        let el = segment("ram", &icons::MEMORY_STICK, Some(Tool::System), faint).child(value(&said, dim));
        out.push(Part::new(Item::Memory, el, true, &[&said]));
    }
    if let Some((free, total)) = system.disk.filter(|_| on(Item::Disk)) {
        let said = format!("{} free", gib(free));
        let ink = if free * 10 < total { p().warn } else { dim };
        let el = segment("disk", &icons::HARD_DRIVE, Some(Tool::System), faint).child(value(&said, ink));
        out.push(Part::new(Item::Disk, el, true, &[&said]));
    }
    // On mains and full, the battery has nothing to say.
    if let Some(Battery { percent, charging }) = system
        .battery
        .filter(|b| on(Item::Battery) && !(b.charging && b.percent >= 100))
    {
        let low = percent < LOW_BATTERY && !charging;
        let (glyph, ink) = if low { (p().warn, p().warn) } else { (faint, dim) };
        let said = format!("{percent}%");
        let el = segment("battery", &icons::BATTERY_MEDIUM, Some(Tool::System), glyph).child(value(&said, ink));
        out.push(Part::new(Item::Battery, el, true, &[&said]));
    }
    if on(Item::Clock) && !system.clock.is_empty() {
        let full = s.settings.layout == Layout::Full;
        let time = if full && !system.date.is_empty() {
            format!("{} {}", system.date, system.clock)
        } else {
            system.clock.clone()
        };
        let el = plain("clock")
            .on_press(|s: &mut State| on_open_tool(s, Tool::System))
            .child(value(&time, p().fg));
        out.push(Part::new(Item::Clock, el, false, &[&time]));
    }
    out
}

/// The focused pane's command: what runs, with a spinner and its time once it has run
/// [`SLOW_COMMAND`]; else the last one, when it failed, with its exit status.
fn command(tab: &crate::tab::Tab, now: Instant) -> Option<Part> {
    let a = tab.activity();
    let place = &tab.place;
    let name = || {
        place
            .command
            .as_deref()
            .and_then(crate::probe::short_command)
            .or_else(|| place.program.clone())
    };
    if a.running && a.agent.is_none() {
        let took = now.saturating_duration_since(a.since?);
        if took < SLOW_COMMAND {
            return None;
        }
        let name = name().unwrap_or_else(|| "command".into());
        let time = duration(took);
        let el = plain("command")
            .gap(6.0)
            .label(format!("{name} has run for {time}"))
            .child(
                icon(&icons::LOADER_CIRCLE, 13.0)
                    .color(color(p().faint))
                    .looping(rune::LoopSpec::rotation(1.0)),
            )
            .child(value(&name, p().dim))
            .child(value(&time, p().faint));
        return Some(Part::new(Item::Command, el, true, &[&name, &time]));
    }
    let failed = a.failed.as_ref()?;
    let name = failed.command.clone().unwrap_or_else(|| "command".into());
    let exit = format!("exit {}", failed.exit);
    let time = duration(failed.took);
    let red = p().ansi[1];
    let el = plain("command")
        .gap(6.0)
        .label(format!("{name} failed with {exit} after {time}"))
        .child(icon(&icons::CIRCLE_X, 13.0).color(color(red)).icon_stroke_scale(0.875))
        .child(value(&name, red))
        .child(value(&exit, red))
        .child(value(&time, p().faint));
    Some(Part::new(Item::Command, el, true, &[&name, &exit, &time]))
}

/// The first agent waiting for you in any tab, and for how long; a press goes to it.
fn agent(s: &State, now: Instant) -> Option<Part> {
    let (i, id, a) = s.tabs.iter().enumerate().find_map(|(i, t)| {
        t.panes
            .iter()
            .find(|p| p.activity().waiting && p.activity().agent.is_some())
            .map(|p| (i, p.id, p.activity()))
    })?;
    let name = a.agent.as_ref().map_or("agent", |g| g.name.as_str());
    let mut said = format!("{name} waiting");
    if let Some(at) = a.waiting_since {
        let took = now.saturating_duration_since(at);
        if took >= Duration::from_secs(60) {
            said = format!("{said} {}", duration(took));
        }
    }
    let el = plain("agent")
        .gap(6.0)
        .label(format!("{said}, go to its tab"))
        .on_press(move |s: &mut State| {
            if i < s.tabs.len() {
                s.active = i;
                s.tabs[i].layout.focus = id;
            }
        })
        .child(el().w(7.0).h(7.0).radius(3.5).fill(color(p().warn)))
        .child(value(&said, p().warn));
    // The dot is about as wide as a character.
    Some(Part::new(Item::Agent, el, false, &[&said, " "]))
}

/// The icon that stands for `item` in the settings.
pub fn glyph(item: Item) -> &'static Icon {
    match item {
        Item::Ssh => &icons::SERVER,
        Item::Folder => &icons::FOLDER,
        Item::Branch => &icons::GIT_BRANCH,
        Item::Changes => &icons::FILE_DIFF,
        Item::PullRequest => &icons::GIT_PULL_REQUEST,
        Item::Command => &icons::LOADER_CIRCLE,
        Item::Agent => &icons::SPARKLES,
        Item::Docker => &icons::CONTAINER,
        Item::Network => &icons::ARROW_DOWN_UP,
        Item::LocalIp => &icons::WIFI,
        Item::TailscaleIp => &icons::NETWORK,
        Item::Cpu => &icons::CPU,
        Item::Memory => &icons::MEMORY_STICK,
        Item::Disk => &icons::HARD_DRIVE,
        Item::Battery => &icons::BATTERY_MEDIUM,
        Item::Clock => &icons::HISTORY,
    }
}

/// A span of time in its largest unit: `42s`, `12m`, `2h5m`.
pub fn duration(d: Duration) -> String {
    let secs = d.as_secs();
    match secs {
        0..60 => format!("{secs}s"),
        60..3600 => format!("{}m", secs / 60),
        _ => format!("{}h{}m", secs / 3600, secs / 60 % 60),
    }
}

/// Bytes in their largest unit, short: `220K`, `1.6M`.
pub fn size(bytes: u64) -> String {
    let b = bytes as f64;
    match bytes {
        0..1_000 => format!("{bytes}B"),
        1_000..1_000_000 => format!("{:.0}K", b / 1e3),
        1_000_000..1_000_000_000 => format!("{:.1}M", b / 1e6),
        _ => format!("{:.1}G", b / 1e9),
    }
}

/// Bytes in whole GiB, as `312G`.
fn gib(bytes: u64) -> String {
    format!("{}G", bytes >> 30)
}

/// An IP address while the setting hides them.
pub(super) const MASK: &str = "•••.•••";

/// An address segment; a press copies the address, even while masked.
fn address(key: &'static str, glyph: &'static Icon, shown: String, copy: String, about: String) -> El {
    let label = format!("{about}, click to copy");
    plain(key)
        .gap(6.0)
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
    segment("pr", &icons::GIT_PULL_REQUEST, Some(Tool::PullRequests), p().faint)
        .label(pr.summary())
        .help(pr.summary())
        .child(value(&format!("#{}", pr.number), ink))
        .children(mark.map(|(glyph, ink)| icon(glyph, 12.0).color(color(ink)).icon_stroke_scale(0.875)))
}

/// A part's frame: 22 high, its content centred.
fn plain(key: &'static str) -> El {
    row()
        .key(key)
        .h(22.0)
        .px(4.0)
        .radius(4.0)
        .center_y()
        .hover(color(p().hover))
}

/// A part of the bar: a 13-point icon, then what the caller adds; a press opens `tool`.
fn segment(key: &'static str, glyph: &'static Icon, tool: Option<Tool>, ink: Rgb) -> El {
    let el = plain(key)
        .gap(6.0)
        .child(icon(glyph, 13.0).color(color(ink)).icon_stroke_scale(0.875));
    match tool {
        Some(tool) => el.on_press(move |s: &mut State| on_open_tool(s, tool)),
        None => el,
    }
}

/// Numbers, paths and branches in the bar: mono 12, so they do not jump.
fn value(v: &str, ink: Rgb) -> El {
    text(v.to_string())
        .font(mono(12.0, 400.0))
        .color(color(ink))
        .max_lines(1)
}

/// The snapshot scene with the default parts: the chrome scene with a pull request on the
/// active branch.
pub fn default_scene(s: &mut State) {
    crate::chrome_scene(s);
    if let Some(git) = &mut s.tabs[0].place.git {
        git.pr = Some(Pr {
            number: 212,
            state: pr::State::Open,
            checks: Checks::Passing,
        });
    }
}

/// The Minimal layout's bar: tabs on top, and only its own parts.
pub fn minimal_scene(s: &mut State) {
    default_scene(s);
    s.settings.layout = Layout::Minimal;
    s.sidebar = false;
}

/// Every part switched on in the Full layout's date, the last command failed; the narrow
/// window drops the lowest ranks.
pub fn all_scene(s: &mut State) {
    default_scene(s);
    s.settings.status_items = Items::ALL;
    s.settings.layout = Layout::Full;
    let mut a = s.tabs[0].activity().clone();
    a.failed = Some(crate::activity::Failed {
        command: Some("bun test".into()),
        exit: 1,
        took: Duration::from_secs(12),
    });
    s.tabs[0].set_activity(a);
}

/// Settings → Status bar over the chrome scene.
pub fn settings_scene(s: &mut State) {
    default_scene(s);
    s.modal = true;
    s.section = super::settings::Section::StatusBar;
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

    fn every(w: f32) -> Vec<(Item, f32)> {
        Item::ALL.iter().map(|i| (*i, w)).collect()
    }

    #[test]
    fn everything_stays_when_it_fits() {
        let all = every(50.0);
        let room = 16.0 * 50.0 + 15.0 * GAP;
        assert_eq!(fit(&all, room), Item::ALL.to_vec());
    }

    #[test]
    fn narrow_bars_drop_parts_in_rank_order() {
        let all = every(50.0);
        let one_less = 16.0 * 50.0 + 15.0 * GAP - 1.0;
        let kept = fit(&all, one_less);
        assert!(!kept.contains(&Item::Network), "the network rate leaves first");
        assert_eq!(kept.len(), 15);
        let kept = fit(&all, 10.0 * 50.0 + 9.0 * GAP);
        let gone: Vec<Item> = Item::ALL.into_iter().filter(|i| !kept.contains(i)).collect();
        assert_eq!(
            gone,
            [
                Item::Network,
                Item::LocalIp,
                Item::TailscaleIp,
                Item::Memory,
                Item::Disk,
                Item::Battery
            ],
            "ranks 1 to 6, in the bar's order"
        );
    }

    #[test]
    fn parts_without_a_rank_never_leave() {
        let kept = fit(&every(50.0), 0.0);
        assert_eq!(kept, [Item::Ssh, Item::Branch, Item::Command, Item::Agent, Item::Clock]);
    }

    #[test]
    fn absent_parts_take_no_room() {
        let some = [(Item::Folder, 200.0), (Item::Cpu, 40.0), (Item::Clock, 40.0)];
        assert_eq!(fit(&some, 280.0 + 2.0 * GAP).len(), 3);
        assert_eq!(fit(&some, 280.0), [Item::Folder, Item::Clock]);
    }

    #[test]
    fn durations_and_sizes_read_short() {
        assert_eq!(duration(Duration::from_secs(42)), "42s");
        assert_eq!(duration(Duration::from_secs(125)), "2m");
        assert_eq!(duration(Duration::from_secs(7500)), "2h5m");
        assert_eq!(size(220_000), "220K");
        assert_eq!(size(1_600_000), "1.6M");
        assert_eq!(size(12), "12B");
    }

    fn render(scene: fn(&mut State), w: f32) -> rune::Runtime<State> {
        let mut s = crate::init();
        scene(&mut s);
        let mut rt = rune::Runtime::new(s, crate::view, (w, 700.0), rune::Env::new(true, 1.0));
        rt.frame(0.0);
        rt
    }

    #[test]
    fn the_minimal_layout_keeps_only_its_parts() {
        let rt = render(minimal_scene, 1400.0);
        for key in ["cwd", "git", "agent", "clock"] {
            assert!(rt.presented(key).is_some(), "{key}");
        }
        for key in ["changes", "pr", "docker", "cpu", "ram", "local-ip", "battery"] {
            assert!(rt.presented(key).is_none(), "{key}");
        }
    }

    #[test]
    fn a_wide_bar_shows_every_part_with_something_to_say() {
        let rt = render(all_scene, 2000.0);
        for key in [
            "cwd",
            "git",
            "changes",
            "pr",
            "command",
            "agent",
            "docker",
            "network",
            "local-ip",
            "tailscale-ip",
            "cpu",
            "ram",
            "disk",
            "battery",
            "clock",
        ] {
            assert!(rt.presented(key).is_some(), "{key}");
        }
        assert!(rt.presented("ssh").is_none(), "only in a remote pane");
        let narrow = render(all_scene, 900.0);
        assert!(narrow.presented("network").is_none() && narrow.presented("clock").is_some());
    }

    #[test]
    fn a_full_battery_on_mains_says_nothing() {
        let rt = render(
            |s| {
                default_scene(s);
                s.system.battery = Some(Battery {
                    percent: 100,
                    charging: true,
                });
            },
            2000.0,
        );
        assert!(rt.presented("battery").is_none());
    }
}
