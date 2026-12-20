//! Command blocks: each prompt, the command typed at it, the output it printed, its exit status
//! and how long it ran, read from the shell's OSC 133 marks. Lines are absolute: counted from
//! the first line the terminal ever kept, so they stay put while history scrolls and is trimmed.
//! The terminal thread keeps the blocks and hands the UI the few on screen; [`gutter`] draws
//! their marks.

pub mod gutter;
pub mod send;

use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// An OSC 133 mark.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    /// `A`: the prompt starts.
    Prompt,
    /// `B`: the prompt ends and the command line starts.
    Input,
    /// `C`: the command runs; its output starts.
    Command,
    /// `D`: the command ended, with its exit status when given.
    End(Option<i32>),
}

/// Commands that run at least this long show how long they took.
pub const SLOW: Duration = Duration::from_secs(2);

/// The most blocks kept; older ones are dropped.
const MAX_BLOCKS: usize = 10_000;

/// One prompt and the command run from it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Block {
    pub id: u64,
    /// The prompt's first line.
    pub prompt: u64,
    /// Where the command line starts: line and column.
    pub input: Option<(u64, u16)>,
    /// The command line as typed, once it runs.
    pub command: Option<String>,
    /// The output's first line, once the command runs.
    pub output: Option<u64>,
    /// The line after the block's last, once the command ended.
    pub end: Option<u64>,
    /// The exit status, once the command ended and when the shell gave one.
    pub exit: Option<i32>,
    started: Option<Instant>,
    /// How long the command ran, once it ended.
    pub took: Option<Duration>,
}

impl Block {
    /// Whether the command ended with a non-zero status.
    pub fn failed(&self) -> bool {
        self.exit.is_some_and(|c| c != 0)
    }

    /// Whether the command is still running.
    pub fn running(&self) -> bool {
        self.output.is_some() && self.end.is_none()
    }

    /// The output's lines, `from..to`, once the command ended.
    pub fn output_lines(&self) -> Option<(u64, u64)> {
        Some((self.output?, self.end?.max(self.output?)))
    }
}

/// A block on screen, in viewport rows: `top..bottom`, either may lie off screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shown {
    pub id: u64,
    pub top: i64,
    pub bottom: i64,
    pub exit: Option<i32>,
    pub running: bool,
    /// How long the command ran, when it ended and ran for at least [`SLOW`].
    pub took: Option<Duration>,
}

/// The blocks of one terminal, oldest first.
#[derive(Debug, Default)]
pub struct Blocks {
    list: VecDeque<Block>,
    next: u64,
}

impl Blocks {
    /// Applies `mark`, sent with the cursor at `line` and `col`, at `now`. `command` reads the
    /// command line from where it starts to the line before the output.
    pub fn mark(
        &mut self,
        mark: Mark,
        (line, col): (u64, u16),
        now: Instant,
        command: impl FnOnce((u64, u16), u64) -> String,
    ) {
        match mark {
            Mark::Prompt => {
                // A prompt drawn again without a command run from it (an empty line, Ctrl+C)
                // replaces the open one.
                if self.list.back().is_some_and(|b| b.output.is_none()) {
                    self.list.pop_back();
                }
                // A command that never reported its end (the shell without integration came
                // back some other way) ends where the new prompt starts.
                if let Some(b) = self.list.back_mut()
                    && b.end.is_none()
                {
                    b.end = Some(line.max(b.output.unwrap_or(b.prompt)));
                }
                self.list.push_back(Block {
                    id: self.next,
                    prompt: line,
                    input: None,
                    command: None,
                    output: None,
                    end: None,
                    exit: None,
                    started: None,
                    took: None,
                });
                self.next += 1;
                if self.list.len() > MAX_BLOCKS {
                    self.list.pop_front();
                }
            }
            Mark::Input => {
                if let Some(b) = self.list.back_mut().filter(|b| b.output.is_none()) {
                    b.input = Some((line, col));
                }
            }
            Mark::Command => {
                if let Some(b) = self.list.back_mut().filter(|b| b.output.is_none()) {
                    let from = b.input.unwrap_or((b.prompt, 0));
                    let text = if line > from.0 {
                        command(from, line)
                    } else {
                        String::new()
                    };
                    b.command = Some(text.trim().to_string());
                    b.output = Some(line.max(from.0));
                    b.started = Some(now);
                }
            }
            Mark::End(exit) => {
                if let Some(b) = self.list.back_mut().filter(|b| b.running()) {
                    // The output ends on the line before the cursor, or on the cursor's line
                    // when the last line was left unfinished.
                    let last = if col == 0 { line } else { line + 1 };
                    b.end = Some(last.max(b.output.unwrap_or(b.prompt)));
                    b.exit = exit;
                    b.took = b.started.map(|t| now.saturating_duration_since(t));
                }
            }
        }
    }

    /// Moves the open block's start past the blank lines its prompt began with (a prompt that
    /// starts with a newline, to keep it apart from the output above), so its mark sits beside
    /// the prompt's first drawn line. `blank` says whether a line is empty.
    pub fn skip_blank_prompt_lines(&mut self, blank: impl Fn(u64) -> bool) {
        if let Some(b) = self.list.back_mut().filter(|b| b.output.is_none())
            && let Some((input, _)) = b.input
        {
            while b.prompt < input && blank(b.prompt) {
                b.prompt += 1;
            }
        }
    }

    /// Drops the blocks that ended above `first`, the oldest line still kept.
    pub fn trim(&mut self, first: u64) {
        while self.list.front().is_some_and(|b| b.end.is_some_and(|e| e <= first)) {
            self.list.pop_front();
        }
    }

    pub fn clear(&mut self) {
        self.list.clear();
    }

    pub fn get(&self, id: u64) -> Option<&Block> {
        let i = self.list.partition_point(|b| b.id < id);
        self.list.get(i).filter(|b| b.id == id)
    }

    /// The newest block whose command ended.
    pub fn last_finished(&self) -> Option<&Block> {
        self.list.iter().rev().find(|b| b.end.is_some() && b.output.is_some())
    }

    /// The open block, waiting at its prompt for a command.
    pub fn at_prompt(&self) -> Option<&Block> {
        self.list.back().filter(|b| b.output.is_none())
    }

    /// The block `id`, or the newest that ended when `id` is `None`.
    pub fn pick(&self, id: Option<u64>) -> Option<&Block> {
        match id {
            Some(id) => self.get(id),
            None => self.last_finished(),
        }
    }

    /// The nearest failed block that starts above `line` (`up`) or below it.
    pub fn failed(&self, line: u64, up: bool) -> Option<&Block> {
        let i = self.list.partition_point(|b| b.prompt < line);
        if up {
            self.list.range(..i).rev().find(|b| b.failed())
        } else {
            self.list.range(i..).find(|b| b.prompt > line && b.failed())
        }
    }

    /// The blocks that overlap the `rows` lines from `top`, in viewport rows. A block with no
    /// end yet runs to `cursor`, the cursor's line. Only looks at the blocks near the screen.
    pub fn shown(&self, top: u64, rows: u64, cursor: u64) -> Vec<Shown> {
        let bottom = top + rows;
        let from = self.list.partition_point(|b| b.end.is_some_and(|e| e <= top));
        let mut out = Vec::new();
        for b in self.list.range(from..) {
            if b.prompt >= bottom {
                break;
            }
            let end = b.end.unwrap_or(cursor + 1).max(b.prompt + 1);
            if end <= top {
                continue;
            }
            out.push(Shown {
                id: b.id,
                top: b.prompt as i64 - top as i64,
                bottom: end as i64 - top as i64,
                exit: b.exit,
                running: b.running(),
                took: b.took.filter(|t| *t >= SLOW),
            });
        }
        out
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.list.len()
    }
}

/// A duration as the gutter writes it: `3s`, `1m 05s`, `2h 03m`.
pub fn took(d: Duration) -> String {
    let s = d.as_secs();
    match s {
        0..60 => format!("{s}s"),
        60..3600 => format!("{}m {:02}s", s / 60, s % 60),
        _ => format!("{}h {:02}m", s / 3600, s / 60 % 60),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs one command: prompt at `line`, typed on the same line, `out` lines of output.
    fn run(blocks: &mut Blocks, line: u64, cmd: &str, out: u64, exit: i32, t: Instant, secs: u64) -> u64 {
        blocks.mark(Mark::Prompt, (line, 0), t, |_, _| unreachable!());
        blocks.mark(Mark::Input, (line, 2), t, |_, _| unreachable!());
        blocks.mark(Mark::Command, (line + 1, 0), t, |from, to| {
            assert_eq!((from, to), ((line, 2), line + 1));
            cmd.to_string()
        });
        let end = line + 1 + out;
        blocks.mark(
            Mark::End(Some(exit)),
            (end, 0),
            t + Duration::from_secs(secs),
            |_, _| unreachable!(),
        );
        end
    }

    #[test]
    fn a_command_becomes_a_block_with_its_output_status_and_time() {
        let mut blocks = Blocks::default();
        let t = Instant::now();
        let next = run(&mut blocks, 0, " ls -la ", 3, 0, t, 1);
        let b = blocks.last_finished().unwrap();
        assert_eq!(b.command.as_deref(), Some("ls -la"));
        assert_eq!((b.prompt, b.output_lines()), (0, Some((1, 4))));
        assert_eq!(
            (b.exit, b.failed(), b.took),
            (Some(0), false, Some(Duration::from_secs(1)))
        );
        assert_eq!(next, 4);
        blocks.mark(Mark::Prompt, (next, 0), t, |_, _| unreachable!());
        assert_eq!(blocks.at_prompt().map(|b| b.prompt), Some(4));
        assert_eq!(blocks.last_finished().map(|b| b.id), Some(0));
    }

    #[test]
    fn an_unfinished_last_line_belongs_to_the_output() {
        let mut blocks = Blocks::default();
        let t = Instant::now();
        blocks.mark(Mark::Prompt, (5, 0), t, |_, _| unreachable!());
        blocks.mark(Mark::Command, (6, 0), t, |from, _| {
            assert_eq!(from, (5, 0), "without B the command line starts with the prompt");
            "$ printf x".into()
        });
        blocks.mark(Mark::End(None), (6, 1), t, |_, _| unreachable!());
        let b = blocks.last_finished().unwrap();
        assert_eq!((b.output_lines(), b.exit, b.failed()), (Some((6, 7)), None, false));
    }

    #[test]
    fn a_prompt_drawn_again_replaces_the_empty_one() {
        let mut blocks = Blocks::default();
        let t = Instant::now();
        for line in 0..3 {
            blocks.mark(Mark::Prompt, (line, 0), t, |_, _| unreachable!());
        }
        assert_eq!(blocks.len(), 1);
        assert_eq!(blocks.at_prompt().map(|b| b.prompt), Some(2));
        assert_eq!(blocks.last_finished(), None);
    }

    #[test]
    fn a_block_starts_past_the_blank_lines_its_prompt_begins_with() {
        let mut blocks = Blocks::default();
        let t = Instant::now();
        // A prompt that prints its own leading newline after the mark, as starship does.
        blocks.mark(Mark::Prompt, (4, 0), t, |_, _| unreachable!());
        blocks.mark(Mark::Input, (6, 2), t, |_, _| unreachable!());
        blocks.skip_blank_prompt_lines(|line| line == 4);
        assert_eq!(blocks.at_prompt().map(|b| b.prompt), Some(5));
        // An all-blank prompt stops at the command line.
        blocks.mark(Mark::Prompt, (8, 0), t, |_, _| unreachable!());
        blocks.mark(Mark::Input, (9, 0), t, |_, _| unreachable!());
        blocks.skip_blank_prompt_lines(|_| true);
        assert_eq!(blocks.at_prompt().map(|b| b.prompt), Some(9));
    }

    #[test]
    fn a_command_without_an_end_closes_at_the_next_prompt() {
        let mut blocks = Blocks::default();
        let t = Instant::now();
        blocks.mark(Mark::Prompt, (0, 0), t, |_, _| unreachable!());
        blocks.mark(Mark::Command, (1, 0), t, |_, _| "exec bash".into());
        assert!(blocks.get(0).unwrap().running());
        blocks.mark(Mark::Prompt, (9, 0), t, |_, _| unreachable!());
        let b = blocks.get(0).unwrap();
        assert_eq!((b.end, b.exit, b.running()), (Some(9), None, false));
    }

    #[test]
    fn failed_commands_are_found_above_and_below_a_line() {
        let mut blocks = Blocks::default();
        let t = Instant::now();
        let mut line = 0;
        for exit in [0, 1, 0, 2, 0] {
            line = run(&mut blocks, line, "x", 2, exit, t, 0);
        }
        // Prompts at 0, 3, 6, 9, 12; the second and fourth failed.
        assert_eq!(blocks.failed(12, true).map(|b| b.prompt), Some(9));
        assert_eq!(blocks.failed(9, true).map(|b| b.prompt), Some(3));
        assert_eq!(blocks.failed(3, true), None);
        assert_eq!(blocks.failed(0, false).map(|b| b.prompt), Some(3));
        assert_eq!(blocks.failed(3, false).map(|b| b.prompt), Some(9));
        assert_eq!(blocks.failed(9, false), None);
    }

    #[test]
    fn only_blocks_on_screen_are_shown_with_slow_times() {
        let mut blocks = Blocks::default();
        let t = Instant::now();
        let mut line = 0;
        for (exit, secs) in [(0, 0), (1, 5), (0, 0)] {
            line = run(&mut blocks, line, "x", 4, exit, t, secs);
        }
        blocks.mark(Mark::Prompt, (line, 0), t, |_, _| unreachable!());
        // Blocks at 0..5, 5..10, 10..15 and the open one from 15.
        let shown = blocks.shown(7, 10, 15);
        assert_eq!(shown.iter().map(|s| s.id).collect::<Vec<_>>(), vec![1, 2, 3]);
        assert_eq!((shown[0].top, shown[0].bottom), (-2, 3));
        assert_eq!((shown[0].exit, shown[0].took), (Some(1), Some(Duration::from_secs(5))));
        assert_eq!(shown[1].took, None, "a quick command shows no time");
        assert_eq!(
            (shown[2].top, shown[2].bottom),
            (8, 9),
            "the open block runs to the cursor"
        );
        assert_eq!(blocks.shown(100, 10, 15).len(), 0);
    }

    #[test]
    fn trimmed_history_drops_its_blocks() {
        let mut blocks = Blocks::default();
        let t = Instant::now();
        let mut line = 0;
        for _ in 0..4 {
            line = run(&mut blocks, line, "x", 1, 0, t, 0);
        }
        blocks.trim(5);
        assert_eq!(blocks.len(), 2, "blocks ending at 2 and 4 go");
        assert_eq!(blocks.get(0), None);
        assert_eq!(blocks.get(2).map(|b| b.prompt), Some(4));
        assert_eq!(blocks.pick(None).map(|b| b.id), Some(3));
        assert_eq!(blocks.pick(Some(2)).map(|b| b.id), Some(2));
    }

    #[test]
    fn durations_read_short() {
        assert_eq!(took(Duration::from_millis(2900)), "2s");
        assert_eq!(took(Duration::from_secs(65)), "1m 05s");
        assert_eq!(took(Duration::from_secs(7380)), "2h 03m");
    }
}
