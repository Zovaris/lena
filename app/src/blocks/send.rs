//! Send to agent (⌥⌘↩): a command block, its command line and output, pasted into a coding
//! agent's pane as a fenced block, so the agent reads what ran and what it said. It pastes and
//! does not press Return, so you can add a word before sending, and focus moves to that pane.
//! With one agent it goes there; with more, a picker lists them.

use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::Instant;

use crate::State;
use crate::chrome::agents;
use crate::picker::{Item, Kind, Pick, Picker};
use crate::process::Process;
use crate::tab::PaneAt;
use crate::vt::{BlockText, Sent};

/// The most output lines sent: the last ones, where the error usually is.
pub const MAX_LINES: usize = 200;

/// The block as the agent gets it: a fenced block with the command after `$ ` and the last
/// [`MAX_LINES`] lines of its output, with a note of how many came before. The fence is longer
/// than any run of backticks inside, so the output cannot close it early.
pub fn payload(command: &str, output: &str) -> String {
    let output = output.trim_end_matches(['\n', '\r', ' ']);
    let lines: Vec<&str> = output.lines().collect();
    let skipped = lines.len().saturating_sub(MAX_LINES);
    let longest = command
        .split(|c| c != '`')
        .chain(output.split(|c| c != '`'))
        .map(str::len)
        .max()
        .unwrap_or(0);
    let fence = "`".repeat(longest.max(2) + 1);
    let mut out = format!("{fence}console\n$ {}\n", command.trim());
    if skipped > 0 {
        out.push_str(&crate::t!("agents.lines-skipped", count = skipped));
        out.push('\n');
    }
    for line in &lines[skipped..] {
        out.push_str(line);
        out.push('\n');
    }
    out.push_str(&fence);
    out.push('\n');
    out
}

/// One run of an agent: its pane, and when it started, so a later program in the same pane is
/// not taken for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Agent {
    pub at: PaneAt,
    pub name: String,
    pub started: Instant,
    /// The process that led the pane's foreground when the run was seen.
    pub process: Option<Process>,
}

/// Text on its way to an agent.
pub struct Sending {
    agent: String,
    sent: Receiver<Sent>,
}

/// An agent a block can go to: a live run in another pane than the focused one.
#[derive(Debug, Clone, PartialEq)]
pub struct Target {
    pub agent: Agent,
    pub title: String,
    pub detail: String,
}

/// The agents still running, but the one in the focused pane.
pub fn targets(s: &State) -> Vec<Target> {
    let focused = (s.active, s.tabs[s.active].layout.focus);
    agents::entries(&s.tabs)
        .into_iter()
        .filter(|e| !e.run.ended && (e.tab, e.pane) != focused)
        .map(|e| Target {
            agent: Agent {
                at: (s.tabs[e.tab].id, e.pane),
                name: e.run.name.clone(),
                started: e.run.started,
                process: e.run.process,
            },
            title: e.run.name.clone(),
            detail: [e.run.task.clone(), Some(e.at)]
                .into_iter()
                .flatten()
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(" · "),
        })
        .collect()
}

/// Sends the focused pane's picked block (or its last command) to an agent: straight to the
/// only one, or through a picker of them. False when there is no block or no agent.
pub fn start(s: &mut State) -> bool {
    let pane = s.tabs[s.active].focused();
    let Some(term) = &pane.term else { return false };
    let Some(command) = term.block_text(BlockText::Command, pane.block) else {
        return false;
    };
    let output = term.block_text(BlockText::Output, pane.block).unwrap_or_default();
    let text = payload(&command, &output);
    let targets = targets(s);
    match targets.as_slice() {
        [] => false,
        [one] => {
            deliver(s, &one.agent, text);
            true
        }
        _ => {
            s.open(crate::app::Overlay::Picker(picker(&targets, &text)));
            true
        }
    }
}

/// The picker of agents to send `text` to.
pub fn picker(targets: &[Target], text: &str) -> Picker {
    let items = targets
        .iter()
        .map(|t| Item {
            title: t.title.clone(),
            detail: t.detail.clone(),
            pick: Pick::SendTo {
                agent: t.agent.clone(),
                text: text.to_string(),
            },
            source: None,
            online: None,
            card: None,
        })
        .collect();
    Picker::new(Kind::Agents, items)
}

/// Focuses the agent's pane and pastes `text` into it, without Return, only while that run holds
/// the terminal: whoever owns the PTY looks again as it writes, since the agent may have ended
/// after anything known here. [`poll`] tells when the text did not get there.
pub fn deliver(s: &mut State, agent: &Agent, text: String) {
    let live = s
        .pane_at(agent.at)
        .and_then(|p| p.activity().run.as_ref())
        .is_some_and(|r| !r.ended && r.started == agent.started);
    let Some(i) = s.tab_at(agent.at.0).filter(|_| live) else {
        s.say(crate::t!("agents.gone", agent = agent.name));
        return;
    };
    s.focus_pane(i, agent.at.1);
    let pane = s.tabs[i].focused_mut();
    pane.selection = None;
    let sent = pane
        .term
        .as_ref()
        .zip(agent.process)
        .map(|(term, leader)| term.deliver(text, agent.name.clone(), leader));
    match sent {
        Some(sent) => s.sending.push(Sending {
            agent: agent.name.clone(),
            sent,
        }),
        None => s.say(crate::t!("agents.unconfirmed", agent = agent.name)),
    }
}

/// Takes the answers about text on its way to agents, and says when it did not get there; true
/// when it said something.
pub fn poll(s: &mut State) -> bool {
    let mut problem = None;
    s.sending.retain(|on| {
        let agent = &on.agent;
        let message = match on.sent.try_recv() {
            Err(TryRecvError::Empty) => return true,
            Ok(Sent::Done) => return false,
            // The terminal ended before it answered.
            Ok(Sent::Gone) | Err(TryRecvError::Disconnected) => crate::t!("agents.gone", agent = agent),
            Ok(Sent::Partly) => crate::t!("agents.partly", agent = agent),
            Ok(Sent::Unconfirmed) => crate::t!("agents.unconfirmed", agent = agent),
            Ok(Sent::NoPaste) => crate::t!("agents.no-paste", agent = agent),
            Ok(Sent::OldServer) => crate::t!("agents.old-server", agent = agent),
        };
        problem = Some(message.to_string());
        false
    });
    let Some(problem) = problem else { return false };
    s.say(problem);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_block_goes_as_a_fenced_command_and_its_output() {
        assert_eq!(
            payload("cargo test\n", "running 2 tests\nok\n\n"),
            "```console\n$ cargo test\nrunning 2 tests\nok\n```\n"
        );
        assert_eq!(payload("true", ""), "```console\n$ true\n```\n");
    }

    #[test]
    fn long_output_keeps_its_last_lines() {
        let output: String = (1..=250).map(|n| format!("line {n}\n")).collect();
        let sent = payload("seq", &output);
        let lines: Vec<&str> = sent.lines().collect();
        assert_eq!(lines[1], "$ seq");
        assert_eq!(lines[2], "… 50 earlier lines left out");
        assert_eq!(lines[3], "line 51");
        assert_eq!(lines[lines.len() - 2], "line 250");
        assert_eq!(lines.len(), 1 + 1 + 1 + MAX_LINES + 1);
    }

    #[test]
    fn backticks_in_the_output_get_a_longer_fence() {
        let sent = payload("cat README.md", "```rust\nfn main() {}\n```");
        assert!(sent.starts_with("````console\n"), "{sent}");
        assert!(sent.ends_with("\n````\n"));
    }
}
