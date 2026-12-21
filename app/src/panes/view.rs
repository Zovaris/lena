//! What a pane shows and how it scrolls: rows, selection, links, wheel, activity, title.

use std::path::PathBuf;
use std::rc::Rc;

use rune::GridRow;

use super::rows::{Lit, Shaped, grid_row};
use super::*;
use crate::activity::{Activity, Notice};
use crate::copymode::CopyMode;
use crate::links::{self, Link};
use crate::paths::home;
use crate::selection;
use crate::theme::{cell_h, p};
use crate::vt::{Scroll, WheelInput};
use crate::{find, quick};

impl Pane {
    /// Builds the rows again in the current font, and asks the terminal for every row in the
    /// current palette: after the theme, the font, its size or ligatures change.
    pub fn restyle(&mut self) {
        self.shaped = Shaped::default();
        self.rows = self.plain.iter().map(|p| self.shaped.row(p)).collect();
        if let Some(term) = &self.term {
            term.repaint();
        }
    }

    /// The selected text, with every grapheme cluster the terminal kept in one cell (a joined
    /// emoji, a letter with combining marks) copied whole.
    pub fn selected_text(&self) -> Option<String> {
        let sel = self.selection?;
        Some(sel.text_with(&self.lines, |x, y| {
            let row = self.plain.get(usize::from(y))?;
            row.pinned.iter().find(|p| p.0 == x).map(|p| p.2.as_str())
        }))
    }

    /// The link under the pointer while Cmd is held, and its row.
    pub fn hovered(&self) -> Option<(u16, Link)> {
        let (x, y) = self.pointer?;
        let row = self.plain.get(usize::from(y))?;
        let line = self.lines.get(usize::from(y))?;
        links::at(row, line, x).map(|link| (y, link))
    }

    /// The rows to draw, with the selection, the search matches, quick select's matches and the
    /// copy-mode cursor highlighted and the hovered link underlined. Only rows with a highlight
    /// are built again; the rest are the cached rows.
    pub fn visible_rows(&self) -> Vec<Rc<GridRow>> {
        let hovered = self.hovered();
        let marks = self.found.as_ref().map_or(&[][..], |f| &f.marks[..]);
        let hits = self.quick.as_deref().unwrap_or(&[]);
        if self.selection.is_none() && hovered.is_none() && marks.is_empty() && hits.is_empty() && self.copy.is_none() {
            return self.rows.clone();
        }
        let mut lit: Vec<Lit> = Vec::new();
        (0..self.rows.len())
            .map(|y| {
                lit.clear();
                lit.extend(marks.iter().filter(|m| usize::from(m.y) == y).map(find::fill));
                lit.extend(hits.iter().filter(|h| usize::from(h.y) == y).map(quick::fill));
                if let Some(cols) = self.selection.and_then(|s| s.columns(&self.lines, y as u16, self.cols)) {
                    lit.push(Lit {
                        from: cols.0,
                        to: cols.1,
                        fill: p().selection,
                        min: 3.0,
                        tint: true,
                    });
                }
                if let Some(CopyMode { cursor: (x, cy) }) = self.copy
                    && usize::from(cy) == y
                {
                    lit.push(Lit {
                        from: x,
                        to: x + 1,
                        fill: p().accent,
                        min: 4.5,
                        tint: false,
                    });
                }
                let link = hovered
                    .as_ref()
                    .filter(|(ly, _)| usize::from(*ly) == y)
                    .map(|(_, l)| (l.start, l.end));
                if lit.is_empty() && link.is_none() {
                    return self.rows[y].clone();
                }
                let plain = self.plain.get(y).cloned().unwrap_or_default();
                Rc::new(grid_row(&plain, &lit, link))
            })
            .collect()
    }

    /// Scrolls through history for a wheel or trackpad move of `dy` points (positive pulls the
    /// content down, toward older rows) at `x`, `y` in the grid's points. On a screen that does
    /// not scroll through history the travel goes to the app as wheel reports or arrow keys.
    /// False before the shell starts, so the event goes on.
    pub fn wheel(&mut self, dy: f32, x: f32, y: f32) -> bool {
        let Some(term) = &self.term else { return false };
        self.wheel += dy;
        let rows = (self.wheel / cell_h()).trunc();
        if rows != 0.0 {
            self.wheel -= rows * cell_h();
            if term.scrollable() {
                term.scroll(Scroll::Lines(-(rows as isize)));
            } else {
                term.wheel(WheelInput {
                    lines: -(rows as i32),
                    x,
                    y,
                });
            }
        }
        true
    }

    /// Scrolls through history by `pages` screens; false when the screen does not scroll.
    pub fn page(&mut self, pages: isize) -> bool {
        match self.term.as_ref().filter(|t| t.scrollable()) {
            Some(term) => {
                term.scroll(Scroll::Pages(pages));
                true
            }
            None => false,
        }
    }

    /// Asks the terminal for a new grid size or display scale when either differs from the
    /// last one asked; the scale changes when the window moves to a display of another one.
    /// Before the shell starts it only records the size to start at.
    pub fn fit(&self, size: (u16, u16), scale: f32) {
        let Some(term) = &self.term else {
            self.requested.set(size);
            return;
        };
        if size != self.requested.get() || scale != self.scale.get() {
            term.resize(size.0, size.1, scale);
            self.requested.set(size);
            self.scale.set(scale);
        }
    }

    /// What the pane is doing: a running command, an agent and its task, a bell waiting for you.
    pub fn activity(&self) -> &Activity {
        self.tracker.activity()
    }

    /// Sets [`Self::activity`] outright, for scenes with fixed readings.
    #[cfg(any(test, feature = "tooling"))]
    pub fn set_activity(&mut self, activity: Activity) {
        self.tracker.set_activity(activity);
    }

    /// Queues signals as if the terminal thread had read them, for tests.
    #[cfg(test)]
    pub fn queue_signals(&mut self, signals: Vec<crate::activity::Signal>) {
        self.tracker.queue(signals);
    }

    /// Brings [`Self::activity`] up to date with the output and the probe's latest place;
    /// `active` is whether the pane is the one with focus on screen, which clears what it
    /// flagged. Returns the notifications the pane asks for.
    /// `long` is how long a command must run for its end to notify.
    pub fn track(&mut self, active: bool, long: std::time::Duration, now: std::time::Instant) -> Vec<Notice> {
        self.tracker.set_long(long);
        self.tracker.output(self.term.as_ref().and_then(|t| t.last_output()));
        self.tracker.update(&self.place, active, now)
    }

    /// The last `n` rows of the screen with text on them, oldest first and without trailing
    /// blanks, for a live preview.
    pub fn preview_lines(&self, n: usize) -> Vec<String> {
        let mut out: Vec<String> = self
            .lines
            .iter()
            .rev()
            .map(|l| {
                let s: String = l.iter().filter(|c| **c != selection::SPACER).collect();
                s.trim_end().to_string()
            })
            .filter(|l| !l.is_empty())
            .take(n)
            .collect();
        out.reverse();
        out
    }

    /// What the pane runs besides an idle shell, by a short name: an agent, an `ssh` login, the
    /// program in the foreground, or the command or tool the pane was opened with.
    pub fn runs(&self) -> Option<String> {
        let (place, activity) = (&self.place, self.activity());
        if let Some(agent) = &activity.agent {
            return Some(agent.name.clone());
        }
        if place.program.is_some() || place.ssh.is_some() {
            return (place.command.as_deref().and_then(crate::probe::label))
                .or_else(|| place.program.clone())
                .or_else(|| place.ssh.as_ref().map(|host| format!("ssh {host}"))); // i18n: verbatim
        }
        if self.term.is_some() && !self.argv.is_empty() && !self.exited() {
            return match self.kind {
                PaneKind::Tool(tool) => Some(tool.name().into()),
                PaneKind::Shell => crate::probe::label(&self.argv.join(" ")).or_else(|| self.argv.first().cloned()),
            };
        }
        activity.running.then(|| crate::t!("notify.title.command").into())
    }

    pub fn exited(&self) -> bool {
        self.term
            .as_ref()
            .is_some_and(|t| t.exited.load(std::sync::atomic::Ordering::Acquire))
    }

    pub fn pid(&self) -> Option<u32> {
        self.term.as_ref().and_then(|t| t.pid)
    }

    /// Where a tool panel opened from this pane starts: the top of its git work tree for the
    /// tools that work on one, else its folder.
    pub fn dir_for(&self, kind: PaneKind) -> Option<PathBuf> {
        match (kind, &self.place.git) {
            (PaneKind::Tool(tool), Some(git)) if tool.in_repo() => Some(git.root.clone()),
            _ => self.cwd().map(std::path::Path::to_path_buf),
        }
    }

    /// The folder the pane is in: where the probe last saw it, else where it started.
    pub fn cwd(&self) -> Option<&std::path::Path> {
        self.place.cwd.as_deref().or(self.start_in.as_deref())
    }

    /// The pane's label: on SSH the remote command (its group already names the host), else
    /// `ssh` and the host; the tool's name in a tool panel; the foreground program with its
    /// first meaningful argument (`nvim tab.rs`, `bun run dev`); else the folder's name.
    pub fn title(&self) -> String {
        let place = &self.place;
        let short = place.command.as_deref().and_then(crate::probe::short_command);
        if let Some(host) = &place.ssh {
            return short.unwrap_or_else(|| format!("ssh {host}"));
        }
        if let PaneKind::Tool(tool) = self.kind {
            return tool.name().into();
        }
        if let Some(title) = short.or_else(|| place.program.clone()) {
            return title;
        }
        match self.cwd() {
            Some(cwd) if Some(cwd) == home().as_deref() => "~".into(),
            Some(cwd) => cwd.file_name().map_or("/".into(), |n| n.to_string_lossy().into_owned()),
            None => "shell".into(),
        }
    }
}
