//! The status bar across the window's foot. Left of the gap is about the focused pane and
//! changes with focus: the SSH host, the folder, the branch, how many files changed, the pull
//! request and the command that runs long or failed. Right of the gap is about this Mac: an agent
//! waiting in any tab, running containers, the network rate, the local and Tailscale addresses,
//! CPU, memory, free disk, battery and the clock.
//!
//! Each part has its own switch in Settings → Status bar; the Minimal layout keeps only its own
//! few. A part with nothing to say takes no room. When the window is too narrow the parts leave in
//! the order [`Item::rank`] gives, right group first; nothing is cut in the middle. With
//! nothing to say at all, the bar takes no room. Only SSH,
//! changes, failures, a waiting agent and the warnings take color.
//!
//! While the context panel is open the bar leaves out what the panel already says: the branch,
//! the changes, the pull request, the containers, CPU, memory, battery and the addresses.
//!
//! A waiting agent shows here only while neither the sidebar nor the context panel is open, as
//! those already say it. In an SSH tab the bar names the host and leaves out this Mac's
//! readings (containers, network, addresses, CPU, memory, disk and battery), which would read as
//! the remote machine's.

use crate::chrome::tokens::{font, radius};
use std::time::{Duration, Instant};

use crate::chrome::Surface;
use rune::{El, Icon, el, icon, row, text};

use crate::State;
use crate::chrome::{BOTTOM, Tool, icons, mono, on_open_tool};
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

/// How long the "Copied" notice stays after an address is copied.
const COPIED_FOR: Duration = Duration::from_millis(1500);

/// A mono 12 character's advance, for measuring a part before it is laid out.
const CHAR_W: f32 = 7.2;

/// Space between the bar's items: 18 points between their contents, less their 4-point pads.
const GAP: f32 = 10.0;

/// What the bar takes besides its parts: its padding and a little room in the middle.
const FRAME_W: f32 = 8.0 + 8.0 + 16.0;

/// Whether the bar has nothing to say: every part is off or has nothing to show. The bar then
/// gives its height to the panes instead of drawing an empty band.
pub fn empty(s: &State) -> bool {
    parts(
        s,
        s.settings.bar_items(),
        crate::chrome::context::shown(s),
        Instant::now(),
    )
    .is_empty()
}

/// The status bar for a window `width` points wide.
pub fn view(s: &State, width: f32) -> El {
    let panel = crate::chrome::context::shown(s);
    bar(s, s.settings.bar_items(), width - FRAME_W, panel)
        .key("statusbar")
        .w_full()
        .h(BOTTOM)
        .surface()
        .border_sides([1.0, 0.0, 0.0, 0.0], color(p().line))
        // The first item's text starts 12 points in, the last ends 12 points short of the edge,
        // clear of the window's rounded corners.
        .pl(8.0)
        .pr(8.0)
}

/// The bar's parts in `items` that fit in `room` points, as a row with the gap between the two
/// groups. `panel` is true while the context panel shows, and the bar then leaves out what the
/// panel says.
pub fn bar(s: &State, items: Items, room: f32, panel: bool) -> El {
    let parts: Vec<Part> = parts(s, items, panel, Instant::now());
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

/// Whether the context panel also says what `item` shows, so the bar leaves it out while the
/// panel is open.
pub fn in_panel(item: Item) -> bool {
    matches!(
        item,
        Item::Branch
            | Item::Changes
            | Item::PullRequest
            | Item::Docker
            | Item::LocalIp
            | Item::TailscaleIp
            | Item::Cpu
            | Item::Memory
            | Item::Battery
    )
}

/// Whether `item` is a reading of this Mac, which an SSH tab leaves out.
pub fn of_this_mac(item: Item) -> bool {
    matches!(
        item,
        Item::Docker
            | Item::Network
            | Item::LocalIp
            | Item::TailscaleIp
            | Item::Cpu
            | Item::Memory
            | Item::Disk
            | Item::Battery
    )
}

/// Every part with something to say, in the bar's order; with `panel`, none the context panel
/// already says.
fn parts(s: &State, items: Items, panel: bool, now: Instant) -> Vec<Part> {
    let tab = &s.tabs[s.active];
    let place = &*crate::chrome::place::of(tab);
    let system = &s.system;
    let local = place.ssh.is_none();
    let on = |item| items.shows(item) && !(panel && in_panel(item)) && (local || !of_this_mac(item));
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
                    .font(mono(font::LABEL, 400.0))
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
        let said = crate::tn!("statusbar.changed", git.changed + git.untracked);
        let el = plain("changes")
            .label(crate::t!(
                "statusbar.changed-untracked",
                changed = git.changed,
                untracked = git.untracked
            ))
            .on_press(on_open_tool(Tool::GitView))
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
        && !s.sidebar
        && !panel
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
            .label(crate::t!("statusbar.network"))
            .child(value(&down, dim))
            .child(value(&up, faint));
        out.push(Part::new(Item::Network, el, true, &[&down, &up]));
    }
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
            crate::t!("statusbar.local-ip").into(),
        );
        out.push(Part::new(Item::LocalIp, el, true, &[&said]));
    }
    // Only while Tailscale is installed and connected.
    if let Some(ip) = net.tailscale.as_ref().filter(|_| on(Item::TailscaleIp)) {
        let about = match s.hosts.tailnet.as_ref().map(tailnet_label) {
            Some(t) => crate::t!("statusbar.tailscale-ip-on", tailnet = t),
            None => crate::t!("statusbar.tailscale-ip").into(),
        };
        let said = shown(ip);
        let el = address("tailscale-ip", &icons::NETWORK, said.clone(), ip.clone(), about);
        out.push(Part::new(Item::TailscaleIp, el, true, &[&said]));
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
        let said = crate::t!("statusbar.disk-free", size = gib(free));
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
            .on_press(on_open_tool(Tool::System))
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
        let name = name().unwrap_or_else(|| crate::t!("statusbar.command").into());
        let time = duration(took);
        let el = plain("command")
            .gap(6.0)
            .label(crate::t!("statusbar.running-for", command = name, time = time))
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
    let name = failed
        .command
        .clone()
        .unwrap_or_else(|| crate::t!("statusbar.command").into());
    let exit = crate::t!("statusbar.exit", code = failed.exit);
    let time = duration(failed.took);
    let red = p().ansi[1];
    let el = plain("command")
        .gap(6.0)
        .label(crate::t!("statusbar.failed", command = name, exit = exit, time = time))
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
    let name = a
        .agent
        .as_ref()
        .map_or(crate::t!("statusbar.agent"), |g| g.name.as_str());
    let mut said = crate::t!("statusbar.agent-waiting", agent = name);
    if let Some(at) = a.waiting_since {
        let took = now.saturating_duration_since(at);
        if took >= Duration::from_secs(60) {
            said = crate::t!("statusbar.agent-waiting-for", agent = name, time = duration(took));
        }
    }
    let el = plain("agent")
        .gap(6.0)
        .label(crate::t!("statusbar.go-to-tab", what = said))
        .on_press(crate::chrome::ask(crate::intent::Intent::FocusPane(i, id)))
        .child(el().w(7.0).h(7.0).radius(radius::pill(7.0)).fill(color(p().warn)))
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
    let label = crate::t!("statusbar.click-to-copy", what = about);
    plain(key)
        .gap(6.0)
        .label(label.clone())
        .help(label)
        .cursor(rune::Cursor::Pointer)
        .on_press(move |s: &mut State, tx: &mut rune::Tx| {
            tx.copy(copy.clone());
            s.notice = Some((crate::t!("statusbar.copied").into(), Instant::now() + COPIED_FOR));
        })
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
        crate::t!("statusbar.tailnet-state", name = name, state = t.state_label())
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
        Checks::Failing => Some((&icons::CIRCLE_X, p().ansi[1])),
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
        .radius(radius::SM)
        .center_y()
        .hover(color(p().hover))
}

/// A part of the bar: a 13-point icon, then what the caller adds; a press opens `tool`.
fn segment(key: &'static str, glyph: &'static Icon, tool: Option<Tool>, ink: Rgb) -> El {
    let el = plain(key)
        .gap(6.0)
        .child(icon(glyph, 13.0).color(color(ink)).icon_stroke_scale(0.875));
    match tool {
        Some(tool) => el.on_press(on_open_tool(tool)),
        None => el,
    }
}

/// Numbers, paths and branches in the bar: mono 12, so they do not jump.
fn value(v: &str, ink: Rgb) -> El {
    text(v.to_string())
        .font(mono(font::LABEL, 400.0))
        .color(color(ink))
        .max_lines(1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scenes::*;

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
        // Without the sidebar, which would already say the waiting agent.
        let bare = |s: &mut State| {
            all_scene(s);
            s.sidebar = false;
        };
        let rt = render(bare, 2000.0);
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
    fn the_sidebar_says_the_waiting_agent_in_place_of_the_bar() {
        let rt = render(all_scene, 2000.0);
        assert!(rt.presented("agent").is_none());
    }

    #[test]
    fn an_ssh_tab_names_the_host_and_leaves_out_this_macs_readings() {
        let rt = render(crate::scenes::ssh_scene, 2400.0);
        assert!(rt.presented("ssh").is_some());
        for key in [
            "docker",
            "network",
            "local-ip",
            "tailscale-ip",
            "cpu",
            "ram",
            "disk",
            "battery",
        ] {
            assert!(rt.presented(key).is_none(), "{key}");
        }
        assert!(rt.presented("clock").is_some());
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
