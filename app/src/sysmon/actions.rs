//! What the monitor does: starting and stopping the sampler, taking keys, ending processes.

use super::*;

/// What ends a process: asked politely, or forced.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Signal {
    Term,
    Kill,
}

impl Signal {
    fn flag(self) -> &'static str {
        match self {
            Signal::Term => "-TERM",
            Signal::Kill => "-KILL",
        }
    }
}

/// Whether the active tab shows a system pane: the only time the sampler runs.
pub fn visible(s: &State) -> bool {
    let tab = &s.tabs[s.active];
    let kind = PaneKind::Tool(Tool::System);
    tab.panes.iter().any(|p| p.kind == kind) && {
        let (rects, _) = tab.layout.layout([0.0, 0.0, 1000.0, 1000.0]);
        rects
            .iter()
            .any(|(id, _)| tab.pane(*id).is_some_and(|p| p.kind == kind))
    }
}

/// Starts or stops the sampler (and the ports' listing, on that page) as the pane shows or
/// hides, and takes their latest readings; true when there is something new to draw.
pub fn poll(s: &mut State) -> bool {
    // Scenes draw fixed readings; only the real app samples.
    let show = s.probing && s.wake.is_some() && visible(s);
    let m = &mut s.monitor;
    match (&m.sampler, show, &s.wake) {
        (None, true, Some(wake)) => match Sampler::start(wake.clone()) {
            Ok(sampler) => m.sampler = Some(sampler),
            Err(e) => eprintln!("lena: cannot start the system monitor: {e}"),
        },
        (Some(_), false, _) => m.sampler = None,
        _ => {}
    }
    let list = show && m.page == Page::Ports;
    match (&m.scanner, list, &s.wake) {
        (None, true, Some(wake)) => match Scanner::start(wake.clone()) {
            Ok(scanner) => m.scanner = Some(scanner),
            Err(e) => eprintln!("lena: cannot list the ports: {e}"),
        },
        (Some(_), false, _) => m.scanner = None,
        _ => {}
    }
    let mut changed = false;
    if let Some(listing) = m.scanner.as_ref().and_then(Scanner::latest) {
        m.ports = Some(listing);
        changed = true;
    }
    let Some(sample) = m.sampler.as_ref().and_then(Sampler::latest) else {
        return changed;
    };
    let shells: Vec<(usize, u32)> = s
        .tabs
        .iter()
        .enumerate()
        .flat_map(|(i, t)| t.pids().map(move |pid| (i, pid)))
        .collect();
    let running: std::collections::BTreeSet<u32> = sample.procs.iter().map(|p| p.pid).collect();
    let m = &mut s.monitor;
    m.push(sample, &shells);
    m.check_asked(Instant::now(), |pid| running.contains(&pid));
    true
}

/// Whether the focused pane is the system monitor, which takes the keys.
pub fn focused(s: &State) -> bool {
    s.tabs[s.active].focused().kind == PaneKind::Tool(Tool::System)
}

/// Shows the ports: on the monitor in this tab, opened beside the focused pane when there is
/// none, and focused.
pub fn open_ports(s: &mut State) {
    let kind = PaneKind::Tool(Tool::System);
    let tab = &s.tabs[s.active];
    match tab.panes.iter().find(|p| p.kind == kind).map(|p| p.id) {
        Some(id) => s.tabs[s.active].layout.focus = id,
        None => s.open_tool(Tool::System, Split::Right),
    }
    s.monitor.show(Page::Ports);
}

/// Switches the monitor between its strip and its rail, and remembers it.
pub fn toggle_layout(s: &mut State) {
    s.settings.system_layout = match s.settings.system_layout {
        SystemLayout::Strip => SystemLayout::Rail,
        SystemLayout::Rail => SystemLayout::Strip,
    };
    s.changed(&[crate::settings::Key::SystemLayout]);
}

/// Goes to the tab that started the selected process.
pub fn go_to_owner(s: &mut State) {
    if let Some(tab) = s.monitor.selected.and_then(|pid| s.monitor.owners.get(&pid).copied())
        && tab < s.tabs.len()
    {
        s.active = tab;
    }
}

/// A key in the focused monitor: typing filters, ↑ and ↓ select, Tab changes the order, Return
/// goes to the process's tab or opens the port, ⌘⌫ asks to end the selected process and Return
/// confirms, Escape cancels or clears the filter. ⌃P switches between processes and ports, ⌃L
/// between the strip and the rail. Other ⌘ shortcuts pass on.
pub fn on_key(s: &mut State, ev: &KeyEvent) -> bool {
    let m = &mut s.monitor;
    if m.confirm.is_some() {
        match ev.key {
            Key::Enter => {
                if let Some((pid, signal)) = m.confirmed(Instant::now()) {
                    end(pid, signal);
                }
            }
            Key::Escape => m.confirm = None,
            _ if ev.mods.cmd => return false,
            _ => {}
        }
        return true;
    }
    let control = |c: char| match &ev.key {
        Key::Command(k) => ev.mods.ctrl && !ev.mods.cmd && k.eq_ignore_ascii_case(&c),
        _ => false,
    };
    if control('l') {
        toggle_layout(s);
        return true;
    }
    if control('p') {
        let page = match m.page {
            Page::Processes => Page::Ports,
            Page::Ports => Page::Processes,
        };
        m.show(page);
        return true;
    }
    match &ev.key {
        Key::Backspace if ev.mods.cmd => m.ask_kill(),
        Key::Delete if !ev.mods.cmd => m.ask_kill(),
        _ if ev.mods.cmd || ev.mods.ctrl => return false,
        Key::Backspace if ev.mods.alt => m.filter.clear(),
        Key::Backspace => {
            m.filter.pop();
        }
        Key::Escape if !m.filter.is_empty() => m.filter.clear(),
        Key::Escape => {
            m.selected = None;
            m.port_selected = None;
        }
        Key::Up => m.step(-1),
        Key::Down => m.step(1),
        Key::Tab => m.next_sort(),
        Key::Enter => match m.page {
            Page::Processes => go_to_owner(s),
            Page::Ports => {
                if let Some(url) = m.selected_port().filter(|p| p.web()).map(Port::url) {
                    open(url);
                }
            }
        },
        Key::Text(t) if !ev.mods.alt => m.filter.extend(t.chars().filter(|c| !c.is_control())),
        _ => return false,
    }
    true
}

/// Opens `url` in the default browser, off the UI thread.
pub(super) fn open(url: String) {
    std::thread::spawn(move || {
        let _ = std::process::Command::new("open").arg(url).status();
    });
}

/// Sends process `pid` `signal`, off the UI thread.
pub(super) fn end(pid: u32, signal: Signal) {
    std::thread::spawn(move || {
        let _ = std::process::Command::new("kill")
            .args([signal.flag(), &pid.to_string()])
            .status();
    });
}
