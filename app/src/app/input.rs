//! Keys, input-method text and mouse drags on the grid.

use ghostty_vt::key::Mods as VMods;
use ghostty_vt::mouse::{Action as MouseAction, Button as MouseButton};
use rune::{Drag, Ime, Key, KeyEvent, Phase, Tx};

use crate::actions::{self, Action};
use crate::app::*;
use crate::intent::{Intent, Intents};
use crate::panes::{Pane, Split};
use crate::picker::{Picker, Response};
use crate::selection::{Point, Selection, Unit};
use crate::theme::{self, cell_h, cell_w};
use crate::vt::{Handle, MouseInput};
use crate::{chrome, copymode, docker, find, gitview, keys, links, mux, passwords, picker, quick, sysmon};

pub(crate) fn on_key(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    // A key's result shows in the frame it lands: panels, tabs, splits and overlays don't
    // animate when the keyboard asks for them.
    tx.instant();
    if s.groups.renaming.is_some() && ev.key == Key::Escape {
        s.finish_rename(false);
        return true;
    }
    if let Key::Command(c) = ev.key
        && !ev.mods.ctrl
        && !ev.mods.alt
        && let Some(done) = window_shortcut(s, c, tx)
    {
        return done;
    }
    if s.settings_open() {
        return false;
    }
    // Toasts take Return and Escape only while the pointer holds them, so the terminal keeps
    // its keys.
    if s.toasts.held() && !ev.mods.cmd && !ev.mods.ctrl && !ev.mods.alt {
        match ev.key {
            Key::Escape => {
                s.toasts.dismiss_newest();
                return true;
            }
            Key::Enter => {
                if let Some(toast) = s.toasts.dismiss_newest() {
                    chrome::toast::go(s, &toast);
                }
                return true;
            }
            _ => {}
        }
    }
    if s.hub().is_some() {
        return chrome::hub::on_key(s, ev, tx);
    }
    if s.picker().is_some() {
        return on_picker_key(s, ev, tx);
    }
    if sysmon::focused(s) && sysmon::on_key(s, ev) {
        return true;
    }
    if docker::focused(s) && docker::on_key(s, ev, tx) {
        return true;
    }
    let tab = s.tabs[s.active].focused_mut();
    if let Some(hits) = tab.quick.take() {
        if let Key::Text(t) = &ev.key
            && !ev.mods.cmd
            && let Some((text, paste)) = quick::pick(&hits, t)
        {
            if paste && let Some(term) = &tab.term {
                term.paste(text.clone());
            }
            tx.copy(text);
            return true;
        }
        if actions::of(ev) == Some(Action::QuickSelect) {
            return true;
        }
    }
    if tab.copy.is_some() && !ev.mods.cmd {
        if let copymode::Outcome::Copy(text) = copymode::on_key(tab, ev) {
            tx.copy(text);
        }
        return true;
    }
    if let Some(Action::ScrollPage(pages)) = actions::of(ev)
        && tab.page(pages)
    {
        return true;
    }
    if tab.find.is_some() && !ev.mods.cmd {
        find::on_key(tab, ev);
        return true;
    }
    // The commit box keeps the editing keys a field has, ⌘ ones included.
    if let Some(git) = tab.git.as_deref_mut()
        && let Some(copy) = git.commit_key(ev)
    {
        if let Some(text) = copy {
            tx.copy(text);
        }
        return true;
    }
    // Shift+PageUp/PageDown scrolled above when they could; otherwise the program gets them.
    if let Some(action) = actions::of(ev).filter(|a| !matches!(a, Action::ScrollPage(_))) {
        return perform(s, action, tx);
    }
    let tab = s.tabs[s.active].focused_mut();
    if let Some(git) = &mut tab.git {
        let took = git.on_key(ev);
        gitview::serve(s, tx);
        return took;
    }
    match (&tab.term, keys::input(ev, tx.key_base())) {
        (Some(term), Some(input)) => {
            term.key(input);
            true
        }
        _ => false,
    }
}

/// Shortcuts that also work while the settings are open: ⌘, opens and closes them, ⌘+ and ⌘−
/// change the font size, ⌘0 resets it.
fn window_shortcut(s: &mut State, c: char, tx: &mut Tx) -> Option<bool> {
    match c {
        ',' if s.settings_open() => chrome::settings_view::close(s, tx),
        ',' => s.open_settings(),
        '=' | '+' => s.step_font_size(1.0),
        '-' | '_' => s.step_font_size(-1.0),
        '0' => s.set_font_size(theme::DEFAULT_SIZE),
        _ => return None,
    }
    Some(true)
}

/// A key while a picker is open: ⌘⇧P, ⌘⇧H and ⌘⇧K switch or close it, any other key stays in it.
fn on_picker_key(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if let Some(action @ (Action::Palette | Action::Connect | Action::PastePassword)) = actions::of(ev) {
        return perform(s, action, tx);
    }
    let Some(picker) = s.picker_mut() else { return false };
    let response = picker.on_key(ev);
    respond(s, response, tx);
    true
}

/// Dead keys and other compositions: the preedit is drawn at the cursor, the commit is typed.
pub(crate) fn on_ime(s: &mut State, ev: &Ime, _: &mut Tx) -> bool {
    if let Ime::Commit(text) = ev
        && s.hub().is_some()
    {
        chrome::hub::type_text(s, text);
        return true;
    }
    let tab = s.tabs[s.active].focused_mut();
    match ev {
        Ime::Preedit(text, ..) => tab.preedit.clone_from(text),
        Ime::Commit(text) => {
            tab.preedit.clear();
            if let crate::app::Overlay::Picker(picker) = &mut s.overlay {
                picker.type_text(text);
            } else if tab.find.is_some() {
                find::type_text(tab, text);
            } else if let Some(git) = &mut tab.git {
                git.type_text(text);
            } else if let Some(term) = &tab.term {
                term.text(text.clone());
            }
        }
        Ime::Disabled => tab.preedit.clear(),
        _ => return false,
    }
    true
}

/// The cell under a point in the grid's own points, clamped to the screen.
pub(crate) fn cell_at(tab: &Pane, x: f32, y: f32) -> Point {
    let col = (x / cell_w()).max(0.0) as u16;
    let row = (y / cell_h()).max(0.0) as u16;
    let last_row = (tab.rows.len() as u16).saturating_sub(1);
    (col.min(tab.cols.saturating_sub(1)), row.min(last_row))
}

/// Whether a press goes to the app as a mouse report: only while the app asked for reports,
/// and never with Shift held, which always selects locally.
pub(crate) fn reports_to_app(shift: bool, tracking: bool) -> bool {
    tracking && !shift
}

/// A press and drag on the grid, in the grid's own points: reported to the app when it asked
/// for mouse reports and Shift is up, otherwise a selection by cells, words (double click) or
/// lines (triple click).
pub(crate) fn on_drag(tab: &mut Pane, d: &Drag) {
    let at = cell_at(tab, d.x, d.y);
    let mods = d.press_mods();
    if d.phase == Phase::Down && mods.cmd {
        tab.pointer = Some(at);
        if let Some((_, link)) = tab.hovered() {
            tab.selection = None;
            tab.reporting = false;
            links::open(&link.uri);
            return;
        }
    }
    if d.phase == Phase::Down {
        tab.reporting = reports_to_app(mods.shift, tab.term.as_ref().is_some_and(Handle::mouse_tracking));
        tab.selection = (!tab.reporting).then(|| Selection::new(at, Unit::from_clicks(d.clicks)));
    }
    if tab.reporting {
        let action = match d.phase {
            Phase::Down => MouseAction::Press,
            Phase::Move => MouseAction::Motion,
            _ => MouseAction::Release,
        };
        let mut vmods = VMods::empty();
        vmods.set(VMods::CTRL, mods.ctrl);
        vmods.set(VMods::ALT, mods.alt);
        if let Some(term) = &tab.term {
            term.mouse(MouseInput {
                action,
                button: Some(MouseButton::Left),
                x: d.x,
                y: d.y,
                mods: vmods,
            });
        }
        return;
    }
    let Some(sel) = &mut tab.selection else { return };
    sel.head = at;
    // A click that slid over a cell or two of empty screen would otherwise leave a lone
    // highlighted square with nothing to copy.
    if d.phase != Phase::Down && d.phase != Phase::Move && (sel.is_empty() || blank(sel, &tab.lines)) {
        tab.selection = None;
    }
}

/// Whether `sel` covers only blank cells.
pub(crate) fn blank(sel: &Selection, lines: &[Vec<char>]) -> bool {
    sel.text_with(lines, |_, _| None).trim().is_empty()
}

/// Does what a picker's response asks. Picking a project opens it in a new tab; picking an
/// action closes the picker and runs it.
fn respond(s: &mut State, response: Response, tx: &mut Tx) {
    match response {
        Response::Keep => {}
        Response::Close => s.close_picker(),
        Response::Pick(picker::Pick::Kill(id)) => {
            // The picker stays open on the rest.
            if let Some(socket) = mux::active()
                && let Err(e) = mux::client::kill(socket, id)
            {
                eprintln!("lena: cannot end session {id}: {e}");
            }
        }
        Response::Pick(pick) => {
            s.close_picker();
            match pick {
                picker::Pick::Attach(id) => s.attach_tab(id),
                picker::Pick::Kill(_) => {}
                picker::Pick::Run(action) => {
                    perform(s, action, tx);
                }
                picker::Pick::Connect { argv, split: false } => s.open_tab_running(argv),
                picker::Pick::Connect { argv, split: true } => {
                    s.tabs[s.active].split_running(argv, Split::Right, s.wake.as_ref());
                    s.watch();
                }
                picker::Pick::Password { label, to } => passwords::paste(s, &label, to),
                picker::Pick::Group(tab, group) => match (s.tab_at(tab), group) {
                    (Some(i), Some(id)) => s.move_tab(i, id, None),
                    (Some(i), None) => s.move_to_new_group(i),
                    (None, _) => s.say(crate::t!("notice.tab-gone")),
                },
                picker::Pick::SendTo { agent, text } => crate::blocks::send::deliver(s, &agent, text),
            }
        }
    }
}

impl Intents for State {
    fn act(&mut self, action: Action, tx: &mut Tx) -> bool {
        perform(self, action, tx)
    }

    fn ask(&mut self, intent: Intent, tx: &mut Tx) {
        super::ask::ask(self, intent, tx);
    }

    fn picker(&mut self) -> Option<&mut Picker> {
        self.picker_mut()
    }

    fn close_picker(&mut self) {
        State::close_picker(self);
    }

    fn respond(&mut self, response: Response, tx: &mut Tx) {
        respond(self, response, tx);
    }
}
