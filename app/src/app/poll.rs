//! The window's lifecycle: setup, restoring and saving sessions, and each poll.

use std::time::Duration;

use rune::{Tx, Waker};

use crate::app::*;
use crate::panes::Pane;
use crate::probe::Probe;
use crate::settings::{self, Settings};
use crate::{chrome, docker, hosts, keymap, mux, notify, passwords, sysmon, update};

pub(crate) fn setup(s: &mut State, wake: Waker) {
    if s.probing {
        s.settings = Settings::load();
        s.config = settings::path();
        s.sidebar = !matches!(
            s.settings.layout,
            settings::Layout::Minimal | settings::Layout::TerminalOnly
        );
        s.focus = s.settings.layout == settings::Layout::TerminalOnly;
        for tab in &mut s.tabs {
            tab.scrollback = s.settings.scrollback;
        }
    }
    apply(&s.settings);
    // The shells start at the size the first frame gives them, so they don't redraw into
    // a grid that loses or gains a caption's rows right away.
    crate::theme::set_captions(s.captions_shown());
    if s.probing {
        let conflicts = keymap::install(&s.settings.keybinds);
        for c in &conflicts {
            eprintln!("lena: keybind: {}", c.message());
        }
        s.notice = match conflicts.as_slice() {
            [] => None,
            [one] => Some(one.message()),
            [first, rest @ ..] => Some(crate::t!(
                "notice.keybind-conflicts",
                first = first.message(),
                more = rest.len()
            )),
        }
        .map(|m| (m, std::time::Instant::now() + NOTICE_FOR));
    }
    if s.probing {
        s.fonts = crate::fonts::Fonts::default();
        s.fonts.check(&s.settings.font_family, &wake);
    }
    if s.probing && s.settings.persist_sessions {
        if mux::enable() {
            restore(s);
        } else {
            s.say(crate::t!("notice.shell-not-kept"));
        }
    }
    for tab in &mut s.tabs {
        tab.start(wake.clone());
    }
    if s.probing {
        match Probe::start(wake.clone()) {
            Ok(probe) => s.probe = Some(probe),
            Err(e) => eprintln!("lena: cannot start the status probe: {e}"),
        }
        notify::listen(wake.clone());
        s.hosts = hosts::Hosts::load(wake.clone());
        s.projects = crate::projects::Projects::load(wake.clone());
        s.vault = passwords::Vault::load();
        s.channels.push(Box::new(notify::System));
        s.updater = update::Updater::load();
        if s.settings.update_check {
            s.updater.check_daily(Some(wake.clone()));
        }
    }
    s.wake = Some(wake);
    s.watch();
}

/// The window went off screen (minimised, hidden or covered whole) or came back.
pub(crate) fn on_visibility(s: &mut State, shown: bool, _: &mut Tx) {
    if s.shown != shown {
        s.hosts.pause(!shown);
    }
    s.shown = shown;
    s.seen();
}

/// The window gained or lost focus.
pub(crate) fn on_focus(s: &mut State, focused: bool, _: &mut Tx) {
    s.window_focused = focused;
    s.seen();
}

/// The system reported a network change: the status bar's addresses are read again.
pub(crate) fn on_network_change(s: &mut State, _: rune::NetworkStatus, _: &mut Tx) {
    if let Some(probe) = &s.probe {
        probe.network_changed();
    }
}

/// Puts back the tabs and splits saved when the app last quit with its shells detached; each
/// pane attaches to its session when it starts.
fn restore(s: &mut State) {
    let Some(saved) = mux::layout::path()
        .and_then(|p| mux::layout::take(&p))
        .or_else(|| mux::layout::legacy_path().and_then(|p| mux::layout::take(&p)))
    else {
        return;
    };
    let size = s.tabs[0].requested.get();
    s.active = saved.active;
    let (saved_groups, members) = (saved.groups.clone(), saved.members());
    s.tabs = saved.into_tabs(size, s.settings.scrollback);
    s.groups.restore(saved_groups, &mut s.tabs, &members);
}

/// When the window closes: with sessions in the server, saves the layout and detaches from its
/// shells, unless the last tab closed on purpose, which ends them.
pub(crate) fn on_close(s: &mut State, _: &mut Tx) {
    let Some(socket) = mux::active() else { return };
    let panes = || s.tabs.iter().flat_map(|t| t.panes.iter());
    if s.ending {
        for id in panes().filter_map(|p| p.term.as_ref()?.session) {
            let _ = mux::client::kill(socket, id);
        }
        return;
    }
    for term in panes().filter_map(|p| p.term.as_ref()) {
        term.detach();
    }
    save_layout(s);
}

/// Saves the tabs and splits for the next launch to put back; false when it cannot.
pub(super) fn save_layout(s: &State) -> bool {
    let Some(path) = mux::layout::path() else { return false };
    let saved = mux::layout::Saved::of(&s.tabs, s.active).with_groups(&s.groups, &s.tabs);
    mux::layout::save(&path, &saved)
        .inspect_err(|e| eprintln!("lena: cannot save the layout: {e}"))
        .is_ok()
}

pub(crate) fn poll(s: &mut State, _: f64, tx: &mut Tx) -> bool {
    let floating = Floating::of(s);
    let mut changed = false;
    for tab in &mut s.tabs {
        changed |= tab.pump();
    }
    let mut fell_back = false;
    for pane in s.tabs.iter_mut().flat_map(|t| &mut t.panes) {
        fell_back |= std::mem::take(&mut pane.fell_back);
    }
    if fell_back {
        s.say(crate::t!("notice.shell-not-kept"));
        changed = true;
    }
    if s.tabs.iter().any(|t| t.panes.iter().any(Pane::exited)) {
        if let Some(i) = s.tabs.iter_mut().position(|t| !t.reap()) {
            s.close_or_quit(i, tx);
        }
        s.watch();
        changed = true;
    }
    if let Some(probe) = &s.probe {
        let items = s.settings.status_items;
        probe.want_rate(s.settings.status_bar && items.shows(settings::Item::Network));
    }
    if let Some(report) = s.probe.as_ref().and_then(Probe::latest) {
        for pane in s.tabs.iter_mut().flat_map(|t| t.panes.iter_mut()) {
            if let Some(place) = pane.pid().and_then(|pid| report.places.get(&pid)) {
                if let Some(host) = place.ssh.as_deref().filter(|_| place.ssh != pane.place.ssh) {
                    s.hosts.remember(host);
                }
                if pane.place != *place {
                    if let Some(cwd) = place.cwd.as_deref().filter(|_| place.cwd != pane.place.cwd) {
                        let root = crate::projects::root_of(cwd, place.git.as_ref());
                        s.projects.remember(&root, hosts::now());
                    }
                    pane.place = place.clone();
                    changed = true;
                }
            }
        }
        if s.system != report.system {
            s.system = report.system;
            changed = true;
        }
    }
    changed |= track(s);
    let now = std::time::Instant::now();
    if s.notice.as_ref().is_some_and(|(_, until)| now >= *until) {
        s.notice = None;
        changed = true;
    }
    // Wake when the next toast, notice or git view toast is due to go: nothing else may wake
    // an idle window, and they would stay on screen until something did.
    let due = [
        s.toasts.next_due(now),
        s.notice.as_ref().map(|(_, until)| until.saturating_duration_since(now)),
    ]
    .into_iter()
    .chain(
        s.tabs
            .iter()
            .flat_map(|t| &t.panes)
            .map(|p| p.git.as_ref().and_then(|g| g.toast_due())),
    )
    .flatten()
    .min();
    if let Some(due) = due {
        tx.wake_after(due + Duration::from_millis(10));
    }
    changed |= super::groups::end_rename(s) | s.groups.sync(&mut s.tabs);
    match s.updater.poll() {
        update::Poll::Same => {}
        update::Poll::Changed => changed = true,
        update::Poll::Installed => {
            super::restart::installed(s, tx);
            changed = true;
        }
    }
    changed |= super::restart::refresh(s);
    changed |= crate::blocks::send::poll(s);
    changed |= poll_fonts(s);
    changed |= sysmon::poll(s);
    changed |= docker::poll(s);
    let showing = (s.settings_open() && s.section == crate::chrome::settings_view::Section::SshHosts)
        || s.picker().is_some_and(|p| p.kind == crate::picker::Kind::Hosts);
    s.hosts.show(showing);
    changed |= s.hosts.poll();
    changed |= s.projects.poll();
    // The system materials behind the translucent chrome take the window's appearance, so a
    // dark palette under a light system would show a light material: the window follows the
    // palette's appearance instead.
    if s.scheme != Some(s.settings.appearance) {
        s.scheme = Some(s.settings.appearance);
        tx.set_color_scheme(match s.settings.appearance {
            crate::theme::Appearance::System => rune::ColorScheme::System,
            crate::theme::Appearance::Light => rune::ColorScheme::Light,
            crate::theme::Appearance::Dark => rune::ColorScheme::Dark,
        });
    }
    let title = s.tabs[s.active].title();
    if title != s.title {
        tx.set_title(title.clone());
        s.title = title;
    }
    // A commit no input caused mounts and unmounts at once: ask for motion when a toast, the
    // notice or the update banner comes or goes, so they slide and fade as when a click brings
    // them. Nothing else this poll changes lands any differently: the panes take their new size
    // at once whatever the commit asks.
    if Floating::of(s) != floating {
        tx.animated();
    }
    changed
}

/// What floats over the window and comes and goes on its own: the toasts, the notice, the
/// update banner and the git views' toasts.
#[derive(PartialEq)]
struct Floating {
    toasts: Vec<u64>,
    notice: bool,
    banner: bool,
    git: usize,
}

impl Floating {
    fn of(s: &State) -> Self {
        Self {
            toasts: s.toasts.items().iter().map(|t| t.id).collect(),
            notice: s.notice.is_some(),
            banner: crate::chrome::update_banner::shown(s),
            git: s
                .tabs
                .iter()
                .flat_map(|t| &t.panes)
                .filter(|p| p.git.as_ref().is_some_and(|g| g.toast.is_some()))
                .count(),
        }
    }
}

/// Updates each pane's activity, shows the notifications they ask for (a toast, or Notification
/// Center while the window lacks focus; see `notify::route`), and switches to the pane whose
/// notification was clicked; true when any activity or toast changed. A tab shows its focused
/// pane's activity.
pub(crate) fn track(s: &mut State) -> bool {
    let clicked = notify::take_clicks();
    if let Some((i, id)) = clicked.iter().rev().find_map(|pid| {
        s.tabs
            .iter()
            .enumerate()
            .find_map(|(i, t)| t.panes.iter().find(|p| p.pid() == Some(*pid)).map(|p| (i, p.id)))
    }) {
        s.active = i;
        s.tabs[i].layout.focus = id;
        notify::bring_to_front();
    }
    let now = std::time::Instant::now();
    let mut changed = !clicked.is_empty();
    // The app's own focus, read once when a notice comes; scenes and tests, with no channels,
    // go by the window's alone.
    let (window_focused, live) = (s.window_focused, !s.channels.is_empty());
    let mut focused = None;
    let (mode, sounds, long) = (s.settings.notify, s.settings.sounds, s.settings.long_command());
    let mut toasts = Vec::new();
    for (i, tab) in s.tabs.iter_mut().enumerate() {
        let focus = tab.layout.focus;
        let tab_id = tab.id;
        let title = tab.title();
        let zoomed = tab.layout.zoomed;
        let hidden = tab.layout.hidden;
        for pane in &mut tab.panes {
            let before = pane.activity().clone();
            let active = i == s.active && pane.id == focus;
            let visible = i == s.active && hidden != Some(pane.id) && (!zoomed || pane.id == focus);
            for notice in pane.track(active, long, now) {
                let focused = *focused.get_or_insert_with(|| window_focused && (!live || notify::app_focused()));
                match notify::route(mode, visible && s.shown, focused) {
                    notify::Route::None => {}
                    notify::Route::System => notify::post(&s.channels, &notice, pane.pid(), sounds),
                    notify::Route::InApp => {
                        // Scenes and tests have no channels, and stay silent.
                        if sounds && live {
                            crate::sound::play(crate::sound::Sound::of(notice.reason));
                        }
                        toasts.push(chrome::toast::Draft::of(
                            &notice,
                            title.clone(),
                            pane.pid(),
                            (tab_id, pane.id),
                        ));
                    }
                }
            }
            changed |= *pane.activity() != before;
            // An agent's time on screen ticks over by the minute.
            if let (Some(run), Some(then)) = (&pane.activity().run, s.tracked) {
                use crate::activity::short;
                changed |= short(run.elapsed(now)) != short(run.elapsed(then));
            }
        }
    }
    s.tracked = Some(now);
    changed |= !toasts.is_empty();
    for draft in toasts {
        s.toasts.push(draft, now);
    }
    changed | s.toasts.tick(now)
}

/// Lists the installed fonts once the Appearance settings show, and tells, once, that the
/// configured font is missing (the bundled one stands in for it).
fn poll_fonts(s: &mut State) -> bool {
    if let Some(wake) = &s.wake
        && s.settings_open()
        && s.section == crate::chrome::settings_view::Section::Appearance
    {
        s.fonts.want(wake);
    }
    let (changed, missing) = s.fonts.poll();
    let Some(family) = missing else {
        return changed;
    };
    eprintln!(
        "lena: the font {family} is not installed; using {}",
        crate::theme::FAMILY
    );
    s.notice = Some((
        crate::t!("notice.font-missing", family = family, fallback = crate::theme::FAMILY).to_string(),
        std::time::Instant::now() + NOTICE_FOR,
    ));
    true
}

/// How long a notice stays.
pub(super) const NOTICE_FOR: Duration = Duration::from_secs(8);
