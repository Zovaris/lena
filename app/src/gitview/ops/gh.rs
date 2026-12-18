//! The pull requests view's side of `gh`: whether it is installed and signed in, the lists
//! `gh pr status` gives (this branch, yours, review requested), one pull request's detail from
//! `gh pr view`, and the actions on it. Everything here runs off the UI thread; `gh` is never
//! assumed, and a missing or signed-out `gh` is a state the view explains, not an error.

use std::path::Path;
use std::process::{Command, Output, Stdio};

use crate::pr::{Checks, GH, Json, State};

/// Where `gh` stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Gh {
    /// Not asked yet.
    #[default]
    Unknown,
    Missing,
    SignedOut,
    Ready,
}

/// A pull request in a list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub number: u32,
    pub title: String,
    pub branch: String,
    /// Seconds since the epoch.
    pub updated: i64,
    pub checks: Checks,
    pub state: State,
}

/// The three groups the list shows.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Lists {
    pub this: Vec<Item>,
    pub yours: Vec<Item>,
    pub review: Vec<Item>,
}

impl Lists {
    /// Every pull request in the order drawn, a number on two lists once.
    pub fn all(&self) -> Vec<&Item> {
        let mut out: Vec<&Item> = Vec::new();
        for item in self.this.iter().chain(&self.yours).chain(&self.review) {
            if !out.iter().any(|i| i.number == item.number) {
                out.push(item);
            }
        }
        out
    }

    pub fn len(&self) -> usize {
        self.all().len()
    }
}

/// How one check stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Run {
    Passed,
    Failed,
    Running,
    Skipped,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Check {
    pub name: String,
    pub run: Run,
    /// How long it ran, or has been running, in seconds.
    pub secs: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Review {
    pub author: String,
    /// "Approved", "Changes requested" or "Commented".
    pub verdict: String,
    pub at: i64,
}

/// One pull request in full.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Detail {
    pub number: u32,
    pub title: String,
    pub state: Option<State>,
    pub head: String,
    pub base: String,
    pub author: String,
    pub created: i64,
    pub url: String,
    pub checks: Vec<Check>,
    pub reviews: Vec<Review>,
    pub added: u32,
    pub removed: u32,
    pub files: u32,
    pub commits: u32,
    pub body: String,
}

impl Detail {
    pub fn passed(&self) -> usize {
        self.checks.iter().filter(|c| c.run == Run::Passed).count()
    }

    pub fn running(&self) -> usize {
        self.checks.iter().filter(|c| c.run == Run::Running).count()
    }

    pub fn failed(&self) -> usize {
        self.checks.iter().filter(|c| c.run == Run::Failed).count()
    }

    /// Why it cannot be merged yet, if anything stops it.
    pub fn merge_blocked(&self) -> Option<String> {
        if self.state != Some(State::Open) {
            return Some(crate::t!("git.pr.blocked.not-open").into());
        }
        if self.failed() > 0 {
            return Some(crate::tn!("git.pr.blocked.failed", self.failed()));
        }
        match self.running() {
            0 => None,
            n => Some(crate::tn!("git.pr.blocked.waits", n)),
        }
    }
}

/// A `gh` command that never prompts, on the first of the usual places that has it.
fn gh(root: &Path, args: &[&str]) -> Option<Output> {
    GH.iter().find_map(|gh| {
        Command::new(gh)
            .args(args)
            .current_dir(root)
            .env("GH_PROMPT_DISABLED", "1")
            .env("GH_NO_UPDATE_NOTIFIER", "1")
            .env("NO_COLOR", "1")
            .stdin(Stdio::null())
            .output()
            .ok()
    })
}

/// Whether `gh` is installed and signed in.
pub fn probe(root: &Path) -> Gh {
    match gh(root, &["auth", "status"]) {
        None => Gh::Missing,
        Some(out) if out.status.success() => Gh::Ready,
        Some(_) => Gh::SignedOut,
    }
}

const ITEM_FIELDS: &str = "number,title,headRefName,updatedAt,statusCheckRollup,state";

/// The three lists, or where `gh` stands when it cannot give them.
pub fn lists(root: &Path) -> Result<Lists, Gh> {
    let out = gh(root, &["pr", "status", "--json", ITEM_FIELDS]).ok_or(Gh::Missing)?;
    if !out.status.success() {
        return Err(probe(root));
    }
    parse_lists(&String::from_utf8_lossy(&out.stdout)).ok_or(Gh::Ready)
}

/// One pull request's detail.
pub fn detail(root: &Path, number: u32) -> Option<Detail> {
    let n = number.to_string();
    let fields = "number,title,state,headRefName,baseRefName,createdAt,author,url,statusCheckRollup,\
                  reviews,additions,deletions,changedFiles,commits,body";
    let out = gh(root, &["pr", "view", &n, "--json", fields])?;
    out.status
        .success()
        .then(|| parse_detail(&String::from_utf8_lossy(&out.stdout)))
        .flatten()
}

/// What the view can do to a pull request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Act {
    Checkout(u32),
    Merge(u32),
    Open(String),
}

impl Act {
    /// Does it; the toast's text and whether it worked.
    pub fn perform(&self, root: &Path) -> (String, bool) {
        let result = match self {
            Act::Checkout(n) => gh(root, &["pr", "checkout", &n.to_string()]),
            Act::Merge(n) => gh(root, &["pr", "merge", &n.to_string(), "--merge"]),
            Act::Open(url) => Command::new("open").arg(url).stdin(Stdio::null()).output().ok(),
        };
        match result {
            Some(out) if out.status.success() => (
                match self {
                    Act::Checkout(n) => crate::t!("git.pr.done.checkout", number = n),
                    Act::Merge(n) => crate::t!("git.pr.done.merge", number = n),
                    Act::Open(_) => crate::t!("git.pr.done.open").into(),
                },
                true,
            ),
            Some(out) => {
                let err = String::from_utf8_lossy(&out.stderr);
                let line = err
                    .lines()
                    .rfind(|l| !l.trim().is_empty())
                    .unwrap_or(crate::t!("git.pr.gh-failed"));
                (line.trim().to_string(), false)
            }
            None => (crate::t!("git.pr.gh-missing").into(), false),
        }
    }
}

fn state(s: &str) -> State {
    match s {
        "OPEN" => State::Open,
        "MERGED" => State::Merged,
        _ => State::Closed,
    }
}

fn item(v: &Json) -> Option<Item> {
    let rollup = v.get("statusCheckRollup").and_then(Json::arr).unwrap_or(&[]);
    Some(Item {
        number: v.get("number")?.num()? as u32,
        title: v.get("title")?.str()?.to_string(),
        branch: v.get("headRefName").and_then(Json::str).unwrap_or("").to_string(),
        updated: v.get("updatedAt").and_then(Json::str).and_then(epoch).unwrap_or(0),
        checks: sum(&checks(rollup)),
        state: state(v.get("state").and_then(Json::str).unwrap_or("OPEN")),
    })
}

/// Reads `gh pr status --json …`.
pub fn parse_lists(json: &str) -> Option<Lists> {
    let v = Json::parse(json)?;
    let many = |k: &str| {
        v.get(k)
            .and_then(Json::arr)
            .map(|a| a.iter().filter_map(item).collect())
            .unwrap_or_default()
    };
    Some(Lists {
        this: v.get("currentBranch").and_then(item).into_iter().collect(),
        yours: many("createdBy"),
        review: many("needsReview"),
    })
}

/// Each check run (`name`, `status`, `conclusion`) or commit status (`context`, `state`).
fn checks(rollup: &[Json]) -> Vec<Check> {
    rollup
        .iter()
        .map(|c| {
            let f = |k| c.get(k).and_then(Json::str).unwrap_or("");
            let name = [f("name"), f("context")]
                .into_iter()
                .find(|n| !n.is_empty())
                .unwrap_or("check");
            let run = match (f("status"), f("conclusion"), f("state")) {
                (_, "SUCCESS", _) | (_, _, "SUCCESS") => Run::Passed,
                (_, "SKIPPED" | "NEUTRAL", _) => Run::Skipped,
                (_, "FAILURE" | "TIMED_OUT" | "CANCELLED" | "ACTION_REQUIRED" | "STARTUP_FAILURE", _)
                | (_, _, "FAILURE" | "ERROR") => Run::Failed,
                _ => Run::Running,
            };
            let start = epoch(f("startedAt"));
            let end = epoch(f("completedAt")).filter(|&e| e > 0);
            let secs = start.and_then(|s| end.map(|e| e - s)).filter(|s| *s >= 0);
            Check {
                name: name.to_string(),
                run,
                secs,
            }
        })
        .collect()
}

fn sum(checks: &[Check]) -> Checks {
    if checks.iter().any(|c| c.run == Run::Failed) {
        Checks::Failing
    } else if checks.iter().any(|c| c.run == Run::Running) {
        Checks::Pending
    } else if checks.is_empty() {
        Checks::None
    } else {
        Checks::Passing
    }
}

/// Reads `gh pr view --json …`.
pub fn parse_detail(json: &str) -> Option<Detail> {
    let v = Json::parse(json)?;
    let s = |k: &str| v.get(k).and_then(Json::str).unwrap_or("").to_string();
    let n = |k: &str| v.get(k).and_then(Json::num).unwrap_or(0.0) as u32;
    let rollup = v.get("statusCheckRollup").and_then(Json::arr).unwrap_or(&[]);
    let reviews = v
        .get("reviews")
        .and_then(Json::arr)
        .unwrap_or(&[])
        .iter()
        .filter_map(|r| {
            let verdict = match r.get("state")?.str()? {
                "APPROVED" => "Approved",
                "CHANGES_REQUESTED" => "Changes requested",
                "COMMENTED" => "Commented",
                _ => return None,
            };
            Some(Review {
                author: r.get("author")?.get("login")?.str()?.to_string(),
                verdict: verdict.into(),
                at: r.get("submittedAt").and_then(Json::str).and_then(epoch).unwrap_or(0),
            })
        })
        .collect();
    let commits = v.get("commits").and_then(Json::arr).map_or(0, |a| a.len() as u32);
    Some(Detail {
        number: v.get("number")?.num()? as u32,
        title: s("title"),
        state: Some(state(&s("state"))),
        head: s("headRefName"),
        base: s("baseRefName"),
        author: v
            .get("author")
            .and_then(|a| a.get("login"))
            .and_then(Json::str)
            .unwrap_or("")
            .to_string(),
        created: epoch(&s("createdAt")).unwrap_or(0),
        url: s("url"),
        checks: checks(rollup),
        reviews,
        added: n("additions"),
        removed: n("deletions"),
        files: n("changedFiles"),
        commits,
        body: s("body"),
    })
}

/// Seconds since the epoch of an RFC 3339 time in UTC, as GitHub writes them
/// (`2026-12-17T10:04:05Z`).
pub fn epoch(t: &str) -> Option<i64> {
    let b = t.as_bytes();
    if b.len() < 19 || b[4] != b'-' || b[10] != b'T' {
        return None;
    }
    let num = |a: usize, z: usize| t.get(a..z)?.parse::<i64>().ok();
    let (y, m, d) = (num(0, 4)?, num(5, 7)?, num(8, 10)?);
    let (hh, mm, ss) = (num(11, 13)?, num(14, 16)?, num(17, 19)?);
    // Days from the civil date (Howard Hinnant's algorithm).
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Some(days * 86_400 + hh * 3600 + mm * 60 + ss)
}

/// A short age: `40s`, `12m`, `2h`, `3d`, `5w`, `1y`.
pub fn age(secs: i64) -> String {
    let s = secs.max(0);
    match s {
        0..60 => crate::t!("git.age.seconds", n = s),
        60..3600 => crate::t!("git.age.minutes", n = s / 60),
        3600..86_400 => crate::t!("git.age.hours", n = s / 3600),
        86_400..604_800 => crate::t!("git.age.days", n = s / 86_400),
        604_800..31_536_000 => crate::t!("git.age.weeks", n = s / 604_800),
        _ => crate::t!("git.age.years", n = s / 31_536_000),
    }
}

/// A run's length: `18s`, `2m 40s`.
pub fn duration(secs: i64) -> String {
    if secs < 60 {
        format!("{secs}s")
    } else {
        format!("{}m {:02}s", secs / 60, secs % 60)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_read_as_epoch_seconds() {
        assert_eq!(epoch("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(epoch("2023-11-14T22:13:20Z"), Some(1_700_000_000));
        assert_eq!(epoch("soon"), None);
        assert_eq!(age(125), "2m");
        assert_eq!(age(3 * 86_400), "3d");
        assert_eq!(duration(160), "2m 40s");
    }

    #[test]
    fn status_lists_group_by_branch_author_and_review() {
        let json = r#"{"currentBranch":{"number":212,"title":"Round","headRefName":"fix/rounding","updatedAt":"2023-11-14T22:13:20Z","state":"OPEN","statusCheckRollup":[{"name":"e2e","status":"IN_PROGRESS","conclusion":""}]},
            "createdBy":[{"number":209,"title":"Finalize","headRefName":"feat/finalize","updatedAt":"2023-11-14T22:13:20Z","state":"OPEN","statusCheckRollup":[]}],
            "needsReview":[{"number":211,"title":"Bump vite","headRefName":"deps/vite","updatedAt":"2023-11-14T22:13:20Z","state":"OPEN","statusCheckRollup":[{"context":"ci","state":"FAILURE"}]}]}"#;
        let l = parse_lists(json).unwrap();
        assert_eq!(l.this[0].number, 212);
        assert_eq!(l.this[0].checks, Checks::Pending);
        assert_eq!(l.yours[0].checks, Checks::None);
        assert_eq!(l.review[0].checks, Checks::Failing);
        assert_eq!(l.len(), 3);
        let none = parse_lists(r#"{"currentBranch":null,"createdBy":[],"needsReview":[]}"#).unwrap();
        assert_eq!(none.len(), 0);
    }

    #[test]
    fn a_detail_counts_checks_and_says_why_merge_waits() {
        let json = r#"{"number":212,"title":"Round","state":"OPEN","headRefName":"fix/rounding","baseRefName":"master",
            "createdAt":"2023-11-14T22:13:20Z","author":{"login":"me"},"url":"https://example.com/pr/212",
            "statusCheckRollup":[{"name":"build","status":"COMPLETED","conclusion":"SUCCESS","startedAt":"2023-11-14T22:13:20Z","completedAt":"2023-11-14T22:14:32Z"},
                                 {"name":"e2e","status":"IN_PROGRESS","conclusion":"","startedAt":"2023-11-14T22:13:20Z","completedAt":"0001-01-01T00:00:00Z"}],
            "reviews":[{"author":{"login":"mo"},"state":"APPROVED","submittedAt":"2023-11-14T22:13:20Z"}],
            "additions":38,"deletions":9,"changedFiles":4,"commits":[{},{},{}],"body":"Why."}"#;
        let d = parse_detail(json).unwrap();
        assert_eq!((d.passed(), d.running(), d.checks.len()), (1, 1, 2));
        assert_eq!(d.checks[0].secs, Some(72));
        assert_eq!(d.checks[1].secs, None);
        assert_eq!(d.reviews[0].verdict, "Approved");
        assert_eq!((d.added, d.removed, d.files, d.commits), (38, 9, 4, 3));
        assert_eq!(d.merge_blocked().as_deref(), Some("Merge waits for 1 check"));
    }
}
