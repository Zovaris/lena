//! The git side of the git view: reading `git status --porcelain=v2 -z` and unified diffs,
//! building the patches that stage, unstage or discard single hunks and lines, and running the
//! `git` commands. Everything here runs on the view's worker thread, never on the UI thread.
//!
//! It drives the `git` CLI rather than linking libgit2: the CLI is what the user already has
//! configured (hooks, credentials, signing, `core.fsmonitor`, attributes and filters), so a
//! commit, a push or a partial stage behaves exactly as it does in the shell next to it, and the
//! binary stays free of a C dependency.

use std::collections::BTreeMap;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Diffs longer than this many lines are cut, and say so.
pub const MAX_DIFF_LINES: usize = 20_000;
/// Diff lines longer than this many bytes are cut for display; the patch keeps them whole.
pub const MAX_LINE: usize = 1_000;

/// Which list a file is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Section {
    Staged,
    Unstaged,
    Untracked,
}

/// One file in one list: a file both staged and changed again shows in both.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct File {
    pub section: Section,
    pub path: String,
    /// Where a renamed or copied file came from.
    pub orig: Option<String>,
    /// The status letter: M, A, D, R, C, T, U (a conflict) or ? (untracked).
    pub letter: char,
}

/// The branch and the changed files.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Status {
    /// The branch, or `None` on a detached head.
    pub branch: Option<String>,
    /// The commit checked out, abbreviated; empty before the first commit.
    pub oid: String,
    pub upstream: Option<String>,
    pub ahead: u32,
    pub behind: u32,
    /// Staged first, then unstaged, then untracked, each sorted by path.
    pub files: Vec<File>,
    /// Lines added and removed per file in its list, from `--numstat`; a binary file has none.
    pub counts: BTreeMap<(Section, String), (u32, u32)>,
}

impl Status {
    /// Lines added and removed in `file`, as its list has it.
    pub fn lines(&self, file: &File) -> Option<(u32, u32)> {
        self.counts.get(&(file.section, file.path.clone())).copied()
    }

    pub fn count(&self, section: Section) -> usize {
        self.files.iter().filter(|f| f.section == section).count()
    }
}

/// Reads `git status --porcelain=v2 -z --branch`.
pub fn parse_status(out: &str) -> Status {
    let mut st = Status::default();
    let mut fields = out.split('\0');
    while let Some(rec) = fields.next() {
        if let Some(header) = rec.strip_prefix("# ") {
            let (key, value) = header.split_once(' ').unwrap_or((header, ""));
            match key {
                "branch.oid" if value != "(initial)" => st.oid = value.chars().take(7).collect(),
                "branch.head" if value != "(detached)" => st.branch = Some(value.into()),
                "branch.upstream" => st.upstream = Some(value.into()),
                "branch.ab" => {
                    for part in value.split_whitespace() {
                        if let Some(n) = part.strip_prefix('+') {
                            st.ahead = n.parse().unwrap_or(0);
                        } else if let Some(n) = part.strip_prefix('-') {
                            st.behind = n.parse().unwrap_or(0);
                        }
                    }
                }
                _ => {}
            }
            continue;
        }
        let mut push = |section, path: &str, orig: Option<String>, letter| {
            st.files.push(File {
                section,
                path: path.into(),
                orig,
                letter,
            });
        };
        match rec.as_bytes().first() {
            Some(b'1' | b'2') => {
                let renamed = rec.starts_with('2');
                // `1 XY sub mH mI mW hH hI path`, and `2` adds a score before the path.
                let parts: Vec<&str> = rec.splitn(if renamed { 10 } else { 9 }, ' ').collect();
                let Some(path) = parts.last().filter(|_| parts.len() >= 9) else {
                    continue;
                };
                let orig = if renamed {
                    fields.next().map(str::to_string)
                } else {
                    None
                };
                let mut xy = parts[1].chars();
                let (x, y) = (xy.next().unwrap_or('.'), xy.next().unwrap_or('.'));
                if x != '.' {
                    push(Section::Staged, path, orig.clone(), x);
                }
                if y != '.' {
                    push(Section::Unstaged, path, orig, y);
                }
            }
            Some(b'u') => {
                if let Some(path) = rec.splitn(11, ' ').nth(10) {
                    push(Section::Unstaged, path, None, 'U');
                }
            }
            Some(b'?') => push(Section::Untracked, &rec[2.min(rec.len())..], None, '?'),
            _ => {}
        }
    }
    st.files.sort_by(|a, b| (a.section, &a.path).cmp(&(b.section, &b.path)));
    st
}

/// What a diff line is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Context,
    Added,
    Removed,
    /// `\ No newline at end of file`, about the line before it.
    NoNewline,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    pub kind: Kind,
    /// The text without its leading marker.
    pub text: String,
    pub old: Option<u32>,
    pub new: Option<u32>,
    /// The changed bytes of a removed line paired with an added one, and the other way round.
    pub changed: Option<(usize, usize)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hunk {
    pub old_start: u32,
    pub old_len: u32,
    pub new_start: u32,
    pub new_len: u32,
    /// The `@@ … @@` line, with the function name git found.
    pub header: String,
    pub lines: Vec<Line>,
}

/// One file's diff.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Diff {
    /// The lines before the first hunk (`diff --git`, `index`, `---`, `+++`), which a patch
    /// starts with.
    pub head: Vec<String>,
    pub hunks: Vec<Hunk>,
    pub binary: bool,
    /// Whether lines past [`MAX_DIFF_LINES`] were cut.
    pub truncated: bool,
}

impl Diff {
    pub fn added(&self) -> usize {
        self.count(Kind::Added)
    }

    pub fn removed(&self) -> usize {
        self.count(Kind::Removed)
    }

    fn count(&self, kind: Kind) -> usize {
        self.hunks
            .iter()
            .flat_map(|h| &h.lines)
            .filter(|l| l.kind == kind)
            .count()
    }
}

/// `-12,3` or `+12` as start and length.
fn range(s: &str) -> (u32, u32) {
    let s = &s[1..];
    match s.split_once(',') {
        Some((a, b)) => (a.parse().unwrap_or(0), b.parse().unwrap_or(0)),
        None => (s.parse().unwrap_or(0), 1),
    }
}

/// Reads one file's unified diff, as `git diff` writes it.
pub fn parse_diff(out: &str) -> Diff {
    let mut diff = Diff::default();
    let (mut old, mut new) = (0, 0);
    let mut total = 0;
    for raw in out.lines() {
        if raw.starts_with("@@ ") {
            let mut parts = raw.split(' ');
            let (o, n) = (parts.nth(1).unwrap_or("-0"), parts.next().unwrap_or("+0"));
            let ((old_start, old_len), (new_start, new_len)) = (range(o), range(n));
            (old, new) = (old_start, new_start);
            diff.hunks.push(Hunk {
                old_start,
                old_len,
                new_start,
                new_len,
                header: raw.into(),
                lines: Vec::new(),
            });
            continue;
        }
        let Some(hunk) = diff.hunks.last_mut() else {
            if raw.starts_with("Binary files ") || raw == "GIT binary patch" {
                diff.binary = true;
            }
            diff.head.push(raw.into());
            continue;
        };
        if total >= MAX_DIFF_LINES {
            diff.truncated = true;
            break;
        }
        total += 1;
        let (kind, text) = match raw.as_bytes().first() {
            Some(b'+') => (Kind::Added, &raw[1..]),
            Some(b'-') => (Kind::Removed, &raw[1..]),
            Some(b'\\') => (Kind::NoNewline, raw),
            Some(b' ') => (Kind::Context, &raw[1..]),
            None => (Kind::Context, ""),
            // A new file's header after the hunks of another; one file per diff here.
            _ => continue,
        };
        let (o, n) = match kind {
            Kind::Context => (Some(old), Some(new)),
            Kind::Added => (None, Some(new)),
            Kind::Removed => (Some(old), None),
            Kind::NoNewline => (None, None),
        };
        old += u32::from(o.is_some());
        new += u32::from(n.is_some());
        hunk.lines.push(Line {
            kind,
            text: text.into(),
            old: o,
            new: n,
            changed: None,
        });
    }
    for hunk in &mut diff.hunks {
        pair_words(&mut hunk.lines);
    }
    diff
}

/// Marks the changed middle of each removed line followed by as many added ones: the bytes
/// between their common start and common end. Cheap, and enough to spot a renamed word.
fn pair_words(lines: &mut [Line]) {
    let mut i = 0;
    while i < lines.len() {
        let dels = lines[i..].iter().take_while(|l| l.kind == Kind::Removed).count();
        if dels == 0 {
            i += 1;
            continue;
        }
        let adds = lines[i + dels..].iter().take_while(|l| l.kind == Kind::Added).count();
        if adds == dels {
            for k in 0..dels {
                let (a, b) = (&lines[i + k].text, &lines[i + dels + k].text);
                if a.len() > MAX_LINE || b.len() > MAX_LINE {
                    continue;
                }
                let (ra, rb) = changed(a, b);
                lines[i + k].changed = ra;
                lines[i + dels + k].changed = rb;
            }
        }
        i += dels + adds;
    }
}

/// A byte range, start and end.
type Span = (usize, usize);

/// The byte ranges of `a` and `b` between their common prefix and suffix; `None` for a side
/// with nothing there, or when the lines share nothing.
fn changed(a: &str, b: &str) -> (Option<Span>, Option<Span>) {
    let prefix: usize = a
        .char_indices()
        .zip(b.chars())
        .take_while(|((_, x), y)| x == y)
        .map(|((_, x), _)| x.len_utf8())
        .sum();
    let (ta, tb) = (&a[prefix..], &b[prefix..]);
    let suffix: usize = ta
        .chars()
        .rev()
        .zip(tb.chars().rev())
        .take_while(|(x, y)| x == y)
        .map(|(x, _)| x.len_utf8())
        .sum();
    if prefix + suffix == 0 {
        return (None, None);
    }
    let side = |s: &str| {
        let end = s.len() - suffix.min(s.len() - prefix);
        (end > prefix).then_some((prefix, end))
    };
    (side(a), side(b))
}

/// Which way a patch goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Way {
    /// Applied as written: staging unstaged lines into the index.
    Forward,
    /// Applied with `--reverse`: unstaging staged lines, or discarding unstaged ones.
    Reverse,
}

/// A patch of hunk `h` of `diff` with only the lines in `pick` (indices into the hunk's lines;
/// every line when `None`). The other changes turn into context where the side the patch is
/// applied to has them, and drop out where it does not, so the patch applies to that side
/// as it is. Apply it with `git apply --recount`; `None` when nothing picked is a change.
pub fn patch(diff: &Diff, h: usize, pick: Option<&[usize]>, way: Way) -> Option<String> {
    let hunk = diff.hunks.get(h)?;
    let picked = |i: usize| pick.is_none_or(|p| p.contains(&i));
    let mut body = String::new();
    let (mut old_len, mut new_len, mut any) = (0, 0, false);
    // Whether the line before a "no newline" mark was kept.
    let mut kept = false;
    for (i, line) in hunk.lines.iter().enumerate() {
        let marker = match (line.kind, picked(i), way) {
            (Kind::Context, ..) => Some(' '),
            (Kind::NoNewline, ..) => {
                if kept {
                    body.push_str(&line.text);
                    body.push('\n');
                }
                continue;
            }
            (Kind::Added, true, _) => Some('+'),
            (Kind::Removed, true, _) => Some('-'),
            // Applied forward, the patch's old side is what the index has now: an added line
            // left out is not there yet, a removed one left out still is.
            (Kind::Added, false, Way::Forward) | (Kind::Removed, false, Way::Reverse) => None,
            (Kind::Removed, false, Way::Forward) | (Kind::Added, false, Way::Reverse) => Some(' '),
        };
        kept = marker.is_some();
        let Some(m) = marker else { continue };
        any |= m != ' ';
        old_len += u32::from(m != '+');
        new_len += u32::from(m != '-');
        body.push(m);
        body.push_str(&line.text);
        body.push('\n');
    }
    if !any {
        return None;
    }
    let mut out = String::new();
    for line in &diff.head {
        out.push_str(line);
        out.push('\n');
    }
    out.push_str(&format!(
        "@@ -{},{old_len} +{},{new_len} @@\n",
        hunk.old_start, hunk.old_start
    ));
    out.push_str(&body);
    Some(out)
}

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
            Op::Stage(p) => format!("Staged {}", files(p)),
            Op::Unstage(p) => format!("Unstaged {}", files(p)),
            Op::Apply {
                cached: true,
                way: Way::Forward,
                ..
            } => "Staged the selection".into(),
            Op::Apply { cached: true, .. } => "Unstaged the selection".into(),
            Op::Apply { .. } => "Discarded the selection".into(),
            Op::StageNew { .. } => "Staged the selection".into(),
            Op::Discard { path, .. } => format!("Discarded {path}"),
            Op::Commit { amend: true, .. } => "Amended the last commit".into(),
            Op::Commit { .. } => "Committed".into(),
            Op::Push => "Pushed".into(),
            Op::Pull => "Pulled".into(),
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
        many => format!("{} files", many.len()),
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
    let out = cmd.output().map_err(|e| format!("cannot run git: {e}"))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        Err(message(&out.stderr, &out.stdout))
    }
}

/// The last line git wrote about a failure, the most telling one.
fn message(stderr: &[u8], stdout: &[u8]) -> String {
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
        .unwrap_or("git failed")
        .to_string()
}

/// Feeds `patch` to `git apply` on stdin.
fn apply(root: &Path, patch: &str, cached: bool, way: Way) -> Result<String, String> {
    let mut cmd = git(root);
    cmd.args(["apply", "--recount", "--whitespace=nowarn"]);
    if cached {
        cmd.arg("--cached");
    }
    if way == Way::Reverse {
        cmd.arg("--reverse");
    }
    let mut child = cmd
        .arg("-")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("cannot run git: {e}"))?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(patch.as_bytes()).map_err(|e| e.to_string())?;
    }
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(String::new())
    } else {
        Err(message(&out.stderr, &out.stdout))
    }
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

/// Reads `git diff --numstat -z` output into counts for `section`.
pub fn parse_numstat(out: &str, section: Section, into: &mut BTreeMap<(Section, String), (u32, u32)>) {
    let mut fields = out.split('\0');
    while let Some(rec) = fields.next() {
        let mut parts = rec.splitn(3, '\t');
        let (Some(a), Some(r), Some(path)) = (parts.next(), parts.next(), parts.next()) else {
            continue;
        };
        // A rename gives an empty path, then the old and the new.
        let path = if path.is_empty() {
            fields.next();
            fields.next().unwrap_or_default().to_string()
        } else {
            path.to_string()
        };
        if let (Ok(a), Ok(r)) = (a.parse(), r.parse()) {
            into.insert((section, path), (a, r));
        }
    }
}

/// Fills `status.counts`: the staged and unstaged numbers from git, an untracked file's from
/// its line count (only for small files, so a large one never holds the worker up).
pub fn count_lines(root: &Path, status: &mut Status) {
    let mut counts = BTreeMap::new();
    let quiet = ["-c", "core.quotePath=false", "diff", "--numstat", "-z", "--no-ext-diff"];
    if let Ok(out) = run(root, &[&quiet[..], &["--cached", "-M"]].concat()) {
        parse_numstat(&out, Section::Staged, &mut counts);
    }
    if let Ok(out) = run(root, &quiet) {
        parse_numstat(&out, Section::Unstaged, &mut counts);
    }
    for f in status
        .files
        .iter()
        .filter(|f| f.section == Section::Untracked)
        .take(200)
    {
        let path = root.join(&f.path);
        if std::fs::metadata(&path).is_ok_and(|m| m.len() <= 1 << 20)
            && let Ok(bytes) = std::fs::read(&path)
            && !bytes.contains(&0)
        {
            let n =
                bytes.iter().filter(|&&b| b == b'\n').count() + usize::from(bytes.last().is_some_and(|&b| b != b'\n'));
            counts.insert((Section::Untracked, f.path.clone()), (n as u32, 0));
        }
    }
    status.counts = counts;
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

/// One file of a commit: its path, its status letter and its diff.
#[derive(Debug, Clone, PartialEq)]
pub struct Changed {
    pub path: String,
    pub letter: char,
    pub diff: Diff,
}

/// Splits a diff of many files, as `git show` writes it, into one diff per file.
pub fn split_files(out: &str) -> Vec<Changed> {
    let mut files = Vec::new();
    let mut chunk = String::new();
    let mut flush = |chunk: &mut String| {
        if chunk.is_empty() {
            return;
        }
        let first = chunk.lines().next().unwrap_or("");
        // `diff --git a/x b/x`: the new path is after the last ` b/`.
        let path = first.rsplit_once(" b/").map_or("", |(_, p)| p).to_string();
        let letter = if chunk.contains("\nnew file mode") {
            'A'
        } else if chunk.contains("\ndeleted file mode") {
            'D'
        } else if chunk.contains("\nrename from") {
            'R'
        } else {
            'M'
        };
        files.push(Changed {
            path,
            letter,
            diff: parse_diff(chunk),
        });
        chunk.clear();
    };
    for line in out.split_inclusive('\n') {
        if line.starts_with("diff --git ") {
            flush(&mut chunk);
        }
        chunk.push_str(line);
    }
    flush(&mut chunk);
    files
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

#[cfg(test)]
mod tests;
