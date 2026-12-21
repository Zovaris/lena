//! How tall the stream's rows are, and a commit's files counted as the same rows.

use super::{HEAD, SRow};
use crate::gitview::git::{Changed, Diff};
use crate::gitview::look::LINE;
use crate::gitview::wrap::Rows;
use crate::gitview::{View, key_of};

/// The lines `r` has in `w` points of text, in the file whose diff is `d`, and how tall each is.
fn size(r: SRow, d: Option<&Diff>, w: f32) -> (usize, f32) {
    match r {
        SRow::File(_) => (1, HEAD),
        SRow::Line(_, h, l) => {
            let line = d.and_then(|d| d.hunks.get(h)?.lines.get(l));
            (line.map_or(1, |l| l.height_in(w)), LINE)
        }
        SRow::Hunk(..) | SRow::Note(_) => (1, LINE),
    }
}

impl View {
    /// The stream's rows as last drawn.
    pub fn stream_rows(&self) -> Rows<'_> {
        let w = self.sight.get().text_w;
        Rows {
            len: self.stream.len(),
            size: Box::new(move |k| {
                let r = self.stream[k];
                let file = self.status.files.get(r.file());
                size(r, file.and_then(|f| self.diffs.get(&key_of(f))), w)
            }),
        }
    }
}

/// Row `k` of a commit's `files`, each a header over its hunks.
pub fn commit_row(files: &[Changed], mut k: usize) -> Option<SRow> {
    for (i, f) in files.iter().enumerate() {
        if k == 0 {
            return Some(SRow::File(i));
        }
        k -= 1;
        for (h, hunk) in f.diff.hunks.iter().enumerate() {
            if k == 0 {
                return Some(SRow::Hunk(i, h));
            }
            k -= 1;
            if k < hunk.lines.len() {
                return Some(SRow::Line(i, h, k));
            }
            k -= hunk.lines.len();
        }
    }
    None
}

/// The rows of a commit's `files` with `w` points of text.
pub fn commit_rows(files: &[Changed], w: f32) -> Rows<'_> {
    let len = files
        .iter()
        .map(|f| 1 + f.diff.hunks.iter().map(|h| 1 + h.lines.len()).sum::<usize>())
        .sum();
    Rows {
        len,
        size: Box::new(move |k| match commit_row(files, k) {
            Some(r) => size(r, Some(&files[r.file()].diff), w),
            None => (1, LINE),
        }),
    }
}
