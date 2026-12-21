//! Running an action: the state change, then what it leaves for the window.

use rune::Tx;

use crate::actions::Action;
use crate::app::*;
use crate::panes::{self, Split};
use crate::picker::Picker;
use crate::settings::Key;
use crate::vt;
use crate::{chrome, copymode, find, groups, gutter, mux, picker, quick, sysmon};

impl State {
    /// Runs `action`; the outcome says what is left for the window to do.
    pub(crate) fn run(&mut self, action: Action) -> Outcome {
        let n = self.tabs.len();
        let tab = &mut self.tabs[self.active];
        match action {
            Action::NewTab => self.open_tab(),
            Action::NewGroup => self.open_tab_in_new_group(),
            Action::MoveToGroup => {
                let picker = Picker::groups(&self.groups, tab);
                self.open(Overlay::Picker(picker));
            }
            Action::RenameGroup => self.start_rename(self.current_group()),
            Action::CloseGroup => return Outcome::CloseGroup(self.current_group()),
            Action::ClosePane => {
                let focus = tab.layout.focus;
                if !tab.close_pane(focus) {
                    return if self.close(self.active) {
                        Outcome::Done
                    } else {
                        self.ending = true;
                        Outcome::Quit
                    };
                }
                self.watch();
            }
            // Tabs go by the order the sidebar and the top tabs show them.
            Action::NextTab => self.step_tab(1),
            Action::PrevTab => self.step_tab(-1),
            Action::GoToTab(i) => self.active = self.order()[i.min(n - 1)],
            Action::LastTab => self.active = self.order()[n - 1],
            Action::MoveTab(by) => self.move_tab_by(by),
            Action::ToggleSidebar => self.sidebar = !self.sidebar,
            Action::ContextPanel => chrome::context::toggle(self),
            Action::StatusBar => {
                self.settings.status_bar = !self.settings.status_bar;
                self.changed(&[Key::StatusBar]);
            }
            Action::FocusMode => {
                self.focus = !self.focus;
                self.lights = false;
                self.hovered = None;
            }
            Action::Settings => self.open_settings(),
            Action::Help => chrome::hub::toggle(self, chrome::hub::Page::Help),
            Action::RecentProjects => chrome::hub::toggle(self, chrome::hub::Page::Projects),
            Action::CheckUpdates => {
                self.open_settings();
                self.section = chrome::settings_view::Section::General;
                self.updater.check(self.wake.clone());
            }
            Action::Sessions => {
                let Some(socket) = mux::active() else {
                    return Outcome::Unhandled;
                };
                self.overlay = match mux::client::list(socket) {
                    Ok(list) => Overlay::Picker(Picker::sessions(list)),
                    Err(e) => {
                        eprintln!("lena: cannot list the sessions: {e}");
                        Overlay::None
                    }
                };
            }
            Action::DetachTab => {
                if mux::active().is_none() {
                    return Outcome::Unhandled;
                }
                // A shell that runs in this process cannot be left behind.
                if tab.panes.iter().any(|p| p.term.is_some() && p.session.is_none()) {
                    self.say(crate::t!("notice.shell-not-kept"));
                    return Outcome::Done;
                }
                if n == 1 {
                    return Outcome::Quit;
                }
                for term in tab.panes.iter().filter_map(|p| p.term.as_ref()) {
                    term.detach();
                }
                self.close(self.active);
            }
            Action::Find => find::open(tab.focused_mut()),
            Action::FindNext => find::step(tab.focused(), false),
            Action::FindPrev => find::step(tab.focused(), true),
            Action::Copy => {
                let pane = tab.focused();
                return pane.selected_text().map_or(Outcome::Unhandled, Outcome::Copy);
            }
            Action::Paste => return Outcome::Paste,
            Action::Split(split) => {
                tab.split(split, self.wake.as_ref());
                self.watch();
            }
            Action::Focus(dir) => {
                tab.layout.move_focus(dir);
            }
            Action::Resize(dir) => {
                tab.layout.resize(dir, panes::STEP);
            }
            Action::Zoom => {
                tab.layout.toggle_zoom();
            }
            Action::RotatePanes => {
                tab.layout.rotate();
            }
            Action::Drawer => {
                tab.toggle_drawer(self.wake.as_ref());
                self.watch();
            }
            Action::Tool(tool) => self.open_tool(tool, Split::Right),
            Action::Ports => sysmon::open_ports(self),
            Action::Palette | Action::Connect | Action::PastePassword => {
                let host = tab.place.ssh.clone();
                let kind = match action {
                    Action::Connect => picker::Kind::Hosts,
                    Action::PastePassword => picker::Kind::Passwords,
                    _ => picker::Kind::Palette,
                };
                self.overlay = match self.picker() {
                    Some(p) if p.kind == kind => Overlay::None,
                    _ => Overlay::Picker(match kind {
                        picker::Kind::Hosts => {
                            self.hosts.show(true);
                            Picker::hosts(&self.hosts, &self.ssh_tabs(), self.hosts.now())
                        }
                        picker::Kind::Passwords => Picker::passwords(&self.vault, host.as_deref(), self.focused_at()),
                        picker::Kind::Palette
                        | picker::Kind::Sessions
                        | picker::Kind::Groups
                        | picker::Kind::Agents => Picker::palette(),
                    }),
                };
            }
            Action::CopyMode => {
                let pane = tab.focused_mut();
                if pane.copy.is_some() {
                    copymode::close(pane);
                } else {
                    pane.quick = None;
                    copymode::open(pane);
                }
            }
            Action::QuickSelect => {
                let pane = tab.focused_mut();
                if pane.quick.take().is_none() {
                    copymode::close(pane);
                    quick::open(pane);
                }
            }
            Action::ScrollPage(pages) if !tab.focused_mut().page(pages) => return Outcome::Unhandled,
            Action::ScrollPage(_) => {}
            Action::ScrollToEdge(bottom) => {
                let pane = tab.focused_mut();
                let Some(term) = pane.term.as_ref().filter(|t| t.scrollable()) else {
                    return Outcome::Unhandled;
                };
                // Past the longest history the setting allows, so it lands on the edge.
                term.scroll(vt::Scroll::Lines(if bottom { 1 } else { -1 } * 2_000_000));
            }
            Action::PrevPrompt | Action::NextPrompt => {
                let pane = tab.focused_mut();
                if let Some(term) = pane.term.as_ref().filter(|t| t.scrollable()) {
                    let n = if action == Action::PrevPrompt { -1 } else { 1 };
                    term.scroll(vt::Scroll::Prompts(n));
                }
            }
            Action::SendToAgent => {
                if !crate::blocks::send::start(self) {
                    return Outcome::Unhandled;
                }
            }
            Action::CopyOutput | Action::CopyCommand | Action::Rerun | Action::PrevFailed | Action::NextFailed => {
                return gutter::act(tab.focused_mut(), action);
            }
            Action::Clear => {
                let pane = tab.focused_mut();
                pane.selection = None;
                if let Some(term) = &pane.term {
                    term.clear();
                }
            }
            Action::Send(bytes) => {
                let pane = tab.focused_mut();
                pane.selection = None;
                if let Some(term) = &pane.term {
                    term.text(bytes.into());
                }
            }
        }
        Outcome::Done
    }
}

/// What an action leaves for the window to do once the state has changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Done,
    /// The action did not apply, so the key goes on.
    Unhandled,
    /// The last tab closed.
    Quit,
    Copy(String),
    /// Paste the clipboard into the focused pane.
    Paste,
    /// Close this group, asking first when something runs in it.
    CloseGroup(groups::GroupId),
}

/// Runs `action` and does what it leaves for the window; false when it did not apply.
pub(crate) fn perform(s: &mut State, action: Action, tx: &mut Tx) -> bool {
    // Only an overlay opened with a click fades in; everything else an action changes (panels,
    // tabs, splits, zoom) lands at once, from a key or a click.
    if !opens_overlay(action) {
        tx.instant();
    }
    match s.run(action) {
        Outcome::Done => true,
        Outcome::Unhandled => false,
        Outcome::Quit => {
            tx.quit();
            true
        }
        Outcome::Copy(text) => {
            tx.copy(text);
            true
        }
        Outcome::CloseGroup(id) => {
            s.ask_close_group(id, tx);
            true
        }
        Outcome::Paste => {
            // The answer comes later, when another pane may have the focus.
            let at = s.focused_at();
            tx.read_clipboard(move |s: &mut State, content, _| {
                let Some(tab) = s.pane_at(at) else { return };
                if tab.find.is_some() {
                    find::type_text(tab, content.text());
                } else if let Some(git) = &mut tab.git {
                    git.type_text(content.text());
                } else if let Some(term) = &tab.term
                    && !content.text().is_empty()
                {
                    tab.selection = None;
                    term.paste(content.text().to_owned());
                }
            });
            true
        }
    }
}

/// Whether `action` opens an overlay, which may fade in when a click opened it.
fn opens_overlay(action: Action) -> bool {
    matches!(
        action,
        Action::Settings
            | Action::CheckUpdates
            | Action::Help
            | Action::RecentProjects
            | Action::Palette
            | Action::Connect
            | Action::PastePassword
            | Action::Sessions
    )
}
