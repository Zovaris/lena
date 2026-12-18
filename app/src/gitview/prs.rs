//! The pull requests view: the list from `gh pr status` grouped as This branch, Yours and
//! Review requested (two lines a row: the title, then `#212 · branch · age`), and the selected
//! one's detail: its title, one meta line, Check out, Open in browser and Merge (each dimmed
//! with the reason when it cannot run), then Checks, Reviews, Changes and Description as rows.

use rune::{El, el, row, text};

use super::gh::{Gh, Item, Run};
use super::look::{counts, glyph, label, small_code, strong};
use super::view::{column_top, with, with_tx};
use super::{View, glyphs, states};
use crate::State;
use crate::chrome::controls::{CONTROL_H, RADIUS, button};
use crate::chrome::{icons, mono, ui};
use crate::panes::PaneId;
use crate::pr::{Checks, State as PrState};
use crate::theme::{Rgb, color, p};

const ITEM_H: f32 = 46.0;
const GROUP_H: f32 = 28.0;
const DETAIL_ROW: f32 = 26.0;

fn mark(checks: Checks, state: PrState) -> (&'static rune::Icon, Rgb) {
    let pal = p();
    match (state, checks) {
        (PrState::Merged, _) => (&icons::GIT_PULL_REQUEST, pal.faint),
        (PrState::Closed, _) => (&icons::CIRCLE_X, pal.faint),
        (_, Checks::Failing) => (&icons::CIRCLE_X, pal.ssh),
        (_, Checks::Pending) => (&icons::CIRCLE_DASHED, pal.warn),
        (_, Checks::Passing) => (&icons::CIRCLE_CHECK, pal.dim),
        (_, Checks::None) => (&icons::GIT_PULL_REQUEST, pal.dim),
    }
}

fn item_row(v: &View, id: PaneId, it: &Item, i: usize, w: f32) -> El {
    let pal = p();
    let (g, ink) = mark(it.checks, it.state);
    let mut r = row()
        .key(format!("git-pr-{}", it.number))
        .w(w)
        .h(ITEM_H)
        .px(8.0)
        .gap(8.0)
        .radius(RADIUS)
        .hover(color(pal.hover))
        .label(format!("#{} {}", it.number, it.title))
        .on_press(move |s: &mut State| with(s, id, |v| v.select_pr(i)))
        .child(rune::col().pt(8.0).child(glyph(g, 13.0, ink)))
        .child(
            rune::col()
                .shrink()
                .grow(1.0)
                .gap(2.0)
                .child(
                    text(it.title.clone())
                        .font(ui(12.5, 400.0))
                        .color(color(pal.fg))
                        .max_lines(1),
                )
                .child(small_code(
                    format!(
                        "#{} · {} · {}",
                        it.number,
                        it.branch,
                        super::gh::age(v.now() - it.updated)
                    ),
                    pal.faint,
                )),
        )
        .pt(6.0);
    if i == v.pr_sel {
        r = r.fill(color(pal.raised));
    }
    r
}

/// The list column.
pub fn list(v: &View, id: PaneId, w: f32, h: f32) -> El {
    let pal = p();
    let mut col = rune::col()
        .key("git-prs")
        .w(w)
        .h(h)
        .clip_rounded(0.0)
        .children(column_top(v, id, w));
    if v.gh != Gh::Ready {
        return col;
    }
    let Some(lists) = &v.prs else {
        return col.child(label("Asking GitHub…", 12.0, pal.faint).px(12.0).pt(8.0));
    };
    if lists.len() == 0 {
        return col.child(
            label("No open pull requests for you here", 12.0, pal.faint)
                .px(12.0)
                .pt(8.0),
        );
    }
    let all = lists.all();
    let mut shown = std::collections::HashSet::new();
    let mut inner = rune::col().px(4.0);
    for (title, group) in [
        ("This branch", &lists.this),
        ("Yours", &lists.yours),
        ("Review requested", &lists.review),
    ] {
        let items: Vec<&Item> = group.iter().filter(|it| shown.insert(it.number)).collect();
        if items.is_empty() {
            continue;
        }
        inner = inner.child(
            row()
                .h(GROUP_H)
                .px(6.0)
                .gap(6.0)
                .center_y()
                .child(strong(title, 12.0, pal.fg))
                .child(label(items.len().to_string(), 11.5, pal.faint)),
        );
        for it in items {
            let i = all.iter().position(|a| a.number == it.number).unwrap_or(0);
            inner = inner.child(item_row(v, id, it, i, w - 8.0));
        }
    }
    col = col.child(inner);
    col
}

fn section(title: &str, aside: String) -> El {
    row()
        .pt(18.0)
        .pb(4.0)
        .gap(8.0)
        .center_y()
        .child(strong(title, 12.5, p().fg))
        .child(label(aside, 11.5, p().faint))
}

/// The detail of the selected pull request.
pub fn detail(v: &View, id: PaneId, w: f32, h: f32) -> El {
    let pal = p();
    if matches!(v.gh, Gh::Missing | Gh::SignedOut) {
        return states::no_gh(v, id, w, h);
    }
    let base = rune::col()
        .key("git-pr-detail")
        .w(w)
        .h(h)
        .clip_rounded(0.0)
        .px(24.0)
        .pt(14.0);
    let Some(d) = v.detail.as_deref().filter(|d| Some(d.number) == v.selected_pr()) else {
        let what = match &v.prs {
            Some(l) if l.len() == 0 => "",
            _ => "Loading…",
        };
        return base.child(label(what, 12.0, pal.faint));
    };
    let now = v.now();
    let state = match d.state {
        Some(PrState::Open) => "open",
        Some(PrState::Merged) => "merged",
        _ => "closed",
    };
    let meta = row()
        .gap(5.0)
        .center_y()
        .child(label(format!("#{} · {state} ·", d.number), 12.0, pal.dim))
        .child(small_code(d.head.clone(), pal.fg))
        .child(label("into", 12.0, pal.dim))
        .child(small_code(d.base.clone(), pal.fg))
        .child(label(
            format!("· opened {} ago by {}", super::gh::age(now - d.created), d.author),
            12.0,
            pal.dim,
        ));
    let here = v.status.branch.as_deref() == Some(d.head.as_str());
    let blocked = d.merge_blocked();
    let actions = row()
        .key("git-pr-actions")
        .pt(12.0)
        .gap(8.0)
        .center_y()
        .child(
            button("git-pr-checkout", if here { "Checked out" } else { "Check out" })
                .keycap("c")
                .disabled(here)
                .build()
                .on_press(move |s: &mut State| with(s, id, View::checkout_pr)),
        )
        .child(
            button("git-pr-open", "Open in browser")
                .icon(&glyphs::EXTERNAL_LINK)
                .keycap("o")
                .build()
                .on_press(move |s: &mut State, tx: &mut rune::Tx| with_tx(s, tx, id, View::open_pr)),
        )
        .child(
            button("git-pr-merge", "Merge")
                .keycap("m")
                .disabled(blocked.is_some())
                .build()
                .on_press(move |s: &mut State| with(s, id, View::merge_pr)),
        )
        .children(blocked.map(|why| {
            row()
                .key("git-pr-blocked")
                .h(CONTROL_H)
                .px(8.0)
                .center_y()
                .radius(RADIUS)
                .fill(color(pal.attn_bg))
                .border(1.0, color(pal.warn).alpha(0.5))
                .child(label(why, 12.0, pal.warn))
        }));
    let mut col = base
        .child(strong(d.title.clone(), 15.0, pal.fg))
        .child(meta.pt(4.0))
        .child(actions);
    // Checks.
    let total = d.checks.len();
    col = col.child(section(
        "Checks",
        if total == 0 {
            "none".into()
        } else {
            format!("{} of {total} passed", d.passed())
        },
    ));
    for c in &d.checks {
        let (g, ink, word) = match c.run {
            Run::Passed => (&icons::CIRCLE_CHECK, pal.dim, "Passed"),
            Run::Failed => (&icons::CIRCLE_X, pal.ssh, "Failed"),
            Run::Running => (&icons::CIRCLE_DASHED, pal.warn, "Running"),
            Run::Skipped => (&icons::MINUS, pal.faint, "Skipped"),
        };
        col = col.child(
            row()
                .h(DETAIL_ROW)
                .gap(8.0)
                .center_y()
                .child(glyph(g, 13.0, ink))
                .child(
                    text(c.name.clone())
                        .font(mono(12.5, 400.0))
                        .color(color(pal.fg))
                        .max_lines(1)
                        .w(150.0),
                )
                .child(label(word, 12.0, if c.run == Run::Passed { pal.dim } else { ink }))
                .child(el().grow(1.0))
                .children(c.secs.map(|s| small_code(super::gh::duration(s), pal.faint))),
        );
    }
    // Reviews.
    let approved = d.reviews.iter().filter(|r| r.verdict == "Approved").count();
    col = col.child(section(
        "Reviews",
        if d.reviews.is_empty() {
            "none yet".into()
        } else {
            format!("{approved} of {} approved", d.reviews.len())
        },
    ));
    for r in &d.reviews {
        let ok = r.verdict == "Approved";
        col = col.child(
            row()
                .h(DETAIL_ROW)
                .gap(8.0)
                .center_y()
                .child(glyph(
                    if ok {
                        &icons::CIRCLE_CHECK
                    } else {
                        &icons::CIRCLE_DASHED
                    },
                    13.0,
                    if ok { pal.dim } else { pal.warn },
                ))
                .child(
                    text(r.author.clone())
                        .font(mono(12.5, 400.0))
                        .color(color(pal.fg))
                        .max_lines(1)
                        .w(150.0),
                )
                .child(label(r.verdict.clone(), 12.0, pal.dim))
                .child(el().grow(1.0))
                .child(small_code(super::gh::age(now - r.at), pal.faint)),
        );
    }
    // Changes.
    col = col
        .child(section(
            "Changes",
            if d.files == 1 {
                "1 file".into()
            } else {
                format!("{} files", d.files)
            },
        ))
        .child(
            row()
                .h(DETAIL_ROW)
                .gap(8.0)
                .center_y()
                .child(counts(d.added, d.removed).w(158.0))
                .child(label(
                    if d.commits == 1 {
                        "1 commit".into()
                    } else {
                        format!("{} commits", d.commits)
                    },
                    12.0,
                    pal.dim,
                )),
        );
    if !d.body.trim().is_empty() {
        col = col.child(section("Description", String::new())).child(
            text(d.body.trim().to_string())
                .font(ui(12.5, 400.0))
                .color(color(pal.dim))
                .max_lines(14)
                .max_w(720.0),
        );
    }
    col
}
