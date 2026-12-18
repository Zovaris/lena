//! Building and applying the patches that stage, unstage or discard single hunks and lines.

use std::io::Write as _;
use std::path::Path;
use std::process::Stdio;

use super::cmd::message;
use super::*;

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

/// Feeds `patch` to `git apply` on stdin.
pub(super) fn apply(root: &Path, patch: &str, cached: bool, way: Way) -> Result<String, String> {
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
        .map_err(|e| crate::t!("git.error.cannot-run", error = e))?;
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
