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
use crate::process::Process;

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

/// A command must run at least this long for its end to be worth a notification, unless the
/// `long-command` setting says otherwise.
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
    /// The agent's run, from the moment it starts until its end is seen.
    pub run: Option<Run>,
}

/// Where an agent's run stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentState {
    /// It produces output.
    Working,
    /// It rang the bell or asked for a notification: it waits for you.
    Waiting,
    /// It went quiet after working, or left the foreground with status 0.
    Finished,
    /// It left the foreground with this non-zero status.
    Failed(i32),
}

/// An agent's run in a pane, for the sidebar's rows and the context panel's Agents section.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Run {
    /// The agent's name, one of [`AGENTS`].
    pub name: String,
    /// The foreground process it runs in or was started by, when the probe saw it.
    pub process: Option<Process>,
    /// The task it set as the terminal title, when it set one.
    pub task: Option<String>,
    pub state: AgentState,
    /// When the agent started.
    pub started: Instant,
    /// When the state last changed.
    pub since: Instant,
    /// The agent left the foreground; the run stays until it is seen.
    pub ended: bool,
    /// It finished or failed out of sight and has not been seen since.
    pub unseen: bool,
}

impl Run {
    /// A run that started at `at`, working.
    pub fn new(name: &str, task: Option<String>, at: Instant) -> Self {
        Run {
            name: name.to_string(),
            process: None,
            task,
            state: AgentState::Working,
            started: at,
            since: at,
            ended: false,
            unseen: false,
        }
    }

    /// How long ago its state changed, for a finished or failed run; how long it has run
    /// otherwise.
    pub fn elapsed(&self, now: Instant) -> Duration {
        match self.state {
            AgentState::Finished | AgentState::Failed(_) => now.saturating_duration_since(self.since),
            _ => now.saturating_duration_since(self.started),
        }
    }
}

/// An agent quiet this long after working has finished.
pub const QUIET: Duration = Duration::from_secs(15);
/// Output this soon after the agent starts is its own start-up, not work.
const START_UP: Duration = Duration::from_secs(5);
/// Output this soon after the agent started waiting is its prompt still drawing.
const SETTLE: Duration = Duration::from_secs(2);
/// A failure this soon after a run ended is that run's exit status, come after the probe saw
/// it leave.
const LATE_EXIT: Duration = Duration::from_secs(5);

/// A duration as the agent rows write it: `45s`, `12m`, `1h 05m`.
pub fn short(d: Duration) -> String {
    let s = d.as_secs();
    match s {
        0..60 => format!("{s}s"),
        60..3600 => format!("{}m", s / 60),
        _ => format!("{}h {:02}m", s / 3600, s / 60 % 60),
    }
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
    /// An agent that ran a long while left the foreground.
    AgentDone,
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
    /// How long the command or the agent ran, for [`Reason::Finished`] and [`Reason::AgentDone`].
    pub took: Option<Duration>,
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
    /// How long a command must run for its end to notify; [`LONG_COMMAND`] unless set.
    long: Option<Duration>,
    /// When the pane last produced output (or took a key), as the terminal reports it.
    output: Option<Instant>,
    /// The run's end has notified already.
    told: bool,
}

impl Tracker {
    pub fn activity(&self) -> &Activity {
        &self.activity
    }

    /// Sets the activity outright, for scenes with fixed readings.
    #[cfg(any(test, feature = "tooling"))]
    pub fn set_activity(&mut self, activity: Activity) {
        self.activity = activity;
    }

    /// Sets how long a command must run for its end to notify.
    pub fn set_long(&mut self, long: Duration) {
        self.long = Some(long);
    }

    fn long(&self) -> Duration {
        self.long.unwrap_or(LONG_COMMAND)
    }

    /// Records when the pane last produced output, read from the terminal at each update.
    pub fn output(&mut self, at: Option<Instant>) {
        self.output = at.max(self.output);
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
        out.extend(self.pace(active, now));
        if active {
            self.activity.waiting = false;
            self.activity.reason = None;
            self.activity.unseen_output = false;
            if let Some(run) = &mut self.activity.run {
                run.unseen = false;
            }
            if self.activity.run.as_ref().is_some_and(|r| r.ended) {
                self.activity.run = None;
            }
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
        // The same agent started again between two looks of the probe is another run.
        let again = place.process.is_some() && self.place.process.is_some() && place.process != self.place.process;
        self.place = place.clone();
        self.activity.ssh_host = place.ssh.clone();
        let agent = place.command.as_deref().and_then(agent_of);
        let mut done = None;
        match (&mut self.activity.agent, agent) {
            (Some(a), Some(name)) if a.name == name && !again => {}
            (slot, Some(name)) => {
                let title = self.title.as_deref().and_then(|t| task_title(t, name));
                *slot = Some(Agent {
                    name: name.to_string(),
                    title: title.clone(),
                });
                self.activity.run = Some(Run {
                    process: place.process,
                    ..Run::new(name, title, now)
                });
                self.told = false;
            }
            (slot, None) => {
                if slot.take().is_some() {
                    self.activity.waiting = false;
                    self.activity.reason = None;
                    done = self.end_run(None, active, now);
                }
            }
        }
        if done.is_some() {
            return done;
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
                self.wait(now);
                let agent = self.activity.agent.as_ref()?;
                first.then(|| self.notice(Reason::Waiting, agent.name.clone(), None))
            }
            Signal::Title(title) => {
                if let Some(agent) = &mut self.activity.agent {
                    agent.title = task_title(&title, &agent.name);
                    if let Some(run) = self.activity.run.as_mut().filter(|r| !r.ended) {
                        run.task = agent.title.clone();
                    }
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
            // The agent's own command ending ends its run, which notifies in the command's
            // place.
            Signal::CommandEnd(exit) => {
                self.marks = true;
                self.activity.last_exit = exit;
                let live = self.activity.run.as_ref().is_some_and(|r| !r.ended);
                let run = self.end_run(exit, active, now);
                let command = self.finish(exit, active, now);
                if live || run.is_some() { run } else { command }
            }
            Signal::Prompt => {
                self.marks = true;
                self.finish(None, active, now)
            }
            Signal::Notify { title, body } => {
                if self.activity.agent.is_some() {
                    self.wait(now);
                }
                if self.activity.agent.is_some() && !active {
                    let said = if body.is_empty() { &title } else { &body };
                    self.activity.reason = (!said.is_empty()).then(|| said.clone());
                }
                let title = match (title.is_empty(), &self.activity.agent) {
                    (false, _) => title,
                    (true, Some(agent)) => agent.name.clone(),
                    (true, None) => self
                        .command
                        .clone()
                        .unwrap_or_else(|| crate::t!("notify.title.terminal").into()),
                };
                Some(self.notice(Reason::Requested, title, Some(body)))
            }
        }
    }

    /// Marks the live run waiting for you.
    fn wait(&mut self, now: Instant) {
        if let Some(run) = self
            .activity
            .run
            .as_mut()
            .filter(|r| !r.ended && r.state != AgentState::Waiting)
        {
            run.state = AgentState::Waiting;
            run.since = now;
        }
    }

    /// Moves the live run along by its output: quiet for [`QUIET`] after working, it has
    /// finished; output again, it works. Returns the notice a finish asks for.
    fn pace(&mut self, active: bool, now: Instant) -> Option<Notice> {
        let output = self.output;
        let long = self.long();
        let run = self.activity.run.as_mut().filter(|r| !r.ended)?;
        let at = output.filter(|at| *at > run.started + START_UP)?;
        match run.state {
            AgentState::Working if now.saturating_duration_since(at) >= QUIET => {
                run.state = AgentState::Finished;
                run.since = now;
                run.unseen = !active;
                let took = now.saturating_duration_since(run.started);
                let name = run.name.clone();
                if self.told || took < long {
                    return None;
                }
                self.told = true;
                let mut notice = self.notice(Reason::AgentDone, name, None);
                notice.took = Some(took);
                Some(notice)
            }
            AgentState::Finished if at > run.since => {
                (run.state, run.since, run.unseen) = (AgentState::Working, now, false);
                self.told = false;
                None
            }
            AgentState::Waiting if at > run.since + SETTLE => {
                (run.state, run.since) = (AgentState::Working, now);
                self.told = false;
                None
            }
            _ => None,
        }
    }

    /// Ends the agent's run as it leaves the foreground, failed with a non-zero `exit`; returns
    /// the notice its end asks for, at most one per run but for a failure. A failure that
    /// comes just after the probe saw the agent leave makes the ended run a failed one.
    fn end_run(&mut self, exit: Option<i32>, active: bool, now: Instant) -> Option<Notice> {
        let long = self.long();
        let failed = exit.filter(|c| *c != 0);
        let run = self.activity.run.as_mut()?;
        if run.ended {
            let late = run.state == AgentState::Finished && now.saturating_duration_since(run.since) < LATE_EXIT;
            let code = failed.filter(|_| late)?;
            run.state = AgentState::Failed(code);
            let (name, took) = (run.name.clone(), run.since.saturating_duration_since(run.started));
            let mut notice = self.notice(Reason::Finished(Some(code)), name, None);
            notice.took = Some(took);
            return Some(notice);
        }
        let quiet = run.state == AgentState::Finished;
        run.state = failed.map_or(AgentState::Finished, AgentState::Failed);
        run.ended = true;
        if !(quiet && failed.is_none()) {
            run.since = now;
            run.unseen = !active;
        }
        let took = run.since.saturating_duration_since(run.started);
        let name = run.name.clone();
        let reason = match failed {
            Some(code) => Reason::Finished(Some(code)),
            None if self.told || took < long => return None,
            None => Reason::AgentDone,
        };
        self.told = true;
        let mut notice = self.notice(reason, name, None);
        notice.took = Some(took);
        Some(notice)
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
        let took = now.duration_since(started);
        if let Some(code) = exit.filter(|c| *c != 0) {
            self.activity.failed = Some(Failed {
                command: command.clone(),
                exit: code,
                took,
            });
        }
        (took >= self.long()).then(|| {
            let title = command.unwrap_or_else(|| crate::t!("notify.title.command").into());
            let mut notice = self.notice(Reason::Finished(exit), title, None);
            notice.took = Some(took);
            notice
        })
    }

    fn notice(&self, reason: Reason, title: String, body: Option<String>) -> Notice {
        Notice {
            reason,
            title,
            body,
            folder: self.place.cwd.as_deref().and_then(folder),
            took: None,
        }
    }
}

fn folder(cwd: &Path) -> Option<String> {
    cwd.file_name().map(|n| n.to_string_lossy().into_owned())
}

/// The coding agent a command line runs: by the program's name, or, for native installs named
/// after their version and for node/bun/python wrappers, by the executable path and first args.
pub fn agent_of(command: &str) -> Option<&'static str> {
    command
        .split_whitespace()
        .take(4)
        .enumerate()
        .find_map(|(i, word)| agent_named(if i == 0 { word.trim_start_matches('-') } else { word }))
}

/// The coding agent a program or script goes by: its own name, or the folder it is installed in.
fn agent_named(path: &str) -> Option<&'static str> {
    let base = script_name(path);
    AGENTS.iter().copied().find(|a| *a == base).or_else(|| {
        AGENTS.iter().copied().find(|a| {
            [format!("/{a}/"), format!("/{a}-"), format!("/.{a}/")]
                .iter()
                .any(|p| path.contains(p.as_str()))
        })
    })
}

/// A path's last part, without a script's extension.
fn script_name(path: &str) -> &str {
    let base = path.rsplit('/').next().unwrap_or(path);
    [".mjs", ".cjs", ".js", ".exe"]
        .iter()
        .find_map(|ext| base.strip_suffix(ext))
        .unwrap_or(base)
}

/// The coding agent a process is, from its arguments: the program itself, or the script a
/// language runtime or a shell runs. Stricter than [`agent_of`], which also takes an agent's name
/// among any program's arguments.
pub fn agent_itself(argv: &[impl AsRef<str>]) -> Option<&'static str> {
    const SHELLS: &[&str] = &["sh", "bash", "zsh", "dash", "ksh", "fish"];
    const RUNTIMES: &[&str] = &["node", "bun", "deno", "python", "ruby"];
    let (program, args) = argv.split_first()?;
    let program = program.as_ref().trim_start_matches('-');
    let name = script_name(program).to_lowercase();
    if SHELLS.contains(&name.as_str()) {
        // A script by its own name only: a shell started in an agent's folder is still a shell.
        let script = args.iter().map(AsRef::as_ref).find(|a| !a.starts_with('-'))?;
        return AGENTS.iter().copied().find(|a| *a == script_name(script));
    }
    if RUNTIMES.iter().any(|r| name.starts_with(r)) {
        return args.iter().take(4).find_map(|a| agent_named(a.as_ref()));
    }
    agent_named(program)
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
        let mut i = 0;
        while i < bytes.len() {
            // Plain text and an OSC's payload are skipped or copied a run at a time: only an
            // escape (or, in an OSC, its BEL terminator) changes the state.
            match self.state {
                Scan::Ground => {
                    let Some(at) = memchr::memchr(0x1b, &bytes[i..]) else {
                        return (bytes.len(), None);
                    };
                    i += at + 1;
                    self.state = Scan::Esc;
                    continue;
                }
                Scan::Osc => {
                    let rest = &bytes[i..];
                    let at = memchr::memchr2(0x07, 0x1b, rest).unwrap_or(rest.len());
                    let room = MAX_OSC.saturating_sub(self.buf.len());
                    self.buf.extend_from_slice(&rest[..at.min(room)]);
                    i += at;
                    if at == rest.len() {
                        break;
                    }
                }
                _ => {}
            }
            let b = bytes[i];
            i += 1;
            self.state = match (self.state, b) {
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
                (Scan::Osc, _) => Scan::OscEsc,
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
                return (i, Some(mark));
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
mod tests;
