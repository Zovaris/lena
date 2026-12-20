//! Reading `git status --porcelain=v2 -z` and `git diff --numstat` into the file lists.

use std::collections::BTreeMap;
use std::path::Path;

use super::*;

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
        let rec = match record(rec) {
            Record::Oid(o) if o != "(initial)" => {
                st.oid = o.chars().take(7).collect();
                continue;
            }
            Record::Head(h) if h != "(detached)" => {
                st.branch = Some(h.into());
                continue;
            }
            Record::Upstream(u) => {
                st.upstream = Some(u.into());
                continue;
            }
            Record::AheadBehind(ahead, behind) => {
                (st.ahead, st.behind) = (ahead.unwrap_or(0), behind.unwrap_or(0));
                continue;
            }
            Record::Untracked(rec) => rec,
            Record::Changed(rec) => rec,
            _ => continue,
        };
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

/// One record of `git status --porcelain=v2 --branch`, a line or (with `-z`) a field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Record<'a> {
    /// `# branch.oid`: the commit, `(initial)` before the first.
    Oid(&'a str),
    /// `# branch.head`: the branch, `(detached)` when there is none.
    Head(&'a str),
    /// `# branch.upstream`.
    Upstream(&'a str),
    /// `# branch.ab +2 -1`: commits ahead of and behind the upstream.
    AheadBehind(Option<u32>, Option<u32>),
    /// Any other header.
    Header,
    /// `? path`: an untracked file, the whole record.
    Untracked(&'a str),
    /// `! path`: an ignored file.
    Ignored,
    /// A changed, renamed or unmerged entry (`1`, `2`, `u`), the whole record.
    Changed(&'a str),
    /// An empty record.
    Empty,
}

/// What `rec` is, from `git status --porcelain=v2 --branch`.
pub fn record(rec: &str) -> Record<'_> {
    if let Some(header) = rec.strip_prefix("# ") {
        let (key, value) = header.split_once(' ').unwrap_or((header, ""));
        return match key {
            "branch.oid" => Record::Oid(value),
            "branch.head" => Record::Head(value),
            "branch.upstream" => Record::Upstream(value),
            "branch.ab" => {
                let (mut ahead, mut behind) = (None, None);
                for part in value.split_whitespace() {
                    if let Some(n) = part.strip_prefix('+') {
                        ahead = n.parse().ok();
                    } else if let Some(n) = part.strip_prefix('-') {
                        behind = n.parse().ok();
                    }
                }
                Record::AheadBehind(ahead, behind)
            }
            _ => Record::Header,
        };
    }
    if rec.is_empty() {
        Record::Empty
    } else if rec.starts_with("? ") {
        Record::Untracked(rec)
    } else if rec.starts_with("! ") {
        Record::Ignored
    } else if rec.starts_with('#') {
        Record::Header
    } else {
        Record::Changed(rec)
    }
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
