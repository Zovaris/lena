//! The window's tab-group commands: moving tabs between groups, renaming and closing a group.
//! The group model itself is in [`crate::groups`].

use rune::{PopupItem, PopupMenu, TextEdit, Tx};

use crate::State;
use crate::groups::{GroupId, Origin, Rename, shift};
use crate::tab::Tab;

/// Whether anything in tab `tab` runs besides an idle shell.
fn busy(tab: &Tab) -> bool {
    tab.panes.iter().any(|p| p.runs().is_some())
}

/// Asks, in a menu at `anchor`, before doing `then`, which ends something that runs; `title` says
/// what.
pub(crate) fn confirm_ending(
    tx: &mut Tx,
    anchor: String,
    title: String,
    then: impl FnOnce(&mut State, &mut Tx) + 'static,
) {
    let menu = PopupMenu::new().items([
        PopupItem::new("close", title),
        PopupItem::new("cancel", crate::t!("groups.cancel")),
    ]);
    tx.popup_menu(menu, anchor, move |s: &mut State, picked, tx| {
        if picked == Some("close") {
            then(s, tx);
        }
    });
}

impl State {
    /// The active tab's group.
    pub(crate) fn current_group(&self) -> GroupId {
        self.tabs[self.active].group.id
    }

    /// Moves tab `i` into group `to`: before tab `before` when given, else after the group's
    /// last tab. The active tab stays active.
    pub(crate) fn move_tab(&mut self, i: usize, to: GroupId, before: Option<usize>) {
        if i >= self.tabs.len() || self.groups.get(to).is_none() || before == Some(i) {
            return;
        }
        self.tabs[i].group.id = to;
        let before = before.or_else(|| {
            let last = (0..self.tabs.len())
                .rev()
                .find(|&t| t != i && self.tabs[t].group.id == to);
            last.map(|t| t + 1)
        });
        let map = shift(&mut self.tabs, i, before);
        self.active = map(self.active);
        self.hovered = None;
        self.groups.sync(&mut self.tabs);
    }

    /// Moves the active tab `by` places along the shown order, without wrapping. Next to a tab
    /// of another group it joins that group, on the far side of that tab.
    pub(crate) fn move_tab_by(&mut self, by: isize) {
        let order = self.order();
        let Some(at) = order.iter().position(|&i| i == self.active) else {
            return;
        };
        let Some(&target) = at.checked_add_signed(by).and_then(|t| order.get(t)) else {
            return;
        };
        let group = self.tabs[target].group.id;
        let before = if by < 0 { target } else { target + 1 };
        self.move_tab(self.active, group, Some(before));
    }

    /// Moves tab `i` into a new group named after its folder, right after its old one,
    /// and starts renaming it.
    pub(crate) fn move_to_new_group(&mut self, i: usize) {
        let old = self.tabs[i].group.id;
        let name = self.groups.fresh_name(&Origin::at(self.tabs[i].cwd()).name());
        let id = self.groups.add(name, None, Some(old));
        self.move_tab(i, id, None);
        self.start_rename(id);
    }

    /// Opens a tab in a new group, after the current group, and starts renaming the group.
    pub(crate) fn open_tab_in_new_group(&mut self) {
        let old = self.current_group();
        self.open_tab();
        let name = self.groups.fresh_name(crate::t!("groups.new-group"));
        let id = self.groups.add(name, None, Some(old));
        self.tabs[self.active].group.id = id;
        self.start_rename(id);
    }

    /// Shows the sidebar with group `id`'s name in a field, focused.
    pub(crate) fn start_rename(&mut self, id: GroupId) {
        let Some(group) = self.groups.get(id) else { return };
        let mut edit = TextEdit::new(group.name.clone());
        edit.anchor = 0;
        edit.focus = edit.text.len();
        edit.focused = true;
        self.groups.renaming = Some(Rename { id, edit, seen: false });
        self.sidebar = true;
        self.focus = false;
        if let Some(g) = self.groups.get_mut(id) {
            g.collapsed = false;
        }
    }

    /// Ends the rename, keeping the name typed when `keep`.
    pub(crate) fn finish_rename(&mut self, keep: bool) {
        if let Some(r) = self.groups.renaming.take()
            && keep
        {
            self.groups.rename(r.id, &r.edit.text);
        }
    }

    /// Makes pane `id` of tab `i` the focused one and the tab active.
    pub(crate) fn focus_pane(&mut self, i: usize, id: crate::panes::PaneId) {
        let Some(tab) = self.tabs.get_mut(i) else { return };
        if tab.pane(id).is_none() {
            return;
        }
        if tab.layout.hidden == Some(id) {
            tab.layout.hidden = None;
        }
        if tab.layout.zoomed && tab.layout.focus != id {
            tab.layout.zoomed = false;
        }
        tab.layout.focus = id;
        self.active = i;
    }

    /// Closes every tab in group `id`; the window quits when that was all of them.
    pub(crate) fn close_group(&mut self, id: GroupId, tx: &mut Tx) {
        let mine: Vec<usize> = (0..self.tabs.len()).filter(|&i| self.tabs[i].group.id == id).collect();
        for i in mine.into_iter().rev() {
            if !self.close(i) {
                self.ending = true;
                tx.quit();
                return;
            }
        }
        self.groups.sync(&mut self.tabs);
    }

    /// [`Self::close_group`], after asking when something runs in it.
    pub(crate) fn ask_close_group(&mut self, id: GroupId, tx: &mut Tx) {
        let mine: Vec<&Tab> = self.tabs.iter().filter(|t| t.group.id == id).collect();
        if !mine.iter().any(|t| busy(t)) {
            self.close_group(id, tx);
            return;
        }
        let n = mine.len();
        let title = crate::tn!("groups.close-running", n);
        confirm_ending(tx, format!("group-close-{id}"), title, move |s, tx| {
            s.close_group(id, tx)
        });
    }
}

/// Ends a rename whose field lost focus; true when it did.
pub(crate) fn end_rename(s: &mut State) -> bool {
    let Some(r) = &mut s.groups.renaming else { return false };
    if r.edit.focused {
        r.seen = true;
        return false;
    }
    if r.seen {
        s.finish_rename(true);
        return true;
    }
    false
}
