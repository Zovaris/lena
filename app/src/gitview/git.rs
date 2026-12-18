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
mod tests {
    use super::*;

    #[test]
    fn status_reads_the_branch_and_each_list() {
        let out = "# branch.oid 4be1d59aa1\0# branch.head feat/git-view\0# branch.upstream origin/feat/git-view\0\
                   # branch.ab +2 -1\0\
                   1 M. N... 100644 100644 100644 aaa bbb app/src/main.rs\0\
                   1 MM N... 100644 100644 100644 aaa bbb app/src/panes.rs\0\
                   1 .D N... 100644 100644 000000 aaa bbb old.txt\0\
                   2 R. N... 100644 100644 100644 aaa bbb R100 app/src/new name.rs\0app/src/old.rs\0\
                   u UU N... 100644 100644 100644 100644 a b c conflict.rs\0\
                   ? notes/draft one.md\0! target/\0";
        let st = parse_status(out);
        assert_eq!(st.branch.as_deref(), Some("feat/git-view"));
        assert_eq!((st.oid.as_str(), st.ahead, st.behind), ("4be1d59", 2, 1));
        assert_eq!(st.upstream.as_deref(), Some("origin/feat/git-view"));
        let got: Vec<(Section, &str, char)> = st
            .files
            .iter()
            .map(|f| (f.section, f.path.as_str(), f.letter))
            .collect();
        assert_eq!(
            got,
            [
                (Section::Staged, "app/src/main.rs", 'M'),
                (Section::Staged, "app/src/new name.rs", 'R'),
                (Section::Staged, "app/src/panes.rs", 'M'),
                (Section::Unstaged, "app/src/panes.rs", 'M'),
                (Section::Unstaged, "conflict.rs", 'U'),
                (Section::Unstaged, "old.txt", 'D'),
                (Section::Untracked, "notes/draft one.md", '?'),
            ]
        );
        assert_eq!(st.files[1].orig.as_deref(), Some("app/src/old.rs"));
        assert_eq!(st.count(Section::Staged), 3);
    }

    #[test]
    fn status_reads_a_detached_head_and_a_fresh_repository() {
        let st = parse_status("# branch.oid (initial)\0# branch.head (detached)\0");
        assert_eq!((st.branch, st.oid.as_str(), st.files.len()), (None, "", 0));
    }

    const DIFF: &str = "diff --git a/f.txt b/f.txt\nindex 1..2 100644\n--- a/f.txt\n+++ b/f.txt\n\
                        @@ -1,4 +1,4 @@ fn main\n one\n-let x = 1;\n+let y = 1;\n three\n four\n\
                        @@ -10,2 +10,3 @@\n ten\n+new\n eleven\n\\ No newline at end of file\n";

    #[test]
    fn a_diff_reads_hunks_numbers_and_changed_words() {
        let d = parse_diff(DIFF);
        assert_eq!((d.head.len(), d.hunks.len(), d.binary), (4, 2, false));
        let h = &d.hunks[0];
        assert_eq!((h.old_start, h.old_len, h.new_start, h.new_len), (1, 4, 1, 4));
        assert_eq!(h.header, "@@ -1,4 +1,4 @@ fn main");
        let kinds: Vec<Kind> = h.lines.iter().map(|l| l.kind).collect();
        assert_eq!(
            kinds,
            [Kind::Context, Kind::Removed, Kind::Added, Kind::Context, Kind::Context]
        );
        assert_eq!((h.lines[1].old, h.lines[1].new), (Some(2), None));
        assert_eq!((h.lines[2].old, h.lines[2].new), (None, Some(2)));
        assert_eq!((h.lines[3].old, h.lines[3].new), (Some(3), Some(3)));
        assert_eq!(h.lines[1].changed, Some((4, 5)), "x");
        assert_eq!(h.lines[2].changed, Some((4, 5)), "y");
        let tail = &d.hunks[1].lines;
        assert_eq!((tail[1].new, tail[3].kind), (Some(11), Kind::NoNewline));
        assert_eq!((d.added(), d.removed()), (2, 1));
    }

    #[test]
    fn a_binary_diff_says_so() {
        let d = parse_diff("diff --git a/i.png b/i.png\nindex 1..2 100644\nBinary files a/i.png and b/i.png differ\n");
        assert!(d.binary && d.hunks.is_empty());
    }

    #[test]
    fn a_long_diff_is_cut() {
        let mut s = String::from("--- a/x\n+++ b/x\n@@ -0,0 +1,30000 @@\n");
        for i in 0..30_000 {
            s.push_str(&format!("+{i}\n"));
        }
        let d = parse_diff(&s);
        assert!(d.truncated);
        assert_eq!(d.hunks[0].lines.len(), MAX_DIFF_LINES);
    }

    #[test]
    fn words_change_in_the_middle_only() {
        assert_eq!(changed("abc", "abc"), (None, None));
        assert_eq!(changed("foo(a)", "foo(bb)"), (Some((4, 5)), Some((4, 6))));
        assert_eq!(changed("añb", "acb"), (Some((1, 3)), Some((1, 2))));
        assert_eq!(changed("x", "y"), (None, None), "nothing shared, nothing marked");
        assert_eq!(changed("ab", "abc"), (None, Some((2, 3))));
    }

    #[test]
    fn a_partial_patch_keeps_what_the_other_side_has() {
        let d = parse_diff(DIFF);
        // Stage only the added line of the first hunk: the removed one stays as context.
        let fwd = patch(&d, 0, Some(&[2]), Way::Forward).unwrap();
        assert!(
            fwd.ends_with("@@ -1,4 +1,5 @@\n one\n let x = 1;\n+let y = 1;\n three\n four\n"),
            "{fwd}"
        );
        // Unstage only the removed line: the added one is in the index, so stays as context.
        let rev = patch(&d, 0, Some(&[1]), Way::Reverse).unwrap();
        assert!(
            rev.ends_with("@@ -1,5 +1,4 @@\n one\n-let x = 1;\n let y = 1;\n three\n four\n"),
            "{rev}"
        );
        assert_eq!(
            patch(&d, 0, Some(&[0]), Way::Forward),
            None,
            "context alone is no patch"
        );
        let whole = patch(&d, 1, None, Way::Forward).unwrap();
        assert!(
            whole.ends_with("+new\n eleven\n\\ No newline at end of file\n"),
            "{whole}"
        );
    }

    /// A repository in a fresh temporary folder, removed on drop.
    struct Repo(PathBuf);

    impl Repo {
        fn new(name: &str) -> Repo {
            let dir = std::env::temp_dir().join(format!("terminal-gitview-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            let repo = Repo(dir);
            repo.git(&["init", "-q", "-b", "main"]);
            repo.git(&["config", "user.name", "test"]);
            repo.git(&["config", "user.email", "test@example.com"]);
            repo.git(&["config", "commit.gpgsign", "false"]);
            repo
        }

        fn git(&self, args: &[&str]) -> String {
            run(&self.0, args).unwrap_or_else(|e| panic!("git {args:?}: {e}"))
        }

        fn write(&self, name: &str, text: &str) {
            std::fs::write(self.0.join(name), text).unwrap();
        }

        fn file(&self, section: Section, path: &str) -> File {
            status(&self.0)
                .unwrap()
                .files
                .into_iter()
                .find(|f| f.section == section && f.path == path)
                .unwrap_or_else(|| panic!("{path} not in {section:?}"))
        }
    }

    impl Drop for Repo {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn staging_and_unstaging_single_lines_round_trips_through_git_apply() {
        let repo = Repo::new("lines");
        repo.write("f.txt", "a\nb\nc\nd\ne\nf\ng\nh\n");
        repo.git(&["add", "f.txt"]);
        repo.git(&["commit", "-q", "-m", "init"]);
        repo.write("f.txt", "a\nB\nc\nd\ne\nf\ng\nh\ni\n");

        let d = diff(&repo.0, &repo.file(Section::Unstaged, "f.txt"));
        assert_eq!(d.hunks.len(), 1);
        let lines = &d.hunks[0].lines;
        let added_b = lines.iter().position(|l| l.text == "B").unwrap();
        let p = patch(&d, 0, Some(&[added_b]), Way::Forward).unwrap();
        perform(
            &repo.0,
            &Op::Apply {
                patch: p,
                cached: true,
                way: Way::Forward,
            },
        )
        .unwrap();
        assert_eq!(repo.git(&["show", ":f.txt"]), "a\nb\nB\nc\nd\ne\nf\ng\nh\n");

        // Stage the rest of the file, then take the added `i` back out of the index alone.
        let d = diff(&repo.0, &repo.file(Section::Unstaged, "f.txt"));
        for h in 0..d.hunks.len() {
            let p = patch(&d, h, None, Way::Forward).unwrap();
            perform(
                &repo.0,
                &Op::Apply {
                    patch: p,
                    cached: true,
                    way: Way::Forward,
                },
            )
            .unwrap();
        }
        assert_eq!(repo.git(&["show", ":f.txt"]), "a\nB\nc\nd\ne\nf\ng\nh\ni\n");
        let staged = diff(&repo.0, &repo.file(Section::Staged, "f.txt"));
        let (h, i) = staged
            .hunks
            .iter()
            .enumerate()
            .find_map(|(h, hunk)| hunk.lines.iter().position(|l| l.text == "i").map(|i| (h, i)))
            .unwrap();
        let p = patch(&staged, h, Some(&[i]), Way::Reverse).unwrap();
        perform(
            &repo.0,
            &Op::Apply {
                patch: p,
                cached: true,
                way: Way::Reverse,
            },
        )
        .unwrap();
        assert_eq!(repo.git(&["show", ":f.txt"]), "a\nB\nc\nd\ne\nf\ng\nh\n");
        assert_eq!(
            std::fs::read_to_string(repo.0.join("f.txt")).unwrap(),
            "a\nB\nc\nd\ne\nf\ng\nh\ni\n"
        );

        // Discard the unstaged `i` from the work tree.
        let d = diff(&repo.0, &repo.file(Section::Unstaged, "f.txt"));
        let p = patch(&d, 0, None, Way::Reverse).unwrap();
        perform(
            &repo.0,
            &Op::Apply {
                patch: p,
                cached: false,
                way: Way::Reverse,
            },
        )
        .unwrap();
        assert_eq!(
            std::fs::read_to_string(repo.0.join("f.txt")).unwrap(),
            "a\nB\nc\nd\ne\nf\ng\nh\n"
        );
    }

    #[test]
    fn a_line_of_an_untracked_file_stages_with_intent_to_add() {
        let repo = Repo::new("intent");
        repo.write("init.txt", "x\n");
        repo.git(&["add", "init.txt"]);
        repo.git(&["commit", "-q", "-m", "init"]);
        repo.write("new.txt", "one\ntwo\nthree\n");
        let d = diff(&repo.0, &repo.file(Section::Untracked, "new.txt"));
        let two = d.hunks[0].lines.iter().position(|l| l.text == "two").unwrap();
        let patch = patch(&d, 0, Some(&[two]), Way::Forward).unwrap();
        perform(
            &repo.0,
            &Op::StageNew {
                path: "new.txt".into(),
                patch,
            },
        )
        .unwrap();
        assert_eq!(repo.git(&["show", ":new.txt"]), "two\n");
        repo.file(Section::Staged, "new.txt");
        repo.file(Section::Unstaged, "new.txt");
        let bad = Op::StageNew {
            path: "other.txt".into(),
            patch: "not a patch".into(),
        };
        repo.write("other.txt", "a\n");
        assert!(perform(&repo.0, &bad).is_err());
        repo.file(Section::Untracked, "other.txt");
    }

    #[test]
    fn files_stage_unstage_discard_and_commit() {
        let repo = Repo::new("files");
        repo.write("new.txt", "hello\n");
        let file = repo.file(Section::Untracked, "new.txt");
        let d = diff(&repo.0, &file);
        assert_eq!((d.added(), d.hunks[0].lines[0].text.as_str()), (1, "hello"));
        perform(&repo.0, &Op::Stage(vec!["new.txt".into()])).unwrap();
        repo.file(Section::Staged, "new.txt");
        perform(&repo.0, &Op::Unstage(vec!["new.txt".into()])).unwrap();
        repo.file(Section::Untracked, "new.txt");
        perform(&repo.0, &Op::Stage(vec!["new.txt".into()])).unwrap();
        perform(
            &repo.0,
            &Op::Commit {
                message: "feat: add new".into(),
                amend: false,
            },
        )
        .unwrap();
        assert_eq!(last_subject(&repo.0), "feat: add new");
        repo.write("new.txt", "changed\n");
        perform(
            &repo.0,
            &Op::Discard {
                path: "new.txt".into(),
                untracked: false,
            },
        )
        .unwrap();
        assert_eq!(std::fs::read_to_string(repo.0.join("new.txt")).unwrap(), "hello\n");
        repo.write("junk.txt", "x\n");
        perform(
            &repo.0,
            &Op::Discard {
                path: "junk.txt".into(),
                untracked: true,
            },
        )
        .unwrap();
        assert!(!repo.0.join("junk.txt").exists());
        let err = perform(
            &repo.0,
            &Op::Commit {
                message: "empty".into(),
                amend: false,
            },
        )
        .unwrap_err();
        assert!(!err.is_empty());
        perform(
            &repo.0,
            &Op::Commit {
                message: "feat: renamed".into(),
                amend: true,
            },
        )
        .unwrap();
        assert_eq!(last_subject(&repo.0), "feat: renamed");
        assert_eq!(dirs(&repo.0).map(|d| d.1), Some(None), "not a linked worktree");
    }

    #[test]
    fn numstat_counts_each_file_and_a_rename_by_its_new_path() {
        let mut c = BTreeMap::new();
        parse_numstat(
            "3\t1\tsrc/a.rs\0-\t-\tlogo.png\x002\t0\t\0old.rs\0new.rs\0",
            Section::Staged,
            &mut c,
        );
        assert_eq!(c.get(&(Section::Staged, "src/a.rs".into())), Some(&(3, 1)));
        assert_eq!(c.get(&(Section::Staged, "new.rs".into())), Some(&(2, 0)));
        assert!(
            !c.contains_key(&(Section::Staged, "logo.png".into())),
            "binary has no count"
        );
    }

    #[test]
    fn a_log_reads_each_commit() {
        let log =
            parse_log("a41c9e2\x1ffix: round\x1fdraugar\x1f1700000000\x1e\n7d02b1f\x1fchore\x1fmo\x1f1699990000\x1e\n");
        assert_eq!(log.len(), 2);
        assert_eq!((log[0].hash.as_str(), log[0].time), ("a41c9e2", 1_700_000_000));
        assert_eq!(log[1].subject, "chore");
    }

    #[test]
    fn a_commit_splits_into_its_files() {
        let out = format!(
            "{DIFF}diff --git a/n.txt b/n.txt\nnew file mode 100644\n--- /dev/null\n+++ b/n.txt\n@@ -0,0 +1 @@\n+hi\n"
        );
        let files = split_files(&out);
        assert_eq!(files.len(), 2);
        assert_eq!((files[0].path.as_str(), files[0].letter), ("f.txt", 'M'));
        assert_eq!((files[1].path.as_str(), files[1].letter), ("n.txt", 'A'));
        assert_eq!(files[1].diff.added(), 1);
    }
}
