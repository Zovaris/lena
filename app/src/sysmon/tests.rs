use super::*;
use crate::scenes::*;
use rune::Mods;

#[test]
fn the_ring_keeps_the_latest_values_oldest_first() {
    let mut r = Ring::new(3);
    assert_eq!((r.len(), r.last()), (0, None));
    for v in [1.0, 2.0] {
        r.push(v);
    }
    assert_eq!(r.iter().collect::<Vec<_>>(), [1.0, 2.0]);
    for v in [3.0, 4.0, 5.0] {
        r.push(v);
    }
    assert_eq!(r.iter().collect::<Vec<_>>(), [3.0, 4.0, 5.0]);
    assert_eq!((r.len(), r.capacity(), r.last(), r.max()), (3, 3, Some(5.0), 5.0));
}

#[test]
fn rates_divide_by_the_time_and_ignore_resets() {
    assert_eq!(rate(1_000, 3_000, 2.0), 1_000.0);
    assert_eq!(rate(1_000, 1_000, 1.0), 0.0);
    assert_eq!(rate(5_000, 100, 1.0), 0.0, "a counter that reset");
    assert_eq!(rate(0, 100, 0.0), 0.0, "no time passed");
    assert_eq!(rate(0, 1_500, 0.5), 3_000.0);
}

#[test]
fn pushing_samples_fills_the_history_and_the_rates() {
    let mut m = Monitor::default();
    let at = |at: f64, rx: u64| Sample {
        at,
        cpu: at as f32,
        cores: vec![1.0, 2.0],
        rx,
        tx: rx / 2,
        ..Sample::default()
    };
    m.push(at(0.0, 0), &[]);
    assert_eq!(m.rates, (0.0, 0.0));
    assert!(m.rx.is_none(), "no rate before a second sample");
    m.push(at(2.0, 4_000), &[]);
    assert_eq!(m.rates, (2_000.0, 1_000.0));
    assert_eq!(m.cpu.as_ref().unwrap().iter().collect::<Vec<_>>(), [0.0, 2.0]);
    assert_eq!(m.cores.len(), 2);
    for i in 0..100 {
        m.push(at(3.0 + f64::from(i), 4_000), &[]);
    }
    assert_eq!(m.cpu.as_ref().unwrap().len(), HISTORY);
    assert_eq!(m.rx.as_ref().unwrap().last(), Some(0.0));
}

fn table() -> Vec<Proc> {
    vec![
        proc(30, 1, "Safari", 5.0, 900),
        proc(12, 1, "zsh", 0.0, 5),
        proc(44, 12, "claude", 20.0, 400),
        proc(45, 44, "node", 20.0, 100),
        proc(7, 1, "safaribookmarksd", 0.1, 20),
    ]
}

fn pids(rows: &[&Proc]) -> Vec<u32> {
    rows.iter().map(|p| p.pid).collect()
}

#[test]
fn rows_sort_by_each_column_with_ties_by_pid() {
    let t = table();
    assert_eq!(pids(&rows(&t, "", Sort::Cpu)), [44, 45, 30, 7, 12]);
    assert_eq!(pids(&rows(&t, "", Sort::Mem)), [30, 44, 45, 7, 12]);
    assert_eq!(pids(&rows(&t, "", Sort::Pid)), [7, 12, 30, 44, 45]);
    assert_eq!(pids(&rows(&t, "", Sort::Name)), [44, 45, 30, 7, 12]);
}

#[test]
fn rows_filter_by_name_in_any_case_or_by_pid() {
    let t = table();
    assert_eq!(pids(&rows(&t, "SAFARI", Sort::Cpu)), [30, 7]);
    assert_eq!(pids(&rows(&t, " 4", Sort::Pid)), [44, 45]);
    assert!(rows(&t, "nothing", Sort::Cpu).is_empty());
}

#[test]
fn the_panes_processes_are_the_shells_and_what_they_started() {
    let t = table();
    let mut ours: Vec<(u32, usize)> = owners(&t, &[(3, 12)]).into_iter().collect();
    ours.sort_unstable();
    assert_eq!(ours, [(12, 3), (44, 3), (45, 3)]);
    assert!(owners::<usize>(&t, &[]).is_empty());
    let first: HashMap<u32, usize> = owners(&t, &[(1, 44), (0, 12)]);
    assert_eq!((first[&45], first[&12]), (1, 0), "the first root claims its processes");
}

fn key(key: Key, mods: Mods) -> KeyEvent {
    KeyEvent { key, mods }
}

#[test]
fn keys_filter_select_and_confirm_before_ending_a_process() {
    let mut s = crate::init();
    let tab = s.tabs[0].id;
    s.monitor.push(
        Sample {
            procs: table(),
            ..Sample::default()
        },
        &[(tab, 12)],
    );
    let none = Mods::default();
    let cmd = Mods {
        cmd: true,
        ..Mods::default()
    };
    assert!(on_key(&mut s, &key(Key::Text("sa".into()), none)));
    assert_eq!(s.monitor.filter, "sa");
    assert!(on_key(&mut s, &key(Key::Down, none)));
    assert_eq!(s.monitor.selected, Some(30));
    assert!(on_key(&mut s, &key(Key::Down, none)));
    assert_eq!(s.monitor.selected, Some(7));
    assert!(!on_key(&mut s, &key(Key::Text("t".into()), cmd)), "⌘ shortcuts pass on");
    assert!(on_key(&mut s, &key(Key::Backspace, cmd)));
    assert_eq!(
        s.monitor.confirm,
        Some(Ending {
            pid: 7,
            name: "safaribookmarksd".into(),
            force: false
        })
    );
    assert!(on_key(&mut s, &key(Key::Escape, none)));
    assert_eq!(s.monitor.confirm, None, "Escape cancels");
    assert!(on_key(&mut s, &key(Key::Escape, none)));
    assert!(s.monitor.filter.is_empty());
    assert!(on_key(&mut s, &key(Key::Tab, none)));
    assert_eq!(s.monitor.sort, Sort::Mem);
    assert_eq!(s.monitor.owners.get(&45), Some(&s.tabs[0].id));
}

#[test]
fn a_process_that_outlives_the_grace_is_offered_a_force_quit() {
    let mut m = Monitor::default();
    m.push(
        Sample {
            procs: table(),
            ..Sample::default()
        },
        &[],
    );
    let start = Instant::now();
    m.selected = Some(30);
    m.ask_kill();
    assert_eq!(m.confirmed(start), Some((30, Signal::Term)), "Return asks it to end");
    assert!(m.confirm.is_none());
    let alive = |pid| pid == 30;
    assert!(
        !m.check_asked(start + Duration::from_secs(2), alive),
        "still in its grace"
    );
    assert!(m.check_asked(start + GRACE, alive));
    let force = m.confirm.clone().unwrap();
    assert_eq!((force.pid, force.force), (30, true));
    assert_eq!(m.confirmed(start + GRACE), Some((30, Signal::Kill)), "Return forces it");
    assert!(m.asked.is_empty());

    m.selected = Some(44);
    m.ask_kill();
    m.confirmed(start);
    assert!(m.check_asked(start + GRACE, |_| false), "it ended: forgotten");
    assert!(m.asked.is_empty() && m.confirm.is_none());
}

#[test]
fn ports_select_and_ask_to_end_their_owner() {
    let mut s = crate::init();
    s.monitor = fixture(&[]);
    let none = Mods::default();
    let ctrl = Mods {
        ctrl: true,
        ..Mods::default()
    };
    assert!(on_key(&mut s, &key(Key::Command('p'), ctrl)));
    assert_eq!(s.monitor.page, Page::Ports);
    assert!(on_key(&mut s, &key(Key::Text("py".into()), none)));
    assert_eq!(s.monitor.port_rows().len(), 1);
    assert!(on_key(&mut s, &key(Key::Down, none)));
    assert_eq!(s.monitor.port_selected, Some((3820, ports::Proto::Tcp, 8000)));
    assert!(on_key(&mut s, &key(Key::Delete, none)));
    assert_eq!(s.monitor.confirm.as_ref().map(|e| e.pid), Some(3820));
    assert!(on_key(&mut s, &key(Key::Escape, none)));
    assert!(on_key(&mut s, &key(Key::Tab, none)));
    assert_eq!(s.monitor.port_sort, PortSort::Mem);
    assert!(on_key(&mut s, &key(Key::Command('p'), ctrl)));
    assert_eq!(s.monitor.page, Page::Processes);
    assert!(s.monitor.filter.is_empty(), "the filter belongs to its page");
}

#[test]
fn the_layout_switches_and_is_remembered() {
    let mut s = crate::init();
    let ctrl = Mods {
        ctrl: true,
        ..Mods::default()
    };
    assert_eq!(s.settings.system_layout, SystemLayout::Strip);
    assert!(on_key(&mut s, &key(Key::Command('l'), ctrl)));
    assert_eq!(s.settings.system_layout, SystemLayout::Rail);
    assert_eq!(
        s.settings.value(crate::settings::Key::SystemLayout).as_deref(),
        Some("rail")
    );
}

#[test]
fn the_fixture_has_a_minute_of_history() {
    let tabs: Vec<TabId> = FIXTURE_SHELLS.iter().map(|_| TabId::next()).collect();
    let m = fixture(&tabs);
    assert_eq!(m.cpu.as_ref().unwrap().len(), HISTORY);
    assert_eq!(m.cores.len(), 10);
    assert!(m.rates.0 > 0.0);
    assert_eq!(m.owners.get(&4190), Some(&tabs[3]), "rustc runs under cargo test's tab");
    assert_eq!(m.owners.get(&512), None);
}

#[test]
fn the_scenes_draw_the_strip_the_rail_and_the_ports() {
    let draw = |scene: fn(&mut State), w: f32| {
        let mut s = crate::init();
        scene(&mut s);
        let mut rt = rune::Runtime::new(s, crate::view, (w, 800.0), rune::Env::new(true, 1.0));
        rt.frame(0.0);
        rt
    };
    let a = draw(strip_scene, 1300.0);
    assert!(a.presented("system-strip").is_some() && a.presented("system-rail").is_none());
    assert!(a.presented("col-user").is_some(), "wide: the user column");
    assert!(a.presented("proc-4190").is_some());
    let b = draw(rail_scene, 1300.0);
    assert!(b.presented("system-rail").is_some() && b.presented("system-strip").is_none());
    let narrow = draw(rail_scene, 640.0);
    assert!(narrow.presented("system-strip").is_some(), "too narrow for the rail");
    let ports = draw(ports_scene, 1300.0);
    assert!(ports.presented("port-3820-TCP-8000").is_some());
    assert!(
        ports.presented("port-open-1077-5353").is_none(),
        "UDP has no page to open"
    );
}
