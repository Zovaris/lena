//! Running `git`: the operations the worker performs and the reads it makes.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use super::patch::apply;
use super::*;

/// Something the worker does to the repository.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Op {
    Stage(Vec<String>),
    Unstage(Vec<String>),
    /// `git apply` of a patch: to the index (`cached`) or the work tree, in its way.
    Apply {
        patch: String,
        cached: bool,
        way: Way,
    },
    /// Adds untracked `path` with intent to add (`git add -N`), then applies `patch` of it to
    /// the index: staging part of a new file.
    StageNew {
        path: String,
        patch: String,
    },
    /// Throws away a file's unstaged changes, or deletes it when untracked.
    Discard {
        path: String,
        untracked: bool,
    },
    Commit {
        message: String,
        amend: bool,
    },
    Push,
    Pull,
}

impl Op {
    /// What the toast says when it worked.
    pub fn done(&self) -> String {
        match self {
            Op::Stage(p) => crate::t!("git.done.staged", what = files(p)),
            Op::Unstage(p) => crate::t!("git.done.unstaged", what = files(p)),
            Op::Apply {
                cached: true,
                way: Way::Forward,
                ..
            } => crate::t!("git.done.staged-selection").into(),
            Op::Apply { cached: true, .. } => crate::t!("git.done.unstaged-selection").into(),
            Op::Apply { .. } => crate::t!("git.done.discarded-selection").into(),
            Op::StageNew { .. } => crate::t!("git.done.staged-selection").into(),
            Op::Discard { path, .. } => crate::t!("git.done.discarded", path = path),
            Op::Commit { amend: true, .. } => crate::t!("git.done.amended").into(),
            Op::Commit { .. } => crate::t!("git.done.committed").into(),
            Op::Push => crate::t!("git.done.pushed").into(),
            Op::Pull => crate::t!("git.done.pulled").into(),
        }
    }

    /// Whether it talks to a remote, so runs on its own thread.
    pub fn slow(&self) -> bool {
        matches!(self, Op::Push | Op::Pull)
    }
}

fn files(paths: &[String]) -> String {
    match paths {
        [one] => one.clone(),
        many => crate::tn!("git.done.files", many.len()),
    }
}

/// A `git` command in `root` that never waits for a terminal or an editor.
pub fn git(root: &Path) -> Command {
    let mut cmd = Command::new("git");
    cmd.current_dir(root)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_EDITOR", "true")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("LC_ALL", "C")
        .stdin(Stdio::null());
    cmd
}

/// Runs `git args` and returns its output, or its error message.
pub fn run(root: &Path, args: &[&str]) -> Result<String, String> {
    output(git(root).args(args))
}

fn output(cmd: &mut Command) -> Result<String, String> {
    let out = cmd.output().map_err(|e| crate::t!("git.error.cannot-run", error = e))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        Err(message(&out.stderr, &out.stdout))
    }
}

/// The last line git wrote about a failure, the most telling one.
pub(super) fn message(stderr: &[u8], stdout: &[u8]) -> String {
    let all = format!(
        "{}\n{}",
        String::from_utf8_lossy(stderr),
        String::from_utf8_lossy(stdout)
    );
    all.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with("hint:"))
        .find(|l| l.starts_with("error") || l.starts_with("fatal") || l.starts_with('!'))
        .or_else(|| all.lines().map(str::trim).rfind(|l| !l.is_empty()))
        .unwrap_or(crate::t!("git.error.failed"))
        .to_string()
}

/// Does `op` in the repository at `root`.
pub fn perform(root: &Path, op: &Op) -> Result<String, String> {
    let with = |head: &[&str], paths: &[String]| {
        let mut cmd = git(root);
        cmd.args(head).arg("--").args(paths);
        output(&mut cmd)
    };
    match op {
        Op::Stage(paths) => with(&["add", "-A"], paths),
        Op::Unstage(paths) => {
            // Before the first commit there is no HEAD to restore from.
            if run(root, &["rev-parse", "--verify", "-q", "HEAD"]).is_ok() {
                with(&["restore", "--staged"], paths)
            } else {
                with(&["rm", "--cached", "-r", "-q"], paths)
            }
        }
        Op::Apply { patch, cached, way } => apply(root, patch, *cached, *way),
        Op::StageNew { path, patch } => {
            with(&["add", "-N"], std::slice::from_ref(path))?;
            apply(root, patch, true, Way::Forward).inspect_err(|_| {
                // Leave the file untracked as it was rather than half added.
                let _ = with(&["rm", "--cached", "-q"], std::slice::from_ref(path));
            })
        }
        Op::Discard { path, untracked: true } => with(&["clean", "-f", "-q"], std::slice::from_ref(path)),
        Op::Discard { path, .. } => with(&["restore", "--worktree"], std::slice::from_ref(path)),
        Op::Commit { message, amend } => {
            let mut cmd = git(root);
            cmd.arg("commit");
            if *amend {
                cmd.arg("--amend");
            }
            if message.trim().is_empty() {
                cmd.arg("--no-edit");
            } else {
                cmd.args(["-m", message]);
            }
            output(&mut cmd)
        }
        Op::Push => {
            let upstream = run(root, &["rev-parse", "--abbrev-ref", "@{upstream}"]).is_ok();
            if upstream {
                run(root, &["push"])
            } else {
                run(root, &["push", "-u", "origin", "HEAD"])
            }
        }
        Op::Pull => run(root, &["pull", "--ff-only"]),
    }
}

/// The status of the work tree at `root`.
pub fn status(root: &Path) -> Result<Status, String> {
    run(
        root,
        &["status", "--porcelain=v2", "-z", "--branch", "--untracked-files=all"],
    )
    .map(|out| parse_status(&out))
}

/// The diff of `file` as its list shows it: staged against HEAD, unstaged against the index,
/// or an untracked file as all new.
pub fn diff(root: &Path, file: &File) -> Diff {
    let base = [
        "-c",
        "core.quotePath=false",
        "diff",
        "--no-color",
        "--no-ext-diff",
        "-U3",
    ];
    let mut cmd = git(root);
    cmd.args(base);
    match file.section {
        Section::Staged => {
            cmd.args(["--cached", "-M", "--"]);
            cmd.args(file.orig.iter()).arg(&file.path);
        }
        Section::Unstaged => {
            cmd.arg("--").arg(&file.path);
        }
        Section::Untracked => {
            cmd.args(["--no-index", "--", "/dev/null"]).arg(&file.path);
        }
    }
    // `--no-index` exits 1 when the files differ, so read the output whatever the status.
    match cmd.stderr(Stdio::null()).output() {
        Ok(out) => parse_diff(&String::from_utf8_lossy(&out.stdout)),
        Err(_) => Diff::default(),
    }
}

/// The subject of the last commit, empty before the first.
pub fn last_subject(root: &Path) -> String {
    run(root, &["log", "-1", "--format=%s"])
        .map(|s| s.trim().to_string())
        .unwrap_or_default()
}

/// Where the repository keeps the files that change when the index or HEAD do: the work
/// tree's own git folder, and the linked worktree's name when it is one.
pub fn dirs(root: &Path) -> Option<(PathBuf, Option<String>)> {
    let out = run(root, &["rev-parse", "--absolute-git-dir", "--git-common-dir"]).ok()?;
    let mut lines = out.lines();
    let git_dir = PathBuf::from(lines.next()?);
    let common = lines.next().map(|c| root.join(c));
    let linked = common.is_some_and(|c| c.canonicalize().ok() != git_dir.canonicalize().ok());
    let name = linked
        .then(|| root.file_name().map(|n| n.to_string_lossy().into_owned()))
        .flatten();
    Some((git_dir, name))
}

/// Whether `git` can run here: a binary on `PATH` that answers `--version`. On macOS
/// `/usr/bin/git` is only a stub until the Command Line Tools are installed, so that one counts
/// only when `xcode-select -p` finds them.
pub fn available() -> bool {
    let Ok(out) = Command::new("git").arg("--version").stdin(Stdio::null()).output() else {
        return false;
    };
    if !out.status.success() {
        return false;
    }
    let stub = which("git").is_some_and(|p| p == Path::new("/usr/bin/git"));
    !stub
        || Command::new("xcode-select")
            .arg("-p")
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .stdout(Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
}

/// The first `program` on `PATH`.
pub fn which(program: &str) -> Option<PathBuf> {
    std::env::var_os("PATH")?
        .to_str()?
        .split(':')
        .map(|d| Path::new(d).join(program))
        .find(|p| p.is_file())
}

/// Whether `root` is inside a work tree.
pub fn in_repo(root: &Path) -> bool {
    run(root, &["rev-parse", "--is-inside-work-tree"]).is_ok_and(|o| o.trim() == "true")
}

/// One commit of the history.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Commit {
    pub hash: String,
    pub subject: String,
    pub author: String,
    /// Seconds since the epoch.
    pub time: i64,
}

/// Reads `git log --format=%h%x1f%s%x1f%an%x1f%ct%x1e`.
pub fn parse_log(out: &str) -> Vec<Commit> {
    out.split('\x1e')
        .filter_map(|rec| {
            let mut f = rec.trim_start_matches('\n').split('\x1f');
            let hash = f.next().filter(|h| !h.is_empty())?.to_string();
            Some(Commit {
                hash,
                subject: f.next()?.to_string(),
                author: f.next()?.to_string(),
                time: f.next()?.trim().parse().unwrap_or(0),
            })
        })
        .collect()
}

/// The last `n` commits on HEAD.
pub fn log(root: &Path, n: usize) -> Vec<Commit> {
    let count = format!("-{n}");
    run(root, &["log", &count, "--format=%h%x1f%s%x1f%an%x1f%ct%x1e"])
        .map(|o| parse_log(&o))
        .unwrap_or_default()
}

/// The files `hash` changed, with their diffs.
pub fn show(root: &Path, hash: &str) -> Vec<Changed> {
    run(
        root,
        &[
            "-c",
            "core.quotePath=false",
            "show",
            "--format=",
            "--no-color",
            "--no-ext-diff",
            "-M",
            hash,
        ],
    )
    .map(|o| split_files(&o))
    .unwrap_or_default()
}
