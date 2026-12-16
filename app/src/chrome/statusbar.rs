//! The status bar: where the active tab is on the left (the SSH host, or the folder and git
//! branch, which describe the local machine and so hide on SSH), the machine on the right (foreground program, CPU, memory, battery, clock). Only SSH and a low
//! battery take color; everything else stays quiet.

use rune::{El, el, row, text};

use super::{BOTTOM, font};
use crate::State;
use crate::probe::Battery;
use crate::tab::tilde;
use crate::theme::{BAR, DIM, FAINT, FG, LINE, Rgb, SSH, WARN, color};

/// Below this a discharging battery shows in the warning color.
const LOW_BATTERY: u8 = 20;

pub fn view(s: &State) -> El {
    let place = &s.tabs[s.active].place;
    let system = &s.system;
    let ssh = place.ssh.as_ref().map(|host| {
        row()
            .key("ssh")
            .h(16.0)
            .px(6.0)
            .radius(4.0)
            .center_y()
            .fill(color(SSH).alpha(0.18))
            .child(text(format!("SSH {host}")).font(font(11.0, 500.0)).color(color(SSH)))
    });
    let local = place.ssh.is_none();
    let cwd = place.cwd.as_deref().filter(|_| local).map(|cwd| {
        text(tilde(cwd))
            .key("cwd")
            .font(font(11.5, 400.0))
            .color(color(DIM))
            .max_lines(1)
            .elide_head()
            .shrink()
    });
    let git = place.git.as_ref().filter(|_| local).map(|git| {
        let mark = if git.dirty { " *" } else { "" };
        reading("git", "", &format!("{}{mark}", git.branch), DIM)
    });
    let program = place
        .program
        .as_ref()
        .filter(|_| local)
        .map(|p| reading("program", "run", p, DIM));
    let percent = |key, label, v: Option<u8>| v.map(|v| reading(key, label, &format!("{v:>2}%"), DIM));
    let battery = system.battery.map(|Battery { percent, charging }| {
        let ink = if percent < LOW_BATTERY && !charging { WARN } else { DIM };
        let label = if charging { "bat+" } else { "bat" };
        reading("battery", label, &format!("{percent:>2}%"), ink)
    });
    let clock = (!system.clock.is_empty()).then(|| reading("clock", "", &system.clock, FG));
    row()
        .key("statusbar")
        .w_full()
        .h(BOTTOM)
        .fill(color(BAR))
        .border_sides([1.0, 0.0, 0.0, 0.0], color(LINE))
        .center_y()
        .px(10.0)
        .gap(14.0)
        .children(ssh)
        .children(cwd)
        .children(git)
        .child(el().grow(1.0))
        .children(program)
        .children(percent("cpu", "cpu", system.cpu))
        .children(percent("ram", "mem", system.ram))
        .children(battery)
        .children(clock)
}

/// A value with a faint label before it.
fn reading(key: &'static str, label: &str, value: &str, ink: Rgb) -> El {
    let label = (!label.is_empty()).then(|| text(label.to_string()).font(font(11.0, 400.0)).color(color(FAINT)));
    row().key(key).gap(5.0).center_y().children(label).child(
        text(value.to_string())
            .font(font(11.5, 400.0))
            .color(color(ink))
            .max_lines(1),
    )
}
