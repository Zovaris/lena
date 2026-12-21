//! The view's keys: one handler per view and the commit box.

use rune::{Key, KeyEvent};

use super::*;

/// The ⌘ keys a text field keeps for itself rather than passing on as app shortcuts.
fn editing_shortcut(ev: &KeyEvent) -> bool {
    match &ev.key {
        Key::Left | Key::Right | Key::Up | Key::Down | Key::Backspace | Key::Delete => true,
        Key::Command(c) => matches!(c.to_ascii_lowercase(), 'a' | 'c' | 'x' | 'z'),
        _ => false,
    }
}

impl View {
    /// A key while the view has focus; true when it took it.
    pub fn on_key(&mut self, ev: &KeyEvent) -> bool {
        if ev.mods.cmd {
            return false;
        }
        self.follow.set(true);
        self.files_follow.set(true);
        if self.commit.is_some() {
            return self.commit_key(ev).is_some();
        }
        if let Some(confirm) = self.confirm.take() {
            if matches!(&ev.key, Key::Enter) || matches!(&ev.key, Key::Text(t) if t == "y") {
                self.confirmed(confirm.what);
            }
            return true;
        }
        if self.help {
            self.help = false;
            return true;
        }
        let ch = match &ev.key {
            Key::Text(t) => t.as_str(),
            _ => "",
        };
        if let Some(took) = states::on_key(self, &ev.key, ch) {
            return took;
        }
        match ch {
            "1" => return self.switch(Mode::Changes),
            "2" => return self.switch(Mode::History),
            "3" => return self.switch(Mode::Prs),
            "?" => {
                self.help = true;
                return true;
            }
            _ => {}
        }
        match self.mode {
            Mode::Changes if self.status.files.is_empty() && self.loaded => self.clean_key(ch),
            Mode::Changes if self.layout == Layout::Stream => self.stream_key(ev, ch),
            Mode::Changes => self.list_key(ev, ch),
            Mode::History => self.history_key(&ev.key, ch),
            Mode::Prs => self.prs_key(&ev.key, ch),
        }
    }

    pub(super) fn switch(&mut self, mode: Mode) -> bool {
        self.set_mode(mode);
        true
    }

    /// Keys of the clean tree: pull, push and refresh.
    pub(super) fn clean_key(&mut self, ch: &str) -> bool {
        match ch {
            "p" => self.pull(),
            "P" => self.push(),
            "r" => self.ask(Ask::Refresh),
            "L" => self.toggle_layout(),
            "c" => self.open_commit(),
            "A" => {
                self.open_commit();
                self.toggle_amend();
            }
            _ => return false,
        }
        true
    }

    pub(super) fn history_key(&mut self, key: &Key, ch: &str) -> bool {
        match (key, ch) {
            (Key::Down, _) | (_, "j") => self.select_commit(self.log_sel + 1),
            (Key::Up, _) | (_, "k") => self.select_commit(self.log_sel.saturating_sub(1)),
            (_, "g") => self.select_commit(0),
            (_, "G") => self.select_commit(usize::MAX),
            (Key::Enter, _) | (_, "l") => return self.open_selected(),
            (Key::Escape, _) | (_, "h") => return self.back(),
            (_, "r") => self.ask(Ask::Refresh),
            _ => return false,
        }
        true
    }

    pub(super) fn prs_key(&mut self, key: &Key, ch: &str) -> bool {
        match (key, ch) {
            (Key::Down, _) | (_, "j") => self.select_pr(self.pr_sel + 1),
            (Key::Up, _) | (_, "k") => self.select_pr(self.pr_sel.saturating_sub(1)),
            (Key::Enter, _) | (_, "l") if self.open_selected() => {}
            (Key::Escape, _) | (_, "h") => return self.back(),
            (Key::Enter, _) => {
                if let Some(n) = self.selected_pr() {
                    self.run_in_pane(format!("gh pr diff {n}"));
                }
            }
            (_, "c") => self.checkout_pr(),
            (_, "o") => self.open_pr(),
            (_, "m") => self.merge_pr(),
            (_, "r") => {
                self.ask(Ask::Prs);
                if let Some(n) = self.selected_pr() {
                    self.ask(Ask::PrDetail(n));
                }
            }
            _ => return false,
        }
        true
    }

    pub(super) fn list_key(&mut self, ev: &KeyEvent, ch: &str) -> bool {
        let page = (self.diff_fit.get() / 2).max(1) as isize;
        let files_page = (self.files_fit.get() / 2).max(1) as isize;
        let diff = self.focus == Focus::Diff;
        match (&ev.key, ch) {
            (Key::Tab, _) => {
                self.focus = if diff { Focus::Files } else { Focus::Diff };
                self.anchor = None;
            }
            (Key::Escape, _) if self.anchor.is_some() => self.anchor = None,
            (Key::Escape, _) | (_, "h") if diff => self.focus = Focus::Files,
            (Key::Enter, _) | (_, "l") if !diff => self.focus = Focus::Diff,
            (Key::Down, _) | (_, "j") if diff => self.move_cursor(1),
            (Key::Up, _) | (_, "k") if diff => self.move_cursor(-1),
            (Key::Down, _) | (_, "j") => self.move_file(1),
            (Key::Up, _) | (_, "k") => self.move_file(-1),
            (_, "d" | "\u{4}") if ev.mods.ctrl => {
                if diff {
                    self.move_cursor(page);
                } else {
                    self.move_file(files_page);
                }
            }
            (_, "u" | "\u{15}") if ev.mods.ctrl => {
                if diff {
                    self.move_cursor(-page);
                } else {
                    self.move_file(-files_page);
                }
            }
            // The diff these scroll is out of sight.
            (Key::PageDown, _) if self.single.get() && !diff => self.move_file(files_page * 2),
            (Key::PageUp, _) if self.single.get() && !diff => self.move_file(-files_page * 2),
            (Key::PageDown, _) => self.move_cursor(page * 2),
            (Key::PageUp, _) => self.move_cursor(-page * 2),
            (_, "g") if diff => self.cursor = 0,
            (_, "G") if diff => self.cursor = self.rows.len().saturating_sub(1),
            (_, "g") => self.move_file(-(self.sel as isize)),
            (_, "G") => self.move_file(self.status.files.len() as isize),
            (_, "]" | "n") => {
                self.focus = Focus::Diff;
                self.jump_hunk(true);
            }
            (_, "[" | "N") => {
                self.focus = Focus::Diff;
                self.jump_hunk(false);
            }
            (_, "v") if diff => {
                self.anchor = match self.anchor {
                    Some(_) => None,
                    None => Some(self.cursor),
                }
            }
            (_, " ") if diff => self.toggle_lines(false),
            (Key::Enter, _) if diff => self.toggle_lines(true),
            (_, " ") => self.toggle_file(),
            _ => return self.common_key(ch),
        }
        true
    }

    /// Keys both layouts of Changes share.
    pub(super) fn common_key(&mut self, ch: &str) -> bool {
        match ch {
            "a" => self.toggle_all(),
            "d" | "x" => self.discard(),
            "c" => self.open_commit(),
            "A" => {
                self.open_commit();
                self.toggle_amend();
            }
            "P" => self.push(),
            "p" => self.pull(),
            "r" => self.ask(Ask::Refresh),
            "s" => self.split = !self.split,
            "L" => self.toggle_layout(),
            _ => return false,
        }
        true
    }

    /// A key in the commit box: Return commits, ⇧Return or ⌥Return starts a new line, Tab
    /// toggles amend, Escape leaves it (keeping the text), and the rest edit the text as a
    /// macOS field does (arrows with ⌥ by word and ⌘ to the line's ends, ⇧ to select, ⌥⌫ and
    /// ⌘⌫, ⌘A, ⌘Z, ⌘C and ⌘X). `None` when the box is closed or the key is another ⌘
    /// shortcut; else what to copy, if anything.
    pub fn commit_key(&mut self, ev: &KeyEvent) -> Option<Option<String>> {
        let commit = self.commit.as_mut()?;
        if ev.mods.cmd && matches!(ev.key, Key::Enter) {
            self.send_commit();
            return Some(None);
        }
        if ev.mods.cmd && !editing_shortcut(ev) {
            return None;
        }
        match &ev.key {
            Key::Escape => self.close_commit(),
            Key::Enter if ev.mods.shift || ev.mods.alt => commit.edit.insert("\n"),
            Key::Enter => self.send_commit(),
            Key::Tab => self.toggle_amend(),
            _ => return Some(commit.edit.key(ev, None).copy),
        }
        Some(None)
    }
}
