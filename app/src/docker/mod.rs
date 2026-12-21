//! The Docker panel: a native pane in place of `lazydocker`. Containers are listed by compose
//! project on the left, the selected one's logs (followed, searchable) and details on the right.
//! Everything comes from the `docker` program, so any engine it talks to works: Docker Desktop,
//! OrbStack, Rancher Desktop, Colima or Kiri. A background thread asks it only while the pane
//! shows (see [`poll`]); without the program, or with its engine stopped, the pane says how to
//! install or start one.

mod actions;
#[cfg(any(test, feature = "tooling"))]
mod fixture;
mod model;
pub mod view;
mod worker;
pub use actions::*;
#[cfg(any(test, feature = "tooling"))]
pub use fixture::*;
pub use model::*;

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use rune::{Key, KeyEvent, Tx};
use serde_json::Value;

use crate::State;
use crate::panes::{PaneKind, Split, Tool};

/// The right half's view.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Pane {
    #[default]
    Logs,
    Details,
}

/// A question waiting for Return.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Confirm {
    Remove { id: String, name: String },
    Down { project: String },
}

/// A docker command the panel runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Op {
    Start(String),
    Stop(String),
    Restart(String),
    Remove(String),
    Up {
        project: String,
        config: Option<String>,
        dir: Option<String>,
    },
    Down(String),
}

impl Op {
    pub fn args(&self) -> Vec<String> {
        let v = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        match self {
            Op::Start(id) => v(&["start", id]),
            Op::Stop(id) => v(&["stop", id]),
            Op::Restart(id) => v(&["restart", id]),
            Op::Remove(id) => v(&["rm", "-f", id]),
            Op::Down(p) => v(&["compose", "-p", p, "down"]),
            Op::Up { project, config, dir } => {
                let mut a = v(&["compose", "-p", project]);
                for f in config.iter().flat_map(|c| c.split(',')) {
                    a.extend(["-f".to_string(), f.to_string()]);
                }
                if let Some(d) = dir {
                    a.extend(["--project-directory".to_string(), d.clone()]);
                }
                a.extend(["up".to_string(), "-d".to_string()]);
                a
            }
        }
    }

    /// What the footer says while it runs.
    pub fn doing(&self) -> String {
        match self {
            Op::Start(_) => crate::t!("docker.doing.start").into(),
            Op::Stop(_) => crate::t!("docker.doing.stop").into(),
            Op::Restart(_) => crate::t!("docker.doing.restart").into(),
            Op::Remove(_) => crate::t!("docker.doing.remove").into(),
            Op::Up { project, .. } => crate::t!("docker.doing.up", project = project),
            Op::Down(p) => crate::t!("docker.doing.down", project = p),
        }
    }
}

/// Log lines kept for the selected container.
pub const LOG_LINES: usize = 5000;

/// What the panel shows and the threads that feed it.
#[derive(Default)]
pub struct Docker {
    pub engine: Option<Engine>,
    /// The engine picked to install while there is none. Nothing is picked at first, and Return
    /// does nothing until the user picks one.
    pub choice: Option<Runtime>,
    /// The `brew` program, when Homebrew is installed.
    pub brew: Option<PathBuf>,
    pub containers: Vec<Container>,
    pub stats: HashMap<String, Stats>,
    pub detail: Option<Detail>,
    /// The selected container's id.
    pub selected: Option<String>,
    pub pane: Pane,
    pub logs: Vec<String>,
    /// The lines that match the search, as indices into `logs`.
    pub shown: Vec<usize>,
    pub search: String,
    pub searching: bool,
    /// The logs keep to their end; scrolling up stops it.
    pub following: bool,
    pub confirm: Option<Confirm>,
    /// What the footer says: an action under way or what it answered.
    pub note: Option<String>,
    /// The folder of the tab's shell, for "this folder".
    pub here: Option<PathBuf>,
    /// Lines dropped from the front of `logs`, so each line keeps one number.
    pub dropped: u64,
    /// Counts selections, so a new container's lines never reuse the last one's rows.
    pub generation: u64,
    worker: Option<worker::Worker>,
    tail: Option<worker::Tail>,
}

impl Docker {
    pub fn groups(&self) -> Vec<Group> {
        groups(&self.containers, self.here.as_deref())
    }

    /// The containers in the order the list shows them.
    pub fn order(&self) -> Vec<usize> {
        self.groups().into_iter().flat_map(|g| g.items).collect()
    }

    pub fn current(&self) -> Option<&Container> {
        let id = self.selected.as_deref()?;
        self.containers.iter().find(|c| c.id == id)
    }

    pub fn stats_of(&self, c: &Container) -> Option<Stats> {
        self.stats.get(&c.name).copied().filter(|_| c.status.up())
    }

    /// Takes a new list: keeps the selection if the container is still there, else picks the
    /// first.
    pub fn set_containers(&mut self, cs: Vec<Container>) {
        self.containers = cs;
        let kept = self
            .selected
            .as_deref()
            .is_some_and(|id| self.containers.iter().any(|c| c.id == id));
        if !kept {
            let first = self.order().first().map(|&i| self.containers[i].id.clone());
            self.select(first);
        }
    }

    fn select(&mut self, id: Option<String>) {
        if self.selected != id {
            self.selected = id;
            self.logs.clear();
            self.shown.clear();
            self.detail = None;
            self.following = true;
            self.dropped = 0;
            self.generation += 1;
        }
    }

    pub fn step(&mut self, by: isize) {
        let order = self.order();
        if order.is_empty() {
            return;
        }
        let at = self
            .selected
            .as_deref()
            .and_then(|id| order.iter().position(|&i| self.containers[i].id == id));
        let next = match at {
            Some(i) => (i as isize + by).clamp(0, order.len() as isize - 1) as usize,
            None => 0,
        };
        self.select(Some(self.containers[order[next]].id.clone()));
    }

    pub fn click(&mut self, id: &str) {
        self.select(Some(id.to_string()));
    }

    /// Adds log lines, dropping the oldest past [`LOG_LINES`].
    pub fn push_logs(&mut self, lines: impl IntoIterator<Item = String>) {
        self.logs.extend(lines);
        if self.logs.len() > LOG_LINES {
            let extra = self.logs.len() - LOG_LINES;
            self.logs.drain(..extra);
            self.dropped += extra as u64;
        }
        self.refilter();
    }

    pub fn refilter(&mut self) {
        let needle = self.search.to_lowercase();
        self.shown = self
            .logs
            .iter()
            .enumerate()
            .filter(|(_, l)| needle.is_empty() || l.to_lowercase().contains(&needle))
            .map(|(i, _)| i)
            .collect();
    }

    /// The operation Return runs on the open question.
    pub fn confirmed(&mut self) -> Option<Op> {
        Some(match self.confirm.take()? {
            Confirm::Remove { id, .. } => Op::Remove(id),
            Confirm::Down { project } => Op::Down(project),
        })
    }

    /// `s`: start a container that is not running, stop one that is.
    pub fn toggle_op(&self) -> Option<Op> {
        let c = self.current()?;
        Some(if c.status.up() || c.status == Status::Paused {
            Op::Stop(c.id.clone())
        } else {
            Op::Start(c.id.clone())
        })
    }

    pub fn up_op(&self) -> Option<Op> {
        let c = self.current()?;
        Some(Op::Up {
            project: c.project.clone()?,
            config: c.config.clone(),
            dir: c.dir.clone(),
        })
    }

    fn run(&mut self, op: Op) {
        self.note = Some(op.doing());
        if let Some(w) = &self.worker {
            w.run(op);
        }
    }

    /// Whether the panel offers engines to install: none is there, or none is known to start.
    pub fn offers_engines(&self) -> bool {
        matches!(
            self.engine,
            Some(Engine::Missing | Engine::Stopped { runtime: None, .. })
        )
    }

    /// Picks the engine `by` places from the picked one; the first, or the last going up, when
    /// none is.
    pub fn step_choice(&mut self, by: isize) {
        let all = Runtime::INSTALL;
        let last = all.len() as isize - 1;
        let next = match self.choice.and_then(|r| all.iter().position(|&a| a == r)) {
            Some(i) => (i as isize + by).clamp(0, last),
            None if by < 0 => last,
            None => 0,
        };
        self.choice = Some(all[next as usize]);
    }

    fn check_again(&mut self) {
        if let Some(w) = &self.worker {
            w.refresh();
        }
    }
}

#[cfg(test)]
mod tests;
