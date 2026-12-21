//! The hub's Projects page: the recent folders, then zoxide's when it is installed, each with
//! its branch and how many tabs are in it; ↩ opens one in a new tab, ⌘↩ in a split.

use crate::chrome::tokens::{font, radius};
use std::path::PathBuf;

use rune::{El, Tx, el, icon, row, text};

use super::{Hub, empty_line};
use crate::State;
use crate::chrome::{icons, mono, ui};
use crate::fuzzy;
use crate::panes::Split;
use crate::paths::tilde;
use crate::theme::{color, p};

/// A folder the page lists.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Project {
    pub path: PathBuf,
    pub name: String,
    /// The path with `~` for the home folder.
    pub shown: String,
    /// When a tab was last in it; `None` for zoxide's.
    pub at: Option<u64>,
    /// The branch an open pane there is on.
    pub branch: Option<String>,
    /// The tabs with a pane in it.
    pub tabs: usize,
    /// What the search matches: the name and the path.
    hay: String,
}

/// The folders matching the hub's search, best first; the recent ones keep their order on an
/// empty search.
pub fn items(s: &State) -> Vec<Project> {
    let query = s.hub().map_or("", |h| h.query.as_str());
    let recent = s.projects.recent.iter().map(|r| (r.path.clone(), Some(r.at)));
    let zoxide = s
        .projects
        .zoxide
        .iter()
        .filter(|z| !s.projects.recent.iter().any(|r| &r.path == *z))
        .map(|z| (z.clone(), None));
    let all: Vec<Project> = recent.chain(zoxide).map(|(path, at)| project(s, path, at)).collect();
    fuzzy::filter(query, &all, |p| p.hay.as_str())
        .into_iter()
        .cloned()
        .collect()
}

fn project(s: &State, path: PathBuf, at: Option<u64>) -> Project {
    let mut branch = None;
    let mut tabs = 0;
    for tab in &s.tabs {
        let mut here = false;
        for pane in &tab.panes {
            let git = pane.place.git.as_ref();
            let root = pane.cwd().map(|c| crate::projects::root_of(c, git));
            if root.as_deref() == Some(path.as_path()) {
                here = true;
                branch = branch.or_else(|| git.map(|g| g.branch.clone()));
            }
        }
        tabs += usize::from(here);
    }
    let name = path
        .file_name()
        .map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned());
    let shown = tilde(&path);
    Project {
        hay: format!("{name} {shown}"),
        path,
        name,
        shown,
        at,
        branch,
        tabs,
    }
}

/// Opens `dir` in a new tab, or in a split of the focused pane when `split`, and closes the hub.
pub fn open(s: &mut State, dir: PathBuf, split: bool, tx: &mut Tx) {
    tx.instant();
    s.close_hub();
    s.projects.remember(&dir, crate::hosts::now());
    if split {
        let wake = s.wake.clone();
        s.tabs[s.active].split_in(dir, Split::Right, wake.as_ref());
        s.watch();
    } else {
        s.open_tab_in(Some(dir));
    }
}

/// Now, as the rows count "yesterday" from.
fn now() -> u64 {
    #[cfg(any(test, feature = "tooling"))]
    if crate::scenes::FIXED_CLOCK.load(std::sync::atomic::Ordering::Relaxed) {
        return crate::hosts::SAMPLE_NOW;
    }
    crate::hosts::now()
}

/// The page: the list, or what to do while it is empty, and the keys under it.
pub fn view(s: &State, hub: &Hub) -> El {
    let list = items(s);
    let selected = hub.selected.min(list.len().saturating_sub(1));
    let now = now();
    let empty = list.is_empty().then(|| {
        if hub.query.is_empty() {
            empty_line("hub-projects-empty", crate::t!("hub.projects.empty"))
        } else {
            empty_line("hub-projects-empty", crate::t!("hub.projects.none"))
        }
    });
    let source = if s.projects.zoxide.is_empty() {
        crate::t!("hub.projects.source")
    } else {
        crate::t!("hub.projects.source-zoxide")
    };
    rune::col()
        .w_full()
        .gap(2.0)
        .children(
            list.into_iter()
                .enumerate()
                .map(|(i, project)| project_row(i, project, i == selected, now)),
        )
        .children(empty)
        .child(
            rune::col()
                .key("hub-projects-hint")
                .w_full()
                .gap(6.0)
                .pt(12.0)
                .px(10.0)
                .child(crate::chrome::controls::hints(crate::t!("hub.projects.keys")))
                .child(
                    text(source)
                        .wrap()
                        .w_full()
                        .font(ui(font::CAPTION, 400.0))
                        .color(color(p().faint)),
                ),
        )
}

/// How wide the branch and the time are.
const META_W: f32 = 180.0;

/// `t` against the right edge of its column.
fn right(t: El) -> El {
    row().w_full().child(el().grow(1.0)).child(t.shrink())
}

fn project_row(i: usize, project: Project, on: bool, now: u64) -> El {
    let when = project.at.map(|at| crate::hosts::ago(now, at));
    let tabs = (project.tabs > 0).then(|| crate::tn!("hub.projects.tabs", project.tabs));
    let meta = match (when, tabs) {
        (Some(w), Some(t)) => format!("{w} · {t}"),
        (Some(w), None) => w,
        (None, Some(t)) => format!("zoxide · {t}"),
        (None, None) => "zoxide".into(), // i18n: verbatim
    };
    let path = project.path.clone();
    let item = row()
        .key(format!("hub-project-{i}"))
        .w_full()
        .h(44.0)
        .px(10.0)
        .gap(12.0)
        .radius(radius::MD)
        .center_y()
        .role("option")
        .label(project.name.clone())
        .a11y_selected(on)
        .on_press(move |s: &mut State, tx: &mut Tx| open(s, path.clone(), false, tx))
        .child(
            icon(&icons::FOLDER, 15.0)
                .color(color(if on { p().fg } else { p().dim }))
                .icon_stroke_scale(0.875),
        )
        .child(
            rune::col()
                .grow(1.0)
                .shrink()
                .gap(1.0)
                .child(
                    text(project.name)
                        .font(ui(font::BODY, 500.0))
                        .color(color(p().fg))
                        .max_lines(1),
                )
                .child(
                    text(project.shown)
                        .font(mono(font::CAPTION, 400.0))
                        .color(color(crate::chrome::list::ink(on, p().faint)))
                        .max_lines(1),
                ),
        )
        .child(
            rune::col()
                .w(META_W)
                .gap(1.0)
                .children(project.branch.map(|b| {
                    right(
                        text(b)
                            .font(mono(font::CAPTION, 400.0))
                            .color(color(crate::chrome::list::ink(on, p().dim)))
                            .max_lines(1),
                    )
                }))
                .child(right(
                    text(meta)
                        .font(mono(font::CAPTION, 400.0))
                        .color(color(crate::chrome::list::ink(on, p().faint))),
                )),
        );
    // Where ↩ goes.
    crate::chrome::list::row_state(item, on, 44.0)
}
