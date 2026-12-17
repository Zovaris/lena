//! The status bar across the window's foot: where the active tab is on the left (the SSH host,
//! or the folder, git branch with its changes and worktree, which describe the local machine and
//! so hide on SSH) and running containers, the machine on the right (CPU, memory, battery,
//! clock). Each part opens its panel. Only SSH, changes and a low battery take color.

use rune::{El, Icon, el, icon, row, text};

use super::{BOTTOM, Tool, icons, mono, on_open_tool};
use crate::State;
use crate::probe::Battery;
use crate::tab::tilde;
use crate::theme::{Rgb, backdrop, color, p};

/// Below this a discharging battery shows in the warning color.
const LOW_BATTERY: u8 = 20;

pub fn view(s: &State) -> El {
    let place = &s.tabs[s.active].place;
    let system = &s.system;
    let local = place.ssh.is_none();
    let ssh = place
        .ssh
        .as_ref()
        .map(|host| segment("ssh", &icons::SERVER, Tool::System, p().ssh).child(value(host, p().ssh)));
    let cwd = place.cwd.as_deref().filter(|_| local).map(|cwd| {
        segment("cwd", &icons::FOLDER, Tool::Git, p().faint).shrink().child(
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
        segment("git", &icons::GIT_BRANCH, Tool::Git, p().dim)
            .child(value(&git.branch, p().dim))
            .children(changes)
            .children(worktree)
    });
    let docker = system
        .containers
        .map(|n| segment("docker", &icons::CONTAINER, Tool::Docker, p().faint).child(value(&n.to_string(), p().faint)));
    let percent = |key, glyph, v: Option<u8>| {
        v.map(|v| segment(key, glyph, Tool::System, p().faint).child(value(&format!("{v}%"), p().faint)))
    };
    let battery = system.battery.map(|Battery { percent, charging }| {
        let ink = if percent < LOW_BATTERY && !charging {
            p().warn
        } else {
            p().faint
        };
        segment("battery", &icons::BATTERY_MEDIUM, Tool::System, ink).child(value(&format!("{percent}%"), ink))
    });
    let clock = (!system.clock.is_empty())
        .then(|| segment("clock", &icons::CLOCK, Tool::System, p().faint).child(value(&system.clock, p().dim)));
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
        .children(docker)
        .child(el().grow(1.0))
        .children(percent("cpu", &icons::CPU, system.cpu))
        .children(percent("ram", &icons::MEMORY_STICK, system.ram))
        .children(battery)
        .children(clock)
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
