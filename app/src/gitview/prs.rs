//! The pull requests view: the list from `gh pr status` grouped as This branch, Yours and
//! Review requested (two lines a row: the title, then `#212 · branch · age`), and the selected
//! one's detail: its title, one meta line, Check out, Open in browser and Merge (each dimmed
//! with the reason when it cannot run), then Checks, Reviews, Changes and Description as rows.

use crate::chrome::tokens::font;
use rune::{El, ScrollSpec, el, row, text};

use super::gh::{Gh, Item, Run};
use super::look::{counts, glyph, label, small_code, strong};
use super::view::{SWITCH_ROW, back, column_top, with, with_tx};
use super::{View, glyphs, states};
use crate::State;
use crate::chrome::controls::{CONTROL_H, RADIUS, button};
use crate::chrome::{icons, list, mono, ui};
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
    let on = i == v.pr_sel;
    let ink = list::status_ink(on, ink);
    let r = row()
        .key(format!("git-pr-{}", it.number))
        .w(w)
        .h(ITEM_H)
        .px(8.0)
        .gap(8.0)
        .radius(RADIUS)
        .label(format!("#{} {}", it.number, it.title))
        .on_press(move |s: &mut State| {
            with(s, id, |v| {
                v.select_pr(i);
                v.open_selected();
            })
        })
        .child(rune::col().pt(8.0).child(glyph(g, 13.0, ink)))
        .child(
            rune::col()
                .shrink()
                .grow(1.0)
                .gap(2.0)
                .child(
                    text(it.title.clone())
                        .font(ui(font::LABEL, 400.0))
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
                    list::ink(on, pal.faint),
                )),
        )
        .pt(6.0);
    list::row_state(r, on, ITEM_H)
}

/// The list column.
pub fn list(v: &View, id: PaneId, w: f32, h: f32) -> El {
    let pal = p();
    let col = rune::col()
        .key("git-prs")
        .w(w)
        .h(h)
        .clip_rounded(0.0)
        .children(column_top(v, id, w));
    if v.gh != Gh::Ready {
        return col;
    }
    let Some(lists) = &v.prs else {
        return col.child(
            label(crate::t!("git.pr.asking"), font::LABEL, pal.faint)
                .px(12.0)
                .pt(8.0),
        );
    };
    if lists.len() == 0 {
        return col.child(label(crate::t!("git.pr.none"), font::LABEL, pal.faint).px(12.0).pt(8.0));
    }
    let all = lists.all();
    let mut shown = std::collections::HashSet::new();
    // Each line of the list with its height, and where the selected one ends.
    let mut lines: Vec<(El, f32)> = Vec::new();
    let mut end = 0;
    for (title, group) in [
        (crate::t!("git.pr.group.this"), &lists.this),
        (crate::t!("git.pr.group.yours"), &lists.yours),
        (crate::t!("git.pr.group.review"), &lists.review),
    ] {
        let items: Vec<&Item> = group.iter().filter(|it| shown.insert(it.number)).collect();
        if items.is_empty() {
            continue;
        }
        lines.push((
            row()
                .h(GROUP_H)
                .px(6.0)
                .gap(6.0)
                .center_y()
                .child(strong(title, font::LABEL, pal.fg))
                .child(label(items.len().to_string(), font::CAPTION, pal.faint)),
            GROUP_H,
        ));
        for it in items {
            let i = all.iter().position(|a| a.number == it.number).unwrap_or(0);
            lines.push((item_row(v, id, it, i, w - 8.0), ITEM_H));
            if i == v.pr_sel {
                end = lines.len();
            }
        }
    }
    // In a pane too short for all of them, the first lines give way to the selected one.
    let mut tall: f32 = lines[..end].iter().map(|(_, h)| h).sum();
    let mut first = 0;
    while first + 1 < end && tall > h - SWITCH_ROW {
        tall -= lines[first].1;
        first += 1;
    }
    let mut room = h - SWITCH_ROW;
    col.child(
        rune::col().px(4.0).children(
            lines
                .into_iter()
                .skip(first)
                .take_while(|(_, line)| {
                    room -= line;
                    room >= 0.0
                })
                .map(|(line, _)| line),
        ),
    )
}

fn section(title: &str, aside: String) -> El {
    row()
        .pt(18.0)
        .pb(4.0)
        .gap(8.0)
        .center_y()
        .child(strong(title, font::LABEL, p().fg))
        .child(label(aside, font::CAPTION, p().faint))
}

/// The detail of the selected pull request.
pub fn detail(v: &View, id: PaneId, w: f32, h: f32) -> El {
    let pal = p();
    let single = v.single.get();
    if matches!(v.gh, Gh::Missing | Gh::SignedOut) {
        return states::no_gh(v, id, w, h);
    }
    let base = rune::col()
        .key("git-pr-detail")
        .w(w)
        .h(h)
        .clip_rounded(0.0)
        .px(if single { 14.0 } else { 24.0 })
        .pt(if single { 7.0 } else { 14.0 });
    // In one column the buttons and facts wrap, and what runs past the pane scrolls.
    let base = if single {
        base.pb(14.0).scroll(ScrollSpec::default()).scroll_edge_fade(12.0)
    } else {
        base
    };
    let titled = |title: El| match back(v, id) {
        Some(back) => row().w_full().gap(4.0).child(back).child(title.max_lines(3).shrink()),
        None => title,
    };
    let wraps = |r: El| if single { r.flex_wrap() } else { r };
    let Some(d) = v.detail.as_deref().filter(|d| Some(d.number) == v.selected_pr()) else {
        let what = match &v.prs {
            Some(l) if l.len() == 0 => "",
            _ => crate::t!("git.loading"),
        };
        return base.child(titled(label(what, font::LABEL, pal.faint)));
    };
    let now = v.now();
    let state = match d.state {
        Some(PrState::Open) => crate::t!("git.pr.state.open"),
        Some(PrState::Merged) => crate::t!("git.pr.state.merged"),
        _ => crate::t!("git.pr.state.closed"),
    };
    let meta = row()
        .gap(5.0)
        .center_y()
        .child(label(
            crate::t!("git.pr.meta", number = d.number, state = state),
            12.0,
            pal.dim,
        ))
        .child(small_code(d.head.clone(), pal.fg))
        .child(label(crate::t!("git.pr.into"), font::LABEL, pal.dim))
        .child(small_code(d.base.clone(), pal.fg))
        .child(label(
            crate::t!(
                "git.pr.opened",
                age = super::gh::age(now - d.created),
                author = d.author
            ),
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
            button(
                "git-pr-checkout",
                if here {
                    crate::t!("git.pr.checked-out")
                } else {
                    crate::t!("git.pr.check-out")
                },
            )
            .keycap("c")
            .disabled(here)
            .build()
            .on_press(move |s: &mut State| with(s, id, View::checkout_pr)),
        )
        .child(
            button("git-pr-open", crate::t!("git.pr.open-browser"))
                .icon(&glyphs::EXTERNAL_LINK)
                .keycap("o")
                .build()
                .on_press(move |s: &mut State, tx: &mut rune::Tx| with_tx(s, tx, id, View::open_pr)),
        )
        .child(
            button("git-pr-merge", crate::t!("git.confirm.merge-button"))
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
                .child(label(why, font::LABEL, pal.warn))
        }));
    let mut col = base
        .child(titled(strong(d.title.clone(), font::TITLE, pal.fg)))
        .child(wraps(meta.pt(4.0)))
        .child(wraps(actions));
    // Checks.
    let total = d.checks.len();
    col = col.child(section(
        crate::t!("git.pr.checks"),
        if total == 0 {
            crate::t!("git.pr.none-word").into()
        } else {
            crate::t!("git.pr.checks-passed", passed = d.passed(), total = total)
        },
    ));
    for c in &d.checks {
        let (g, ink, word) = match c.run {
            Run::Passed => (&icons::CIRCLE_CHECK, pal.dim, crate::t!("git.pr.run.passed")),
            Run::Failed => (&icons::CIRCLE_X, pal.ssh, crate::t!("git.pr.run.failed")),
            Run::Running => (&icons::CIRCLE_DASHED, pal.warn, crate::t!("git.pr.run.running")),
            Run::Skipped => (&icons::MINUS, pal.faint, crate::t!("git.pr.run.skipped")),
        };
        col = col.child(
            row()
                .h(DETAIL_ROW)
                .gap(8.0)
                .center_y()
                .child(glyph(g, 13.0, ink))
                .child(
                    text(c.name.clone())
                        .font(mono(font::LABEL, 400.0))
                        .color(color(pal.fg))
                        .max_lines(1)
                        .w(150.0),
                )
                .child(label(
                    word,
                    font::LABEL,
                    if c.run == Run::Passed { pal.dim } else { ink },
                ))
                .child(el().grow(1.0))
                .children(c.secs.map(|s| small_code(super::gh::duration(s), pal.faint))),
        );
    }
    // Reviews.
    let approved = d.reviews.iter().filter(|r| r.verdict == "Approved").count();
    col = col.child(section(
        crate::t!("git.pr.reviews"),
        if d.reviews.is_empty() {
            crate::t!("git.pr.none-yet").into()
        } else {
            crate::t!("git.pr.reviews-approved", approved = approved, total = d.reviews.len())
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
                        .font(mono(font::LABEL, 400.0))
                        .color(color(pal.fg))
                        .max_lines(1)
                        .w(150.0),
                )
                .child(label(verdict(&r.verdict), font::LABEL, pal.dim))
                .child(el().grow(1.0))
                .child(small_code(super::gh::age(now - r.at), pal.faint)),
        );
    }
    // Changes.
    col = col
        .child(section(
            crate::t!("git.pr.changes"),
            crate::tn!("git.pr.files", d.files),
        ))
        .child(
            row()
                .h(DETAIL_ROW)
                .gap(8.0)
                .center_y()
                .child(counts(d.added, d.removed).w(158.0))
                .child(label(crate::tn!("git.pr.commits", d.commits), font::LABEL, pal.dim)),
        );
    if !d.body.trim().is_empty() {
        col = col
            .child(section(crate::t!("git.commit.description"), String::new()))
            .child(
                text(d.body.trim().to_string())
                    .font(ui(font::LABEL, 400.0))
                    .color(color(pal.dim))
                    .max_lines(14)
                    .max_w(720.0),
            );
    }
    col
}

/// A review's verdict as shown; `verdict` is the English word `gh` reviews are read into.
fn verdict(verdict: &str) -> String {
    match verdict {
        "Approved" => crate::t!("git.pr.verdict.approved").into(),
        "Changes requested" => crate::t!("git.pr.verdict.changes").into(),
        "Commented" => crate::t!("git.pr.verdict.commented").into(),
        other => other.to_string(),
    }
}
