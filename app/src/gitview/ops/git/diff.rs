//! Reading unified diffs: hunks, lines and the changed words of paired lines.

use super::*;
use crate::gitview::wrap::Breaks;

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
    /// Where the text wraps at the width it was last drawn in.
    pub breaks: Breaks,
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
            breaks: Breaks::default(),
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
pub(super) fn changed(a: &str, b: &str) -> (Option<Span>, Option<Span>) {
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
