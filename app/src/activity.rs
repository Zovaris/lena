//! What each tab is doing, for the tab bar and notifications: whether a command runs, whether
//! one finished while the tab was in the background, which coding agent runs in it and the task
//! it named, and whether something rang the bell for you.
//!
//! Two sources feed it. The terminal thread reports [`Signal`]s it read from the output (the
//! bell, OSC 0/2 titles, OSC 133 prompt marks, OSC 9/777/99 notifications); the probe reports
//! the foreground program every couple of seconds. Shells that emit OSC 133 marks get exact
//! command boundaries; the rest fall back to the probe's foreground program.

use std::path::Path;
use std::time::{Duration, Instant};

use crate::probe::Place;

/// Coding agents, by the name their binary or script goes by.
pub const AGENTS: &[&str] = &[
    "claude",
    "codex",
    "opencode",
    "pi",
    "gemini",
    "aider",
    "amp",
    "cursor-agent",
    "goose",
    "crush",
    "qwen",
];

/// A command must run at least this long for its end to be worth a notification.
pub const LONG_COMMAND: Duration = Duration::from_secs(10);

/// What a tab is doing.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Activity {
    /// A command runs in the foreground.
    pub running: bool,
    /// A command finished while the tab was in the background, and it hasn't been seen since.
    pub unseen_output: bool,
    /// The coding agent in the foreground.
    pub agent: Option<Agent>,
    /// Something rang the bell while the tab was in the background: an agent waits for you.
    pub waiting: bool,
    /// What the agent said it waits for in its last notification ("Claude needs your
    /// permission to use Bash"), until the tab is seen.
    pub reason: Option<String>,
    /// The host the foreground `ssh` connects to.
    pub ssh_host: Option<String>,
    /// The exit status of the last command, when the shell reported it.
    pub last_exit: Option<i32>,
    /// When the running command started.
    pub since: Option<Instant>,
    /// When the agent started waiting for you.
    pub waiting_since: Option<Instant>,
    /// The last command, when it failed: until another one starts.
    pub failed: Option<Failed>,
}

/// A command that ended with a non-zero status.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failed {
    /// Its name, as the probe saw it.
    pub command: Option<String>,
    pub exit: i32,
    /// How long it ran.
    pub took: Duration,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Agent {
    /// The agent's name, one of [`AGENTS`].
    pub name: String,
    /// The task it set as the terminal title ("Fix login bug"), when it set one.
    pub title: Option<String>,
}

/// Something the terminal thread read from the output.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Signal {
    Bell,
    /// OSC 0 or 2.
    Title(String),
    /// OSC 133;A: the shell drew its prompt.
    Prompt,
    /// OSC 133;C: a command started.
    CommandStart,
    /// OSC 133;D: the command ended, with its exit status when given.
    CommandEnd(Option<i32>),
    /// OSC 9, 777 or 99: the program asked for a desktop notification.
    Notify {
        title: String,
        body: String,
    },
}

/// Why a tab wants a notification.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    /// An agent rang the bell.
    Waiting,
    /// A long command finished, with its exit status when known.
    Finished(Option<i32>),
    /// The program asked for one.
    Requested,
}

/// A notification a tab asks for; whether it shows depends on focus (see `notify`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    pub reason: Reason,
    /// The agent, the command, or the program's own title.
    pub title: String,
    /// The program's own text, for [`Reason::Requested`].
    pub body: Option<String>,
    /// The name of the tab's folder.
    pub folder: Option<String>,
}

/// A tab's [`Activity`] and what it takes to keep it current.
#[derive(Debug, Default)]
pub struct Tracker {
    activity: Activity,
    /// Signals from the terminal thread not yet applied.
    queued: Vec<Signal>,
    /// The place last applied.
    place: Place,
    /// The last OSC 0/2 title.
    title: Option<String>,
    /// When the running command started.
    started: Option<Instant>,
    /// The running command's name, as the probe saw it.
    command: Option<String>,
    /// Whether the shell emits OSC 133 marks, so the probe no longer decides `running`.
    marks: bool,
}

impl Tracker {
    pub fn activity(&self) -> &Activity {
        &self.activity
    }

    /// Sets the activity outright, for scenes with fixed readings.
    pub fn set_activity(&mut self, activity: Activity) {
        self.activity = activity;
    }

    /// Keeps signals from the terminal thread until [`Self::update`].
    pub fn queue(&mut self, signals: Vec<Signal>) {
        self.queued.extend(signals);
    }

    /// Applies queued signals and the probe's latest `place`; `active` is whether the tab is the
    /// one on screen. Returns the notifications the tab asks for.
    pub fn update(&mut self, place: &Place, active: bool, now: Instant) -> Vec<Notice> {
        let mut out = Vec::new();
        if *place != self.place {
            out.extend(self.place(place, active, now));
        }
        for signal in std::mem::take(&mut self.queued) {
            out.extend(self.signal(signal, active, now));
        }
        if active {
            self.activity.waiting = false;
            self.activity.reason = None;
            self.activity.unseen_output = false;
        }
        if !self.activity.running {
            self.activity.since = None;
        } else if self.started.is_some() {
            self.activity.since = self.started;
        }
        self.activity.waiting_since = match (self.activity.waiting, self.activity.waiting_since) {
            (true, None) => Some(now),
            (true, at) => at,
            (false, _) => None,
        };
        out
    }

    fn place(&mut self, place: &Place, active: bool, now: Instant) -> Option<Notice> {
        self.place = place.clone();
        self.activity.ssh_host = place.ssh.clone();
        let agent = place.command.as_deref().and_then(agent_of);
        match (&mut self.activity.agent, agent) {
            (Some(a), Some(name)) if a.name == name => {}
            (slot, Some(name)) => {
                let title = self.title.as_deref().and_then(|t| task_title(t, name));
                *slot = Some(Agent {
                    name: name.to_string(),
                    title,
                });
            }
            (slot, None) => {
                if slot.take().is_some() {
                    self.activity.waiting = false;
                    self.activity.reason = None;
                }
            }
        }
        // A program other than an agent or ssh counts as a running command.
        let program = place
            .program
            .clone()
            .filter(|_| self.activity.agent.is_none() && place.ssh.is_none());
        if self.marks {
            if self.activity.running && program.is_some() {
                self.command = program;
            }
            return None;
        }
        match (self.activity.running, program) {
            (false, Some(p)) => {
                self.activity.running = true;
                self.activity.failed = None;
                self.started = Some(now);
                self.command = Some(p);
                None
            }
            (true, Some(p)) => {
                self.command = Some(p);
                None
            }
            (true, None) => self.finish(None, active, now),
            (false, None) => None,
        }
    }

    fn signal(&mut self, signal: Signal, active: bool, now: Instant) -> Option<Notice> {
        match signal {
            Signal::Bell => {
                let first = !self.activity.waiting;
                self.activity.waiting |= !active;
                let agent = self.activity.agent.as_ref()?;
                first.then(|| self.notice(Reason::Waiting, agent.name.clone(), None))
            }
            Signal::Title(title) => {
                if let Some(agent) = &mut self.activity.agent {
                    agent.title = task_title(&title, &agent.name);
                }
                self.title = Some(title);
                None
            }
            Signal::CommandStart => {
                self.marks = true;
                self.activity.running = true;
                self.activity.failed = None;
                self.started = Some(now);
                self.command = None;
                None
            }
            Signal::CommandEnd(exit) => {
                self.marks = true;
                self.activity.last_exit = exit;
                self.finish(exit, active, now)
            }
            Signal::Prompt => {
                self.marks = true;
                self.finish(None, active, now)
            }
            Signal::Notify { title, body } => {
                if self.activity.agent.is_some() && !active {
                    let said = if body.is_empty() { &title } else { &body };
                    self.activity.reason = (!said.is_empty()).then(|| said.clone());
                }
                let title = match (title.is_empty(), &self.activity.agent) {
                    (false, _) => title,
                    (true, Some(agent)) => agent.name.clone(),
                    (true, None) => self.command.clone().unwrap_or_else(|| "Terminal".into()),
                };
                Some(self.notice(Reason::Requested, title, Some(body)))
            }
        }
    }

    /// Ends the running command, if one runs.
    fn finish(&mut self, exit: Option<i32>, active: bool, now: Instant) -> Option<Notice> {
        if !self.activity.running {
            return None;
        }
        self.activity.running = false;
        if !active {
            self.activity.unseen_output = true;
        }
        let started = self.started.take()?;
        let command = self.command.take();
        if let Some(code) = exit.filter(|c| *c != 0) {
            self.activity.failed = Some(Failed {
                command: command.clone(),
                exit: code,
                took: now.duration_since(started),
            });
        }
        (now.duration_since(started) >= LONG_COMMAND).then(|| {
            let title = command.unwrap_or_else(|| "Command".into());
            self.notice(Reason::Finished(exit), title, None)
        })
    }

    fn notice(&self, reason: Reason, title: String, body: Option<String>) -> Notice {
        Notice {
            reason,
            title,
            body,
            folder: self.place.cwd.as_deref().and_then(folder),
        }
    }
}

fn folder(cwd: &Path) -> Option<String> {
    cwd.file_name().map(|n| n.to_string_lossy().into_owned())
}

/// The coding agent a command line runs: by the program's name, or, for native installs named
/// after their version and for node/bun/python wrappers, by the executable path and first args.
pub fn agent_of(command: &str) -> Option<&'static str> {
    for (i, word) in command.split_whitespace().take(4).enumerate() {
        let base = word.rsplit('/').next().unwrap_or(word);
        let base = if i == 0 { base.trim_start_matches('-') } else { base };
        let base = [".mjs", ".cjs", ".js", ".exe"]
            .iter()
            .find_map(|ext| base.strip_suffix(ext))
            .unwrap_or(base);
        if let Some(agent) = AGENTS.iter().find(|a| **a == base) {
            return Some(agent);
        }
        if let Some(agent) = AGENTS.iter().find(|a| {
            [format!("/{a}/"), format!("/{a}-"), format!("/.{a}/")]
                .iter()
                .any(|p| word.contains(p.as_str()))
        }) {
            return Some(agent);
        }
    }
    None
}

/// The task an agent named in the terminal title, without the status glyph in front
/// ("✳ Fix login bug" → "Fix login bug"); `None` for a title that is just the agent's name or a
/// path.
pub fn task_title(title: &str, agent: &str) -> Option<String> {
    let title = title.trim();
    let stripped = match title.split_once(char::is_whitespace) {
        Some((head, rest)) if !head.chars().any(|c| c.is_alphanumeric() || "([\"'".contains(c)) => rest.trim(),
        _ => title,
    };
    let useless = stripped.is_empty()
        || stripped.to_lowercase().contains(agent)
        || stripped.contains('/')
        || stripped.contains('~');
    (!useless).then(|| stripped.to_string())
}

/// Picks OSC 133 and OSC 99 out of raw PTY output, which libghostty-vt parses but does not
/// report. Keeps its place across reads, since a sequence can be split between two.
#[derive(Debug, Default)]
pub struct OscScanner {
    state: Scan,
    buf: Vec<u8>,
    /// An OSC 99 notification sent in parts: title and body so far.
    kitty: (String, String),
    /// The OSC 133 mark the last byte completed, for [`Self::feed_until_mark`].
    mark: Option<crate::blocks::Mark>,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum Scan {
    #[default]
    Ground,
    Esc,
    Osc,
    OscEsc,
}

/// The longest OSC payload kept; longer ones are skipped.
const MAX_OSC: usize = 4096;

impl OscScanner {
    /// Reads `bytes`, pushing the signals they complete onto `out`.
    #[cfg(test)]
    pub fn feed(&mut self, bytes: &[u8], out: &mut Vec<Signal>) {
        let mut rest = bytes;
        while !rest.is_empty() {
            let (n, _) = self.feed_until_mark(rest, out);
            rest = &rest[n..];
        }
    }

    /// Reads `bytes` up to and including the end of the first OSC 133 mark in them, pushing
    /// the signals they complete onto `out`; returns how many bytes it read and the mark, so
    /// the caller can see where the cursor stood when the shell sent it.
    pub fn feed_until_mark(&mut self, bytes: &[u8], out: &mut Vec<Signal>) -> (usize, Option<crate::blocks::Mark>) {
        for (i, &b) in bytes.iter().enumerate() {
            self.state = match (self.state, b) {
                (Scan::Ground, 0x1b) => Scan::Esc,
                (Scan::Ground, _) => Scan::Ground,
                (Scan::Esc, b']') => {
                    self.buf.clear();
                    Scan::Osc
                }
                (Scan::Esc, 0x1b) => Scan::Esc,
                (Scan::Esc, _) => Scan::Ground,
                (Scan::Osc, 0x07) => {
                    self.end(out);
                    Scan::Ground
                }
                (Scan::Osc, 0x1b) => Scan::OscEsc,
                (Scan::Osc, _) => {
                    if self.buf.len() < MAX_OSC {
                        self.buf.push(b);
                    }
                    Scan::Osc
                }
                (Scan::OscEsc, b'\\') => {
                    self.end(out);
                    Scan::Ground
                }
                (Scan::OscEsc, b']') => {
                    self.buf.clear();
                    Scan::Osc
                }
                (Scan::OscEsc, _) => Scan::Ground,
            };
            if let Some(mark) = self.mark.take() {
                return (i + 1, Some(mark));
            }
        }
        (bytes.len(), None)
    }

    fn end(&mut self, out: &mut Vec<Signal>) {
        if self.buf.len() >= MAX_OSC {
            return;
        }
        let payload = String::from_utf8_lossy(&self.buf).into_owned();
        if let Some(mark) = payload.strip_prefix("133;") {
            use crate::blocks::Mark;
            let mut parts = mark.split(';');
            self.mark = match parts.next() {
                Some("A") => Some(Mark::Prompt),
                Some("B") => Some(Mark::Input),
                Some("C") => Some(Mark::Command),
                Some("D") => Some(Mark::End(parts.next().and_then(|s| s.trim().parse().ok()))),
                _ => None,
            };
            match self.mark {
                Some(Mark::Prompt) => out.push(Signal::Prompt),
                Some(Mark::Command) => out.push(Signal::CommandStart),
                Some(Mark::End(code)) => out.push(Signal::CommandEnd(code)),
                _ => {}
            }
        } else if let Some(rest) = payload.strip_prefix("99;") {
            self.kitty(rest, out);
        }
    }

    /// OSC 99 (kitty): `99;key=value:key=value;payload`, where `p` says whether the payload is
    /// the title or the body and `d=0` says more parts follow.
    fn kitty(&mut self, rest: &str, out: &mut Vec<Signal>) {
        let (meta, text) = rest.split_once(';').unwrap_or((rest, ""));
        let mut done = true;
        let mut body = false;
        for kv in meta.split(':') {
            match kv.split_once('=') {
                Some(("d", "0")) => done = false,
                Some(("p", "body")) => body = true,
                Some(("p", "title")) => body = false,
                Some(("p", _)) => return,
                _ => {}
            }
        }
        let slot = if body { &mut self.kitty.1 } else { &mut self.kitty.0 };
        slot.push_str(text);
        if done {
            let (title, body) = std::mem::take(&mut self.kitty);
            out.push(Signal::Notify { title, body });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn agents_are_found_by_name_path_or_wrapper_args() {
        assert_eq!(agent_of("claude --resume"), Some("claude"));
        assert_eq!(agent_of("-claude"), Some("claude"));
        assert_eq!(
            agent_of("/Users/me/.local/share/claude/versions/2.1.326"),
            Some("claude")
        );
        assert_eq!(
            agent_of("node /opt/homebrew/lib/node_modules/@openai/codex/bin/codex.js"),
            Some("codex")
        );
        assert_eq!(agent_of("bun /Users/me/.bun/bin/opencode"), Some("opencode"));
        assert_eq!(agent_of("/usr/local/bin/cursor-agent"), Some("cursor-agent"));
        assert_eq!(agent_of("python3 -m aider"), Some("aider"));
        assert_eq!(agent_of("nvim pi.md"), None);
        assert_eq!(agent_of("cargo build"), None);
        assert_eq!(agent_of("vim notes claude.md other words beyond"), None);
    }

    #[test]
    fn task_titles_drop_the_glyph_and_skip_names_and_paths() {
        assert_eq!(
            task_title("✳ Fix login bug", "claude").as_deref(),
            Some("Fix login bug")
        );
        assert_eq!(
            task_title("⠐ Fix login bug", "claude").as_deref(),
            Some("Fix login bug")
        );
        assert_eq!(
            task_title("Refactor (part 2)", "codex").as_deref(),
            Some("Refactor (part 2)")
        );
        assert_eq!(task_title("✳ Claude Code", "claude"), None);
        assert_eq!(task_title("~/Codes/terminal", "claude"), None);
        assert_eq!(task_title("", "claude"), None);
    }

    fn place(program: Option<&str>) -> Place {
        Place {
            cwd: Some(PathBuf::from("/Users/me/Codes/terminal")),
            program: program.map(|p| p.split_whitespace().next().unwrap().to_string()),
            command: program.map(Into::into),
            ..Place::default()
        }
    }

    #[test]
    fn a_long_command_from_the_probe_notifies_when_it_ends_in_the_background() {
        let mut t = Tracker::default();
        let start = Instant::now();
        assert!(t.update(&place(Some("cargo build")), true, start).is_empty());
        assert!(t.activity().running);
        let out = t.update(&place(None), false, start + Duration::from_secs(12));
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].reason, Reason::Finished(None));
        assert_eq!(out[0].title, "cargo");
        assert_eq!(out[0].folder.as_deref(), Some("terminal"));
        assert!(!t.activity().running);
        assert!(t.activity().unseen_output);
        t.update(&place(None), true, start + Duration::from_secs(13));
        assert!(!t.activity().unseen_output, "focusing the tab clears it");
    }

    #[test]
    fn a_short_command_does_not_notify() {
        let mut t = Tracker::default();
        let start = Instant::now();
        t.update(&place(Some("ls")), false, start);
        assert!(t.update(&place(None), false, start + Duration::from_secs(2)).is_empty());
        assert!(t.activity().unseen_output);
    }

    #[test]
    fn prompt_marks_decide_running_and_carry_the_exit_status() {
        let mut t = Tracker::default();
        let start = Instant::now();
        t.queue(vec![Signal::CommandStart]);
        t.update(&place(None), false, start);
        assert!(t.activity().running, "marks run even before the probe sees the program");
        t.update(&place(Some("make")), false, start + Duration::from_secs(4));
        t.update(&place(None), false, start + Duration::from_secs(6));
        assert!(t.activity().running, "the probe no longer ends a marked command");
        t.queue(vec![Signal::CommandEnd(Some(2)), Signal::Prompt]);
        let out = t.update(&place(None), false, start + Duration::from_secs(20));
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].reason, Reason::Finished(Some(2)));
        assert_eq!(out[0].title, "make");
        assert_eq!(t.activity().last_exit, Some(2));
        assert!(!t.activity().running);
    }

    #[test]
    fn an_agent_ringing_the_bell_waits_until_the_tab_is_seen() {
        let mut t = Tracker::default();
        let now = Instant::now();
        t.queue(vec![Signal::Title("✳ Fix login bug".into())]);
        t.update(&place(Some("node /usr/local/bin/claude")), true, now);
        let agent = t.activity().agent.clone().expect("claude is detected");
        assert_eq!(agent.name, "claude");
        assert_eq!(agent.title.as_deref(), Some("Fix login bug"));
        assert!(!t.activity().running, "an agent is not a running command");

        t.queue(vec![Signal::Bell]);
        let out = t.update(&place(Some("node /usr/local/bin/claude")), false, now);
        assert_eq!(out.len(), 1);
        assert_eq!((out[0].reason, out[0].title.as_str()), (Reason::Waiting, "claude"));
        assert!(t.activity().waiting);
        t.queue(vec![Signal::Bell]);
        assert!(
            t.update(&place(Some("node /usr/local/bin/claude")), false, now)
                .is_empty()
        );
        t.update(&place(Some("node /usr/local/bin/claude")), true, now);
        assert!(!t.activity().waiting);

        t.queue(vec![Signal::Title("⠂ Write tests".into())]);
        t.update(&place(Some("node /usr/local/bin/claude")), true, now);
        assert_eq!(
            t.activity().agent.as_ref().and_then(|a| a.title.as_deref()),
            Some("Write tests")
        );
        t.update(&place(None), true, now);
        assert_eq!(t.activity().agent, None);
    }

    #[test]
    fn an_agent_notification_says_why_it_waits_until_seen() {
        let mut t = Tracker::default();
        let now = Instant::now();
        let claude = place(Some("claude"));
        t.update(&claude, false, now);
        t.queue(vec![Signal::Notify {
            title: String::new(),
            body: "Claude needs your permission to use Bash".into(),
        }]);
        t.update(&claude, false, now);
        assert_eq!(
            t.activity().reason.as_deref(),
            Some("Claude needs your permission to use Bash")
        );
        t.update(&claude, true, now);
        assert_eq!(t.activity().reason, None);
    }

    #[test]
    fn a_bell_without_an_agent_flags_the_tab_but_does_not_notify() {
        let mut t = Tracker::default();
        t.queue(vec![Signal::Bell]);
        assert!(t.update(&place(None), false, Instant::now()).is_empty());
        assert!(t.activity().waiting);
    }

    #[test]
    fn ssh_is_neither_a_command_nor_an_agent() {
        let mut t = Tracker::default();
        let mut p = place(Some("ssh web-1"));
        p.ssh = Some("web-1".into());
        t.update(&p, true, Instant::now());
        assert_eq!(t.activity().ssh_host.as_deref(), Some("web-1"));
        assert!(!t.activity().running);
    }

    #[test]
    fn requested_notifications_fall_back_to_the_agent_name() {
        let mut t = Tracker::default();
        t.queue(vec![Signal::Notify {
            title: String::new(),
            body: "Needs your permission".into(),
        }]);
        let out = t.update(&place(Some("codex")), true, Instant::now());
        assert_eq!(out[0].reason, Reason::Requested);
        assert_eq!(out[0].title, "codex");
        assert_eq!(out[0].body.as_deref(), Some("Needs your permission"));
    }

    #[test]
    fn the_scanner_reads_marks_and_kitty_notifications_across_reads() {
        let mut s = OscScanner::default();
        let mut out = Vec::new();
        s.feed(b"\x1b]133;A\x07$ ls\r\n\x1b]13", &mut out);
        s.feed(b"3;C\x1b\\files\x1b]133;D;1\x07", &mut out);
        s.feed(b"\x1b]99;i=1:d=0;Build\x1b\\\x1b]99;i=1:p=body;done\x1b\\", &mut out);
        s.feed(b"\x1b]0;title\x07\x1b[1m", &mut out);
        assert_eq!(
            out,
            vec![
                Signal::Prompt,
                Signal::CommandStart,
                Signal::CommandEnd(Some(1)),
                Signal::Notify {
                    title: "Build".into(),
                    body: "done".into()
                },
            ]
        );
    }
}
