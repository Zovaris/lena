//! The parts of the pane's caption the git view fills in.

use crate::chrome::tokens::{font, radius};
use rune::{El, el, row, text};

use crate::State;
use crate::chrome::{icons, mono};
use crate::gitview::look::{CHAR_W, glyph, label};
use crate::gitview::{Layout, Mode, View, glyphs};
use crate::panes::PaneId;
use crate::pr::{Checks, State as PrState};
use crate::theme::{Rgb, color, p};

use super::*;

/// Below this pane width the upstream, and what a mark or a spinner already says, leave their
/// room to the branch.
const UPSTREAM_W: f32 = 600.0;
/// Below this pane width the pull request is its number and the mark of its checks, and what is
/// ahead and behind is left to the Pull and Push buttons.
const COUNTS_W: f32 = 300.0;

/// The parts of the caption the git view fills in: after the program, the branch, ahead and
/// behind, and the upstream; before the position, the pull request with its checks and the
/// layout button. A narrow pane, `w` wide, leaves out the upstream, then what is ahead and behind
/// and the worktree, and shortens the checks down to their mark, a different shape for each state.
/// `None` until there is a branch to show, so the caption keeps the folder.
pub fn caption(v: &View, id: PaneId, focused: bool, w: f32) -> Option<(Vec<El>, Vec<El>)> {
    if v.health != crate::gitview::Health::Ready || !v.loaded {
        return None;
    }
    let pal = p();
    // A long pull request number takes its room from the counts, not from the branch.
    let digits = v.pr.map_or(0, |pr| pr.number.max(1).ilog10() + 1);
    let compact = w < COUNTS_W + digits.saturating_sub(3) as f32 * 2.0 * CHAR_W;
    let st = &v.status;
    let soft = if focused { pal.dim } else { pal.faint };
    let branch = st
        .branch
        .clone()
        .unwrap_or_else(|| crate::t!("git.caption.detached", oid = st.oid));
    let mono12 = |s: String, ink: Rgb| text(s).font(mono(font::LABEL, 400.0)).color(color(ink)).max_lines(1);
    let mut left = vec![
        mono12(branch, if focused { pal.fg } else { pal.dim })
            .key(format!("caption-branch-{id}"))
            .shrink(),
    ];
    // A pull or push in a narrow pane needs their room for its spinner, and changes them anyway.
    let counts = !compact && (v.busy.is_none() || w >= UPSTREAM_W);
    if st.ahead > 0 && counts {
        left.push(
            row()
                .gap(2.0)
                .center_y()
                .child(glyph(&icons::ARROW_UP, 11.0, soft))
                .child(mono12(st.ahead.to_string(), soft)),
        );
    }
    if st.behind > 0 && counts {
        left.push(
            row()
                .gap(2.0)
                .center_y()
                .child(glyph(&icons::ARROW_DOWN, 11.0, pal.warn))
                .child(mono12(st.behind.to_string(), pal.warn)),
        );
    }
    match &st.upstream {
        Some(_) if w < UPSTREAM_W => {}
        Some(up) => left.push(
            text(up.clone())
                .font(mono(font::LABEL, 400.0))
                .color(color(pal.faint))
                .truncate_head()
                // The upstream gives way before the branch.
                .shrink_by(1000.0),
        ),
        None if st.branch.is_some() && !compact => {
            left.push(mono12(crate::t!("git.caption.no-upstream").into(), pal.faint).shrink())
        }
        None => {}
    }
    if let Some(wt) = v.worktree.as_ref().filter(|_| !compact) {
        left.push(
            row()
                .gap(4.0)
                .center_y()
                .child(glyph(&icons::FOLDER_GIT, 12.0, pal.faint))
                .shrink()
                .child(mono12(wt.clone(), pal.faint).shrink()),
        );
    }
    let mut right = Vec::new();
    if let Some(pr) = v.pr.filter(|_| v.gh == crate::gitview::Gh::Ready) {
        let open = pr.state == PrState::Open;
        let (mark, ink) = match pr.checks {
            _ if !open => (None, pal.faint),
            Checks::None => (None, soft),
            Checks::Passing => (Some(&icons::CIRCLE_CHECK), soft),
            Checks::Pending => (Some(&icons::CIRCLE_DASHED), pal.warn),
            Checks::Failing => (Some(&icons::CIRCLE_X), pal.ansi[1]),
        };
        let checks = match v
            .own
            .as_deref()
            .filter(|d| d.number == pr.number && !d.checks.is_empty())
        {
            _ if compact => None,
            Some(d) if open && w < SINGLE => Some(format!("{}/{}", d.passed(), d.checks.len())),
            Some(d) if open => Some(crate::t!(
                "git.caption.checks",
                passed = d.passed(),
                total = d.checks.len()
            )),
            // The mark says it alone where the words would push the branch out.
            _ if w < UPSTREAM_W && mark.is_some() => None,
            _ => Some(pr.status().to_string()),
        };
        right.push(
            row()
                .key("git-pr")
                .gap(5.0)
                .center_y()
                .help(pr.summary())
                .label(pr.summary())
                .children((!compact).then(|| glyph(&icons::GIT_PULL_REQUEST, 12.0, soft)))
                .child(mono12(format!("#{}", pr.number), soft))
                .children(mark.map(|g| glyph(g, 12.0, ink).key("git-pr-checks")))
                .children(checks.map(|c| mono12(c, ink))),
        );
    }
    if let Some(busy) = v.busy {
        right.push(
            row()
                .key("git-busy-part")
                .gap(5.0)
                .center_y()
                .help(super::busy_word(busy))
                .label(super::busy_word(busy))
                .child(
                    rune::icon(&icons::LOADER_CIRCLE, 11.0)
                        .key("git-busy")
                        .color(color(pal.faint))
                        .looping(rune::LoopSpec::rotation(1.0)),
                )
                .children((w >= UPSTREAM_W).then(|| label(super::busy_word(busy), font::CAPTION, soft))),
        );
    }
    if v.mode == Mode::Changes {
        let (g, name) = match v.layout {
            Layout::List => (&glyphs::ROWS, crate::t!("git.caption.to-stream")),
            Layout::Stream => (&glyphs::COLUMNS, crate::t!("git.caption.to-list")),
        };
        right.push(
            el().key(format!("git-layout-{id}"))
                .size(20.0, 18.0)
                .center()
                .radius(radius::SM)
                .hover(color(pal.raised))
                .role("button")
                .label(name)
                .help(name)
                .on_press(move |s: &mut State| with(s, id, View::toggle_layout))
                .child(glyph(g, 13.0, soft)),
        );
    }
    Some((left, right))
}
