//! The coding agents' runs as the chrome shows them: the second line of a sidebar row, the
//! state and time on a top tab, and the Agents section of the context panel, one row per
//! agent with a click that goes to its pane. All of it reads the activity tracker's runs (see
//! `activity`), so it draws nothing while no agent has run.

use crate::chrome::tokens::{font, radius};
use std::time::Instant;

use rune::{El, el, icon, row, text};

use crate::State;
use crate::activity::{AgentState, Run, short};
use crate::chrome::{icons, mono, ui};
use crate::intent::Intent;
use crate::panes::{Pane, PaneId};
use crate::tab::Tab;
use crate::theme::{Rgb, color, p};

/// The run a tab shows: its focused pane's, else the first of its panes that has one.
pub fn run_of(tab: &Tab) -> Option<&Run> {
    tab.focused()
        .activity()
        .run
        .as_ref()
        .or_else(|| tab.panes.iter().find_map(|p| p.activity().run.as_ref()))
}

/// The ink a run's state reads in.
pub fn ink(run: &Run) -> Rgb {
    match run.state {
        AgentState::Waiting => p().warn,
        AgentState::Failed(_) => p().ansi[1],
        AgentState::Working | AgentState::Finished => p().faint,
    }
}

/// The state in a word or two: "waiting for you", "finished 2m ago", "failed · exit 2".
pub fn state_text(run: &Run, now: Instant) -> String {
    match run.state {
        AgentState::Working => crate::t!("agents.working").into(),
        AgentState::Waiting => crate::t!("agents.waiting").into(),
        AgentState::Finished => crate::t!("agents.finished-ago", time = short(run.elapsed(now))),
        AgentState::Failed(code) => crate::t!("agents.failed", code = code),
    }
}

/// How long it has run, while it works or waits; a finished run says when in its state.
pub fn time_text(run: &Run, now: Instant) -> Option<String> {
    matches!(run.state, AgentState::Working | AgentState::Waiting).then(|| short(run.elapsed(now)))
}

/// A sidebar row's second line: the task (or the folder) while it works, "waiting · task"
/// while it waits, else its state, after the agent's name once it has left.
pub fn line_text(run: &Run, folder: Option<&str>, now: Instant) -> String {
    let task = run.task.as_deref().or(folder);
    match (run.state, task) {
        (AgentState::Working, Some(task)) => task.to_string(),
        (AgentState::Waiting, Some(task)) => format!("{} · {task}", crate::t!("agents.waiting-short")),
        (AgentState::Waiting, None) => crate::t!("agents.waiting").into(),
        // The shell's tab no longer names the agent that ended in it.
        _ if run.ended => format!("{} · {}", run.name, state_text(run, now)),
        _ => state_text(run, now),
    }
}

/// The mark after a run: a spinner while it works, an amber dot while it waits, a green or red
/// dot for an end not yet seen.
pub fn mark(run: &Run, key: String) -> Option<El> {
    let dot = |c| {
        el().key(key.clone())
            .w(7.0)
            .h(7.0)
            .radius(radius::pill(7.0))
            .fill(color(c))
    };
    match run.state {
        AgentState::Working => Some(
            icon(&icons::LOADER_CIRCLE, 12.0)
                .key(key.clone())
                .color(color(p().faint))
                .looping(rune::LoopSpec::rotation(1.2)),
        ),
        AgentState::Waiting => Some(dot(p().warn)),
        AgentState::Finished if run.unseen => Some(dot(p().green)),
        AgentState::Failed(_) if run.unseen => Some(dot(p().ansi[1])),
        _ => None,
    }
}

/// The folder a pane sits in, by its last name.
pub fn folder(pane: &Pane) -> Option<String> {
    pane.cwd()
        .and_then(|c| c.file_name())
        .map(|n| n.to_string_lossy().into_owned())
}

/// An agent the context panel lists.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub tab: usize,
    pub pane: PaneId,
    pub run: Run,
    /// Where it runs: its tab's place in the window, repository or folder, and branch.
    pub at: String,
}

/// Every pane's run, in tab order.
pub fn entries(tabs: &[Tab]) -> Vec<Entry> {
    let mut out = Vec::new();
    for (i, tab) in tabs.iter().enumerate() {
        for pane in &tab.panes {
            let Some(run) = &pane.activity().run else { continue };
            let git = pane.place.git.as_ref();
            let mut at = vec![git.map(|g| g.repo.clone()).or_else(|| folder(pane)).unwrap_or_default()];
            at.extend(git.map(|g| g.branch.clone()));
            if tab.splits() > 1 {
                let ids = tab.layout.all();
                let n = ids.iter().position(|&id| id == pane.id).map_or(1, |n| n + 1);
                at.push(format!("{n}/{}", ids.len()));
            }
            at.retain(|s| !s.is_empty());
            out.push(Entry {
                tab: i,
                pane: pane.id,
                run: run.clone(),
                at: at.join(" · "),
            });
        }
    }
    out
}

/// The context panel's Agents section: a header with the count and one row per agent, a click
/// going to its pane; `None` while no agent runs.
pub fn section(s: &State) -> Option<El> {
    let entries = entries(&s.tabs);
    if entries.is_empty() {
        return None;
    }
    let now = Instant::now();
    let header = row()
        .w_full()
        .h(22.0)
        .gap(8.0)
        .center_y()
        .child(
            icon(&icons::SPARKLES, 14.0)
                .color(color(p().faint))
                .icon_stroke_scale(0.875),
        )
        .child(
            text(crate::t!("agents.title"))
                .font(ui(font::BODY, 600.0))
                .color(color(p().fg))
                .max_lines(1),
        )
        .child(el().grow(1.0))
        .child(
            text(entries.len().to_string())
                .font(ui(font::LABEL, 400.0))
                .color(color(p().faint)),
        );
    let rows = entries.into_iter().map(|e| {
        let Entry { tab, pane, run, at } = e;
        let key = format!("context-agent-{tab}-{pane}");
        let lead = mark(&run, format!("{key}-mark")).unwrap_or_else(|| el().w(7.0).h(7.0));
        let first = row()
            .w_full()
            .gap(8.0)
            .center_y()
            .child(el().w(12.0).center().child(lead))
            .child(
                text(run.name.clone())
                    .font(ui(font::BODY, 500.0))
                    .color(color(p().fg))
                    .max_lines(1),
            )
            .child(
                text(state_text(&run, now))
                    .font(ui(font::LABEL, 400.0))
                    .color(color(ink(&run)))
                    .max_lines(1)
                    .shrink(),
            )
            .child(el().grow(1.0))
            .children(time_text(&run, now).map(|t| {
                text(t)
                    .font(mono(font::LABEL, 400.0))
                    .color(color(p().faint))
                    .max_lines(1)
            }));
        let second = [run.task.clone(), Some(at)]
            .into_iter()
            .flatten()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" · ");
        rune::col()
            .key(key)
            .w_full()
            .px(6.0)
            .py(5.0)
            .gap(2.0)
            .radius(radius::MD)
            .hover(color(p().hover))
            .label(crate::t!("agents.go-to", agent = run.name))
            .on_press(crate::chrome::ask(Intent::FocusPane(tab, pane)))
            .child(first)
            .child(
                text(second)
                    .font(mono(font::CAPTION, 400.0))
                    .color(color(p().faint))
                    .max_lines(1)
                    .ml(20.0),
            )
    });
    Some(
        rune::col()
            .key("context-section-agents")
            .w_full()
            .child(header.mb(4.0))
            .children(rows),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::activity::Activity;
    use std::time::Duration;

    fn tab_with(run: Option<Run>) -> Tab {
        let mut tab = Tab::new(Vec::new(), None, (10, 2));
        tab.set_activity(Activity {
            run,
            ..Activity::default()
        });
        tab
    }

    #[test]
    fn the_panel_lists_one_row_per_agent_and_nothing_without_agents() {
        let now = Instant::now();
        assert!(entries(&[tab_with(None), tab_with(None)]).is_empty());
        let tabs = [
            tab_with(None),
            tab_with(Some(Run::new("claude", Some("Fix login".into()), now))),
        ];
        let list = entries(&tabs);
        assert_eq!(list.len(), 1);
        assert_eq!((list[0].tab, list[0].run.name.as_str()), (1, "claude"));
    }

    #[test]
    fn rows_say_the_task_or_the_state() {
        let start = Instant::now();
        let now = start + Duration::from_secs(12 * 60);
        let mut run = Run::new("claude", Some("Fix login".into()), start);
        assert_eq!(line_text(&run, Some("terminal"), now), "Fix login");
        assert_eq!(time_text(&run, now).as_deref(), Some("12m"));
        run.task = None;
        assert_eq!(line_text(&run, Some("terminal"), now), "terminal");
        run.state = AgentState::Waiting;
        assert_eq!(line_text(&run, Some("terminal"), now), "waiting · terminal");
        run.state = AgentState::Finished;
        run.since = start + Duration::from_secs(10 * 60);
        assert_eq!(line_text(&run, None, now), "finished 2m ago");
        assert_eq!(time_text(&run, now), None);
        run.state = AgentState::Failed(2);
        assert_eq!(line_text(&run, None, now), "failed · exit 2");
        run.ended = true;
        assert_eq!(line_text(&run, None, now), "claude · failed · exit 2");
    }
}
