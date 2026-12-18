//! The rows a diff is drawn as: unified, or paired side by side.

use super::*;

/// The unified rows of `diff`: each hunk's header, then its lines but the "no newline" marks.
pub fn rows(diff: &Diff) -> Vec<Row> {
    let mut out = Vec::new();
    for (h, hunk) in diff.hunks.iter().enumerate() {
        out.push(Row { hunk: h, line: None });
        for (i, line) in hunk.lines.iter().enumerate() {
            if line.kind != Kind::NoNewline {
                out.push(Row { hunk: h, line: Some(i) });
            }
        }
    }
    out
}

/// The side-by-side rows of `diff`: context on both sides, and each run of removed lines beside
/// the added lines after it.
pub fn pairs(diff: &Diff) -> Vec<Pair> {
    let mut out = Vec::new();
    for (h, hunk) in diff.hunks.iter().enumerate() {
        out.push(Pair {
            hunk: h,
            left: None,
            right: None,
            header: true,
        });
        let lines = &hunk.lines;
        let mut i = 0;
        while i < lines.len() {
            match lines[i].kind {
                Kind::Context => {
                    out.push(Pair {
                        hunk: h,
                        left: Some(i),
                        right: Some(i),
                        header: false,
                    });
                    i += 1;
                }
                Kind::NoNewline => i += 1,
                Kind::Removed | Kind::Added => {
                    let take = |from: usize, kind| {
                        (from..lines.len())
                            .filter(|&k| lines[k].kind != Kind::NoNewline)
                            .take_while(|&k| lines[k].kind == kind)
                            .collect::<Vec<_>>()
                    };
                    let dels = take(i, Kind::Removed);
                    let after = dels.last().map_or(i, |&k| k + 1);
                    let adds = take(after, Kind::Added);
                    let end = adds.last().or(dels.last()).map_or(i + 1, |&k| k + 1);
                    for k in 0..dels.len().max(adds.len()) {
                        out.push(Pair {
                            hunk: h,
                            left: dels.get(k).copied(),
                            right: adds.get(k).copied(),
                            header: false,
                        });
                    }
                    i = end;
                }
            }
        }
    }
    out
}
