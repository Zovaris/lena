//! What the panel does: starting and stopping its threads, taking keys, running docker commands.

use super::*;

/// Whether the active tab shows a docker pane: the only time the threads run.
pub fn visible(s: &State) -> bool {
    let tab = &s.tabs[s.active];
    let kind = PaneKind::Tool(Tool::Docker);
    let (rects, _) = tab.layout.layout([0.0, 0.0, 1000.0, 1000.0]);
    rects
        .iter()
        .any(|(id, _)| tab.pane(*id).is_some_and(|p| p.kind == kind))
}

/// Starts or stops the threads as the pane shows or hides, and takes in what they found; true
/// when there is something new to draw.
pub fn poll(s: &mut State) -> bool {
    let show = s.probing && s.wake.is_some() && visible(s);
    let d = &mut s.docker;
    let mut changed = false;
    match (&d.worker, show) {
        (None, true) => {
            if let Some(wake) = &s.wake {
                d.worker = worker::Worker::start(wake.clone()).ok();
                d.here = s.tabs[s.active]
                    .panes
                    .iter()
                    .filter(|p| p.kind == PaneKind::Shell)
                    .find_map(|p| p.cwd().map(Path::to_path_buf));
            }
        }
        (Some(_), false) => {
            d.worker = None;
            d.tail = None;
            return false;
        }
        _ => {}
    }
    let Some(w) = &d.worker else { return false };
    for news in w.news() {
        changed = true;
        match news {
            worker::News::Brew(brew) => d.brew = brew,
            worker::News::Engine(e) => {
                if !matches!(e, Engine::Ready { .. }) {
                    d.containers.clear();
                    d.stats.clear();
                }
                d.engine = Some(e);
            }
            worker::News::Containers(cs) => d.set_containers(cs),
            worker::News::Stats(st) => d.stats = st,
            worker::News::Detail(det) => d.detail = Some(det),
            worker::News::Done(Ok(())) => d.note = None,
            worker::News::Done(Err(e)) => d.note = Some(e),
        }
    }
    // The selected container's logs and details follow the selection.
    let want = d
        .selected
        .clone()
        .filter(|_| matches!(d.engine, Some(Engine::Ready { .. })));
    if d.tail.as_ref().map(|t| &t.id) != want.as_ref() {
        d.tail = want.as_ref().and_then(|id| {
            s.wake
                .clone()
                .and_then(|wake| worker::Tail::start(id.clone(), wake).ok())
        });
        if let (Some(id), Some(w)) = (&want, &d.worker) {
            w.inspect(id.clone());
        }
    }
    if let Some(lines) = d.tail.as_ref().map(worker::Tail::lines)
        && !lines.is_empty()
    {
        d.push_logs(lines);
        changed = true;
    }
    changed
}

/// Whether the focused pane is the docker panel, which takes the keys.
pub fn focused(s: &State) -> bool {
    s.tabs[s.active].focused().kind == PaneKind::Tool(Tool::Docker)
}

/// The login shell's command line for `script`.
pub(super) fn login(script: String) -> Vec<String> {
    let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".into());
    vec![shell, "-lc".into(), script]
}

/// Runs `script` in a new pane under the panel, leaving a shell when it ends.
pub fn run_in_pane(s: &mut State, script: &str) {
    let argv = login(format!("{script}; exec \"$SHELL\" -l"));
    s.tabs[s.active].split_running(argv, Split::Down, s.wake.as_ref());
    s.watch();
}

/// Opens a shell in the selected container in a new pane.
pub fn shell(s: &mut State) {
    let Some(c) = s.docker.current().filter(|c| c.status.up()) else {
        return;
    };
    let argv = login(format!("exec docker exec -it {} sh", c.id));
    s.tabs[s.active].split_running(argv, Split::Down, s.wake.as_ref());
    s.watch();
}

/// Starts the engine: an app with `open -a`, Colima in a pane.
pub fn start_engine(s: &mut State, r: Runtime) {
    match r.app() {
        Some(app) => {
            let app = app.to_string();
            std::thread::spawn(move || {
                let _ = std::process::Command::new("open").args(["-a", &app]).status();
            });
            s.docker.note = Some(crate::t!("docker.doing.up", project = r.name()));
        }
        None => run_in_pane(s, &r.start()),
    }
}

/// Picks `r` among the engines to install, and gives the panel the keys.
pub fn choose(s: &mut State, r: Runtime) {
    s.docker.choice = Some(r);
    let tab = &mut s.tabs[s.active];
    if let Some(id) = tab
        .panes
        .iter()
        .find(|p| p.kind == PaneKind::Tool(Tool::Docker))
        .map(|p| p.id)
    {
        tab.layout.focus = id;
    }
}

/// Gets the picked engine: installs it with Homebrew in a new pane, or opens its website when
/// there is no Homebrew. Nothing while none is picked; installing takes the pick back, so a
/// second Return does not install it again.
pub fn get_engine(s: &mut State, tx: &mut Tx) {
    let Some(r) = s.docker.choice else { return };
    match s.docker.brew.clone() {
        Some(brew) => {
            s.docker.choice = None;
            // The login shell may not have Homebrew in its `PATH`.
            let brew = brew.display().to_string().replace('\'', r"'\''");
            run_in_pane(s, &r.install().replacen("brew", &format!("'{brew}'"), 1));
        }
        None => {
            let _ = tx.open_url(&format!("https://{}", r.site()));
        }
    }
}

/// Opens the selected container's first published port in the browser.
pub(super) fn open_port(d: &Docker, tx: &mut Tx) {
    if let Some(port) = d.current().and_then(|c| c.ports.iter().find_map(|p| p.open)) {
        let _ = tx.open_url(&format!("http://localhost:{port}"));
    }
}

pub fn act(s: &mut State, op: Option<Op>) {
    if let Some(op) = op {
        s.docker.run(op);
    }
}

/// A key in the focused panel. In the list: j/k or ↑/↓ select, `s` starts or stops, `r`
/// restarts, Return opens a shell, `l` and `i` switch between logs and details, `/` searches
/// the logs, `o` opens the first port, `U` and `D` bring the compose project up and down,
/// `x` removes (`D` and `x` ask first). Without an engine, `r` checks again and Return starts
/// the one installed; with none installed, ↑/↓ pick one and Return gets it. Other ⌘ shortcuts pass on.
pub fn on_key(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let d = &mut s.docker;
    if d.confirm.is_some() {
        match ev.key {
            Key::Enter => {
                let op = d.confirmed();
                act(s, op);
            }
            Key::Escape => d.confirm = None,
            _ if ev.mods.cmd => return false,
            _ => {}
        }
        return true;
    }
    if d.searching {
        match &ev.key {
            _ if ev.mods.cmd || ev.mods.ctrl => return false,
            Key::Escape => {
                d.search.clear();
                d.searching = false;
                d.refilter();
            }
            Key::Enter => d.searching = false,
            Key::Backspace => {
                d.search.pop();
                d.refilter();
            }
            Key::Text(t) => {
                d.search.extend(t.chars().filter(|c| !c.is_control()));
                d.refilter();
            }
            _ => {}
        }
        return true;
    }
    let ready = matches!(d.engine, Some(Engine::Ready { .. }));
    if !ready {
        match (&ev.key, &d.engine) {
            (_, _) if ev.mods.cmd || ev.mods.ctrl => return false,
            (Key::Text(t), _) if t == "r" => d.check_again(),
            (Key::Enter, Some(Engine::Stopped { runtime: Some(r), .. })) => {
                let r = *r;
                start_engine(s, r);
            }
            (Key::Up, _) if d.offers_engines() => d.step_choice(-1),
            (Key::Down, _) if d.offers_engines() => d.step_choice(1),
            (Key::Text(t), _) if t == "k" && d.offers_engines() => d.step_choice(-1),
            (Key::Text(t), _) if t == "j" && d.offers_engines() => d.step_choice(1),
            (Key::Enter, _) if d.offers_engines() => get_engine(s, tx),
            _ => return false,
        }
        return true;
    }
    match &ev.key {
        Key::Backspace if ev.mods.cmd => ask_remove(d),
        _ if ev.mods.cmd || ev.mods.ctrl => return false,
        Key::Up => d.step(-1),
        Key::Down => d.step(1),
        Key::Enter => shell(s),
        Key::Escape if !d.search.is_empty() => {
            d.search.clear();
            d.refilter();
        }
        Key::Tab => {
            d.pane = match d.pane {
                Pane::Logs => Pane::Details,
                Pane::Details => Pane::Logs,
            }
        }
        Key::Text(t) => match t.as_str() {
            "j" => d.step(1),
            "k" => d.step(-1),
            "s" => {
                let op = d.toggle_op();
                act(s, op);
            }
            "r" => {
                let op = d.current().map(|c| Op::Restart(c.id.clone()));
                act(s, op);
            }
            "U" => {
                let op = d.up_op();
                act(s, op);
            }
            "D" => {
                d.confirm = d
                    .current()
                    .and_then(|c| c.project.clone())
                    .map(|project| Confirm::Down { project });
            }
            "x" => ask_remove(d),
            "l" => d.pane = Pane::Logs,
            "i" => d.pane = Pane::Details,
            "o" => open_port(d, tx),
            "/" => {
                d.pane = Pane::Logs;
                d.searching = true;
            }
            _ => return false,
        },
        _ => return false,
    }
    true
}

pub(super) fn ask_remove(d: &mut Docker) {
    d.confirm = d.current().map(|c| Confirm::Remove {
        id: c.id.clone(),
        name: c.name.clone(),
    });
}
