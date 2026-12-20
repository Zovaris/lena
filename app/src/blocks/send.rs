//! Send to agent (⌥⌘↩): a command block, its command line and output, pasted into a coding
//! agent's pane as a fenced block, so the agent reads what ran and what it said. It pastes and
//! does not press Return, so you can add a word before sending, and focus moves to that pane.
//! With one agent it goes there; with more, a picker lists them.

use crate::State;
use crate::chrome::agents;
use crate::panes::PaneId;
use crate::picker::{Item, Kind, Pick, Picker};
use crate::vt::BlockText;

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

/// An agent a block can go to: a live run in another pane than the focused one.
#[derive(Debug, Clone, PartialEq)]
pub struct Target {
    pub tab: usize,
    pub pane: PaneId,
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
            tab: e.tab,
            pane: e.pane,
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
            deliver(s, one.tab, one.pane, text);
            true
        }
        _ => {
            (s.modal, s.help) = (false, None);
            s.picker = Some(picker(&targets, &text));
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
                tab: t.tab,
                pane: t.pane,
                text: text.to_string(),
            },
            source: None,
            online: None,
            card: None,
        })
        .collect();
    Picker::new(Kind::Agents, items)
}

/// Focuses the agent's pane and pastes `text` into it, bracketed when the agent asked for it,
/// without Return.
pub fn deliver(s: &mut State, tab: usize, pane: PaneId, text: String) {
    s.focus_pane(tab, pane);
    if let Some(pane) = s.tabs.get_mut(tab).and_then(|t| t.pane_mut(pane)) {
        pane.selection = None;
        if let Some(term) = &pane.term {
            term.paste(text);
        }
    }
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
