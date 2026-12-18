//! The pull request of the branch a repository is on, from `gh pr view`, for the status bar
//! and the context panel. The probe thread asks through [`Prs`], which starts `gh` without
//! waiting for it, reads its answer on a later sample, keeps it for a while, and backs off
//! when `gh` is missing, offline or not signed in, so neither the probe nor the UI ever waits
//! on the network.

use std::collections::BTreeMap;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

/// How long an answer stays fresh before `gh` is asked again.
const FRESH: Duration = Duration::from_secs(60);
/// How long checks still running stay fresh: they change soon.
const FRESH_PENDING: Duration = Duration::from_secs(20);
/// The wait after the first failure; it doubles with each one after, up to [`MAX_BACKOFF`].
const BACKOFF: Duration = Duration::from_secs(30);
const MAX_BACKOFF: Duration = Duration::from_secs(600);
/// How long one `gh` run may take before it is stopped and counted as a failure.
const TIMEOUT: Duration = Duration::from_secs(20);
/// How many `gh` runs may be in flight at once.
const IN_FLIGHT: usize = 2;

/// A pull request and how its checks stand.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pr {
    pub number: u32,
    pub state: State,
    pub checks: Checks,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Open,
    Merged,
    Closed,
}

/// The checks of a pull request, summed up: any failure wins, then any still running.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Checks {
    None,
    Passing,
    Pending,
    Failing,
}

impl Pr {
    /// `#42` and what its checks say, as `#42 · checks passing` or `#42 · merged`.
    pub fn summary(&self) -> String {
        format!("#{} · {}", self.number, self.status())
    }

    /// What its checks say, or that it is merged or closed.
    pub fn status(&self) -> &'static str {
        match (self.state, self.checks) {
            (State::Merged, _) => crate::t!("pr.merged"),
            (State::Closed, _) => crate::t!("pr.closed"),
            (State::Open, Checks::None) => crate::t!("pr.open"),
            (State::Open, Checks::Passing) => crate::t!("pr.checks-passing"),
            (State::Open, Checks::Pending) => crate::t!("pr.checks-running"),
            (State::Open, Checks::Failing) => crate::t!("pr.checks-failing"),
        }
    }
}

/// `gh pr view --json number,state,statusCheckRollup` output as a pull request.
pub fn parse(json: &str) -> Option<Pr> {
    let value = Json::parse(json)?;
    let number = value.get("number")?.num()?;
    let state = match value.get("state")?.str()? {
        "OPEN" => State::Open,
        "MERGED" => State::Merged,
        _ => State::Closed,
    };
    let rollup = value.get("statusCheckRollup").and_then(Json::arr).unwrap_or(&[]);
    Some(Pr {
        number: number as u32,
        state,
        checks: checks(rollup),
    })
}

/// Sums up check runs (`status`, `conclusion`) and commit statuses (`state`).
fn checks(rollup: &[Json]) -> Checks {
    let (mut failing, mut pending) = (false, false);
    for check in rollup {
        let field = |k| check.get(k).and_then(Json::str).unwrap_or("");
        let (status, conclusion, state) = (field("status"), field("conclusion"), field("state"));
        match (conclusion, state) {
            ("FAILURE" | "TIMED_OUT" | "CANCELLED" | "ACTION_REQUIRED" | "STARTUP_FAILURE", _)
            | (_, "FAILURE" | "ERROR") => failing = true,
            (_, "PENDING" | "EXPECTED") => pending = true,
            _ if !status.is_empty() && status != "COMPLETED" => pending = true,
            _ => {}
        }
    }
    match (failing, pending, rollup.is_empty()) {
        (true, ..) => Checks::Failing,
        (_, true, _) => Checks::Pending,
        (.., true) => Checks::None,
        _ => Checks::Passing,
    }
}

/// What is known of one repository's branch.
#[derive(Debug, Default)]
struct Entry {
    pr: Option<Pr>,
    /// When the last answer came, right or wrong.
    asked: Option<Instant>,
    /// Failures in a row.
    failures: u32,
    run: Option<Run>,
}

#[derive(Debug)]
struct Run {
    child: Child,
    started: Instant,
    out: PathBuf,
    err: PathBuf,
}

impl Entry {
    /// Whether `gh` is due to be asked again at `now`.
    fn due(&self, now: Instant) -> bool {
        let Some(asked) = self.asked else {
            return self.run.is_none();
        };
        let wait = if self.failures > 0 {
            (BACKOFF * 2u32.saturating_pow(self.failures - 1)).min(MAX_BACKOFF)
        } else if self
            .pr
            .is_some_and(|p| p.state == State::Open && p.checks == Checks::Pending)
        {
            FRESH_PENDING
        } else {
            FRESH
        };
        self.run.is_none() && now.duration_since(asked) >= wait
    }

    /// Takes in how a run ended: its output on success, or whether `gh` said the branch has no
    /// pull request. Any other failure keeps the last answer and backs off.
    fn settle(&mut self, now: Instant, ok: bool, out: &str, err: &str) {
        self.asked = Some(now);
        if ok && let Some(pr) = parse(out) {
            self.pr = Some(pr);
            self.failures = 0;
        } else if err.contains("no pull requests found") {
            self.pr = None;
            self.failures = 0;
        } else {
            self.failures = self.failures.saturating_add(1);
        }
    }
}

/// Where `gh` may be: on the path, or where Homebrew and the installer put it, for an app
/// started from Finder with a bare path.
pub(crate) const GH: &[&str] = &["gh", "/opt/homebrew/bin/gh", "/usr/local/bin/gh"];

/// The pull requests of the branches the shells are on, by work tree and branch.
#[derive(Debug, Default)]
pub struct Prs {
    entries: BTreeMap<(PathBuf, String), Entry>,
}

impl Prs {
    /// Collects the runs that ended, stops those that took too long, and starts runs for the
    /// branches that are due, at most [`IN_FLIGHT`] at a time. Forgets branches no shell is on.
    pub fn refresh(&mut self, branches: &[(PathBuf, String)]) {
        let now = Instant::now();
        self.entries.retain(|key, _| branches.contains(key));
        for entry in self.entries.values_mut() {
            poll(entry, now);
        }
        for key in branches {
            self.entries.entry(key.clone()).or_default();
        }
        let mut running = self.entries.values().filter(|e| e.run.is_some()).count();
        for ((root, branch), entry) in &mut self.entries {
            if running >= IN_FLIGHT {
                break;
            }
            if entry.due(now) {
                match spawn(root, branch) {
                    Some(run) => {
                        entry.run = Some(run);
                        running += 1;
                    }
                    None => entry.settle(now, false, "", ""),
                }
            }
        }
    }

    /// The pull request last seen for `branch` in the work tree at `root`.
    pub fn get(&self, root: &Path, branch: &str) -> Option<Pr> {
        self.entries.get(&(root.to_path_buf(), branch.to_string()))?.pr
    }
}

impl Drop for Prs {
    fn drop(&mut self) {
        for entry in self.entries.values_mut() {
            if let Some(mut run) = entry.run.take() {
                let _ = run.child.kill();
                let _ = run.child.wait();
                cleanup(&run);
            }
        }
    }
}

/// Takes in a run that ended, or stops one that ran past [`TIMEOUT`].
fn poll(entry: &mut Entry, now: Instant) {
    let Some(run) = &mut entry.run else { return };
    let status = match run.child.try_wait() {
        Ok(Some(status)) => Some(status.success()),
        Ok(None) if now.duration_since(run.started) < TIMEOUT => return,
        _ => {
            let _ = run.child.kill();
            let _ = run.child.wait();
            None
        }
    };
    let Some(run) = entry.run.take() else { return };
    let read = |p: &Path| std::fs::read_to_string(p).unwrap_or_default();
    let (out, err) = (read(&run.out), read(&run.err));
    cleanup(&run);
    entry.settle(now, status == Some(true), &out, &err);
}

fn cleanup(run: &Run) {
    let _ = std::fs::remove_file(&run.out);
    let _ = std::fs::remove_file(&run.err);
}

/// Starts `gh pr view` for `branch` in `root`, its output going to files so a long answer
/// never blocks it on a full pipe; `None` when `gh` cannot start.
fn spawn(root: &Path, branch: &str) -> Option<Run> {
    static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let base = std::env::temp_dir().join(format!("terminal-pr-{}-{n}", std::process::id()));
    let (out, err) = (base.with_extension("out"), base.with_extension("err"));
    for gh in GH {
        let (Ok(stdout), Ok(stderr)) = (File::create(&out), File::create(&err)) else {
            return None;
        };
        let child = Command::new(gh)
            .args(["pr", "view", branch, "--json", "number,state,statusCheckRollup"])
            .current_dir(root)
            .env("GH_PROMPT_DISABLED", "1")
            .env("GH_NO_UPDATE_NOTIFIER", "1")
            .env("NO_COLOR", "1")
            .stdin(Stdio::null())
            .stdout(stdout)
            .stderr(stderr)
            .spawn();
        if let Ok(child) = child {
            return Some(Run {
                child,
                started: Instant::now(),
                out,
                err,
            });
        }
    }
    let _ = std::fs::remove_file(&out);
    let _ = std::fs::remove_file(&err);
    None
}

/// Just enough JSON for `gh`'s answers.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Json {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<Json>),
    Obj(Vec<(String, Json)>),
}

impl Json {
    pub(crate) fn parse(s: &str) -> Option<Json> {
        let mut p = Parser { s: s.as_bytes(), i: 0 };
        let v = p.value()?;
        p.ws();
        (p.i == p.s.len()).then_some(v)
    }

    pub(crate) fn get(&self, key: &str) -> Option<&Json> {
        match self {
            Json::Obj(fields) => fields.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    pub(crate) fn str(&self) -> Option<&str> {
        match self {
            Json::Str(s) => Some(s),
            _ => None,
        }
    }

    pub(crate) fn num(&self) -> Option<f64> {
        match self {
            Json::Num(n) => Some(*n),
            _ => None,
        }
    }

    pub(crate) fn arr(&self) -> Option<&[Json]> {
        match self {
            Json::Arr(a) => Some(a),
            _ => None,
        }
    }
}

struct Parser<'a> {
    s: &'a [u8],
    i: usize,
}

impl Parser<'_> {
    fn ws(&mut self) {
        while self.s.get(self.i).is_some_and(u8::is_ascii_whitespace) {
            self.i += 1;
        }
    }

    fn eat(&mut self, lit: &str) -> bool {
        let ok = self.s[self.i..].starts_with(lit.as_bytes());
        if ok {
            self.i += lit.len();
        }
        ok
    }

    fn value(&mut self) -> Option<Json> {
        self.ws();
        match *self.s.get(self.i)? {
            b'{' => {
                self.i += 1;
                let mut fields = Vec::new();
                self.ws();
                if self.eat("}") {
                    return Some(Json::Obj(fields));
                }
                loop {
                    self.ws();
                    let key = self.string()?;
                    self.ws();
                    if !self.eat(":") {
                        return None;
                    }
                    fields.push((key, self.value()?));
                    self.ws();
                    if self.eat("}") {
                        return Some(Json::Obj(fields));
                    }
                    if !self.eat(",") {
                        return None;
                    }
                }
            }
            b'[' => {
                self.i += 1;
                let mut items = Vec::new();
                self.ws();
                if self.eat("]") {
                    return Some(Json::Arr(items));
                }
                loop {
                    items.push(self.value()?);
                    self.ws();
                    if self.eat("]") {
                        return Some(Json::Arr(items));
                    }
                    if !self.eat(",") {
                        return None;
                    }
                }
            }
            b'"' => self.string().map(Json::Str),
            b't' if self.eat("true") => Some(Json::Bool(true)),
            b'f' if self.eat("false") => Some(Json::Bool(false)),
            b'n' if self.eat("null") => Some(Json::Null),
            _ => {
                let start = self.i;
                while self
                    .s
                    .get(self.i)
                    .is_some_and(|c| c.is_ascii_digit() || b"+-.eE".contains(c))
                {
                    self.i += 1;
                }
                std::str::from_utf8(&self.s[start..self.i])
                    .ok()?
                    .parse()
                    .ok()
                    .map(Json::Num)
            }
        }
    }

    fn string(&mut self) -> Option<String> {
        if !self.eat("\"") {
            return None;
        }
        let mut out = Vec::new();
        loop {
            let c = *self.s.get(self.i)?;
            self.i += 1;
            match c {
                b'"' => return String::from_utf8(out).ok(),
                b'\\' => {
                    let e = *self.s.get(self.i)?;
                    self.i += 1;
                    match e {
                        b'n' => out.push(b'\n'),
                        b't' => out.push(b'\t'),
                        b'r' => out.push(b'\r'),
                        b'b' => out.push(8),
                        b'f' => out.push(12),
                        b'u' => {
                            let hex = std::str::from_utf8(self.s.get(self.i..self.i + 4)?).ok()?;
                            self.i += 4;
                            let ch = char::from_u32(u32::from_str_radix(hex, 16).ok()?).unwrap_or('\u{fffd}');
                            out.extend_from_slice(ch.encode_utf8(&mut [0; 4]).as_bytes());
                        }
                        other => out.push(other),
                    }
                }
                c => out.push(c),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pull_request_parses_with_its_checks() {
        let json = r#"{"number":42,"state":"OPEN","statusCheckRollup":[
            {"__typename":"CheckRun","name":"test [x]","status":"COMPLETED","conclusion":"SUCCESS"},
            {"__typename":"StatusContext","context":"ci/\"lint\"","state":"SUCCESS"}]}"#;
        let pr = parse(json).unwrap();
        assert_eq!(
            pr,
            Pr {
                number: 42,
                state: State::Open,
                checks: Checks::Passing
            }
        );
        assert_eq!(pr.summary(), "#42 · checks passing");
        let merged = parse(r#"{"number":7,"state":"MERGED","statusCheckRollup":[]}"#).unwrap();
        assert_eq!((merged.state, merged.checks), (State::Merged, Checks::None));
        assert_eq!(merged.summary(), "#7 · merged");
        assert_eq!(parse("no pull requests found"), None);
        assert_eq!(parse(r#"{"number":1,"state":"OPEN""#), None);
    }

    #[test]
    fn a_failure_outranks_a_running_check() {
        let check = |status: &str, conclusion: &str, state: &str| {
            Json::parse(&format!(
                r#"{{"status":"{status}","conclusion":"{conclusion}","state":"{state}"}}"#
            ))
            .unwrap()
        };
        let pass = check("COMPLETED", "SUCCESS", "");
        let running = check("IN_PROGRESS", "", "");
        let pending = check("", "", "PENDING");
        let failed = check("COMPLETED", "FAILURE", "");
        let errored = check("", "", "ERROR");
        assert_eq!(checks(&[pass.clone(), running.clone()]), Checks::Pending);
        assert_eq!(checks(&[pass.clone(), pending]), Checks::Pending);
        assert_eq!(checks(&[running, failed]), Checks::Failing);
        assert_eq!(checks(&[pass.clone(), errored]), Checks::Failing);
        assert_eq!(
            checks(&[pass.clone(), check("COMPLETED", "SKIPPED", "")]),
            Checks::Passing
        );
        assert_eq!(checks(&[]), Checks::None);
    }

    #[test]
    fn answers_are_kept_and_failures_back_off() {
        let t0 = Instant::now();
        let mut e = Entry::default();
        assert!(e.due(t0), "asked at once the first time");
        let open = r#"{"number":3,"state":"OPEN","statusCheckRollup":[]}"#;
        e.settle(t0, true, open, "");
        assert_eq!(e.pr.map(|p| p.number), Some(3));
        assert!(!e.due(t0 + FRESH - Duration::from_secs(1)));
        assert!(e.due(t0 + FRESH));

        // Offline: the last answer stays, and each failure waits longer.
        e.settle(t0, false, "", "error connecting to api.github.com");
        assert_eq!((e.pr.map(|p| p.number), e.failures), (Some(3), 1));
        assert!(!e.due(t0 + BACKOFF - Duration::from_secs(1)));
        assert!(e.due(t0 + BACKOFF));
        e.settle(t0, false, "", "");
        assert!(!e.due(t0 + BACKOFF));
        assert!(e.due(t0 + BACKOFF * 2));
        for _ in 0..20 {
            e.settle(t0, false, "", "");
        }
        assert!(e.due(t0 + MAX_BACKOFF), "the wait is capped");

        e.settle(t0, false, "", "no pull requests found for branch \"x\"");
        assert_eq!(
            (e.pr, e.failures),
            (None, 0),
            "no pull request is an answer, not a failure"
        );
    }

    #[test]
    fn running_checks_are_asked_about_sooner() {
        let t0 = Instant::now();
        let mut e = Entry::default();
        let running = r#"{"number":3,"state":"OPEN","statusCheckRollup":[{"status":"QUEUED","conclusion":""}]}"#;
        e.settle(t0, true, running, "");
        assert_eq!(e.pr.map(|p| p.checks), Some(Checks::Pending));
        assert!(e.due(t0 + FRESH_PENDING));
    }

    #[test]
    fn json_strings_unescape() {
        assert_eq!(
            Json::parse(r#" ["a\"b\\c\u00e9", -1.5e1, true, null] "#),
            Some(Json::Arr(vec![
                Json::Str("a\"b\\cé".into()),
                Json::Num(-15.0),
                Json::Bool(true),
                Json::Null
            ]))
        );
    }
}
