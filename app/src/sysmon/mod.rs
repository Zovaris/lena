//! The system monitor: a native pane in place of `btop`. A background thread samples the
//! machine once a second, only while the pane shows (see [`poll`]); the pane redraws only when a
//! sample arrives. It keeps a minute of history for the charts and lists the processes, sorted
//! and filtered as you type, each with the tab that started it. Its second page lists the ports
//! listening on this Mac (see [`ports`]), to find and end a forgotten dev server.

mod actions;
#[cfg(any(test, feature = "tooling"))]
mod fixture;
mod model;
pub mod ports;
mod sample;
pub mod view;
pub use actions::*;
#[cfg(any(test, feature = "tooling"))]
pub use fixture::*;
pub use model::*;

use std::collections::HashMap;
use std::time::{Duration, Instant};

use rune::{Key, KeyEvent};

use crate::tab::TabId;

pub use sample::Sampler;

use crate::State;
use crate::panes::{PaneKind, Split, Tool};
use crate::settings::SystemLayout;
use ports::{Port, PortSort, Scanner};

/// What the pane shows and the thread that samples for it.
#[derive(Default)]
pub struct Monitor {
    pub page: Page,
    pub sample: Option<Sample>,
    pub cpu: Option<Ring>,
    pub cores: Vec<Ring>,
    pub rx: Option<Ring>,
    pub tx: Option<Ring>,
    /// The latest rates in bytes a second.
    pub rates: (f64, f64),
    pub sort: Sort,
    pub filter: String,
    /// The selected process.
    pub selected: Option<u32>,
    /// The process waiting for Return to be ended or forced.
    pub confirm: Option<Ending>,
    /// Processes asked to end, and when: one still running after [`GRACE`] is offered a force
    /// quit.
    pub asked: Vec<(u32, String, Instant)>,
    /// The tab that started each process running in this terminal's panes.
    pub owners: HashMap<u32, TabId>,
    /// The listening ports, once listed; an error says why they cannot be.
    pub ports: Option<ports::Listing>,
    pub port_sort: PortSort,
    /// The selected port.
    pub port_selected: Option<(u32, ports::Proto, u16)>,
    sampler: Option<Sampler>,
    scanner: Option<Scanner>,
}

impl Monitor {
    /// Takes in a new sample: the history, the rates and the panes' processes.
    pub fn push(&mut self, sample: Sample, shells: &[(TabId, u32)]) {
        let ring = || Ring::new(HISTORY);
        if let Some(prev) = &self.sample {
            let secs = sample.at - prev.at;
            self.rates = (rate(prev.rx, sample.rx, secs), rate(prev.tx, sample.tx, secs));
            self.rx.get_or_insert_with(ring).push(self.rates.0 as f32);
            self.tx.get_or_insert_with(ring).push(self.rates.1 as f32);
        }
        self.cpu.get_or_insert_with(ring).push(sample.cpu);
        if self.cores.len() != sample.cores.len() {
            self.cores = sample.cores.iter().map(|_| ring()).collect();
        }
        for (r, v) in self.cores.iter_mut().zip(&sample.cores) {
            r.push(*v);
        }
        self.owners = owners(&sample.procs, shells);
        self.sample = Some(sample);
    }

    /// The rows the table shows now.
    pub fn rows(&self) -> Vec<&Proc> {
        let procs = self.sample.as_ref().map_or(&[][..], |s| &s.procs);
        let mut rows = rows(procs, &self.filter, self.sort);
        rows.truncate(MAX_ROWS);
        rows
    }

    /// A process's resident memory, when the last sample saw it.
    pub fn mem(&self, pid: u32) -> u64 {
        self.sample
            .as_ref()
            .and_then(|s| s.procs.iter().find(|p| p.pid == pid))
            .map_or(0, |p| p.mem)
    }

    /// The ports the view shows now.
    pub fn port_rows(&self) -> Vec<&Port> {
        let Some(Ok(list)) = &self.ports else {
            return Vec::new();
        };
        let mem: HashMap<u32, u64> = self
            .sample
            .as_ref()
            .map(|s| s.procs.iter().map(|p| (p.pid, p.mem)).collect())
            .unwrap_or_default();
        ports::rows(list, &self.filter, self.port_sort, |pid| {
            mem.get(&pid).copied().unwrap_or(0)
        })
    }

    /// The selected port, while it is listed.
    pub fn selected_port(&self) -> Option<&Port> {
        let id = self.port_selected?;
        self.port_rows().into_iter().find(|p| p.id() == id)
    }

    fn step(&mut self, by: isize) {
        if self.page == Page::Ports {
            let rows = self.port_rows();
            if rows.is_empty() {
                return;
            }
            let at = self.port_selected.and_then(|id| rows.iter().position(|p| p.id() == id));
            let next = match at {
                Some(i) => (i as isize + by).clamp(0, rows.len() as isize - 1) as usize,
                None => 0,
            };
            self.port_selected = Some(rows[next].id());
            return;
        }
        let rows = self.rows();
        if rows.is_empty() {
            return;
        }
        let at = self.selected.and_then(|pid| rows.iter().position(|p| p.pid == pid));
        let next = match at {
            Some(i) => (i as isize + by).clamp(0, rows.len() as isize - 1) as usize,
            None => 0,
        };
        self.selected = Some(rows[next].pid);
    }

    /// Asks to end the selected process, or the selected port's owner.
    pub fn ask_kill(&mut self) {
        if self.page == Page::Ports {
            self.confirm = self.selected_port().map(|p| Ending {
                pid: p.pid,
                name: p.name.clone(),
                force: false,
            });
            return;
        }
        let procs = self.sample.as_ref().map_or(&[][..], |s| &s.procs);
        self.confirm = self
            .selected
            .and_then(|pid| procs.iter().find(|p| p.pid == pid))
            .map(|p| Ending {
                pid: p.pid,
                name: p.name.clone(),
                force: false,
            });
    }

    /// Return on the question: the process and the signal to send it. A process asked to end
    /// is remembered, so it can be forced if it stays.
    pub fn confirmed(&mut self, now: Instant) -> Option<(u32, Signal)> {
        let Ending { pid, name, force } = self.confirm.take()?;
        if force {
            return Some((pid, Signal::Kill));
        }
        self.asked.retain(|(p, ..)| *p != pid);
        self.asked.push((pid, name, now));
        Some((pid, Signal::Term))
    }

    /// Forgets the processes that ended, and offers to force the first one still running
    /// [`GRACE`] after it was asked to end, unless a question is already open. True when
    /// that changed what shows.
    /// Shows `page`; the filter and the selection are the old page's, so they are cleared.
    pub fn show(&mut self, page: Page) {
        if self.page != page {
            self.page = page;
            self.filter.clear();
            self.confirm = None;
        }
    }

    /// The next order for the page shown.
    fn next_sort(&mut self) {
        match self.page {
            Page::Processes => {
                let i = Sort::ALL.iter().position(|s| *s == self.sort).unwrap_or(0);
                self.sort = Sort::ALL[(i + 1) % Sort::ALL.len()];
            }
            Page::Ports => {
                let i = PortSort::ALL.iter().position(|s| *s == self.port_sort).unwrap_or(0);
                self.port_sort = PortSort::ALL[(i + 1) % PortSort::ALL.len()];
            }
        }
    }

    pub fn check_asked(&mut self, now: Instant, alive: impl Fn(u32) -> bool) -> bool {
        let before = self.asked.len();
        self.asked.retain(|(pid, ..)| alive(*pid));
        let mut changed = self.asked.len() != before;
        if self.confirm.is_none()
            && let Some(i) = self.asked.iter().position(|(.., at)| now.duration_since(*at) >= GRACE)
        {
            let (pid, name, _) = self.asked.remove(i);
            self.confirm = Some(Ending { pid, name, force: true });
            changed = true;
        }
        changed
    }
}

#[cfg(test)]
mod tests;
