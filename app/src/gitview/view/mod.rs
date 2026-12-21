//! Drawing the git view. Its header lives in the pane's caption ([`caption`]): the branch, how
//! far it is from its upstream, the upstream, the pull request with its checks, and the layout
//! button. Under it, Changes in its list layout is a file column (the view switch, the staged
//! and changed files, the commit box with Pull and Push) beside the selected file's diff,
//! unified or side by side when the diff is at least 1000 points wide; in its stream layout
//! the files run in one scroll over a pinned commit row. A 28-point key row closes every view.
//! Only the rows in sight are built, so a long diff costs no more per frame than a short one.

mod caption;
mod commit;
mod diff;
mod files;
mod history;
mod overlay;

use crate::chrome::icons;
use crate::chrome::tokens::{font, radius};
pub use caption::caption;
use commit::*;
use diff::*;
use files::*;
pub use history::commit_row;
use history::*;
use overlay::*;

use rune::{El, Tx, el, row, text};

use super::look::{glyph, small_code};
use super::{Commit, Confirmed, Gh, Layout, Mode, View, prs, states, stream};
use crate::State;
use crate::chrome::controls::{CONTROL_H, Segment, button, field, hint, segmented};
use crate::chrome::ui;
use crate::panes::{PaneId, Rect};
use crate::theme::{Rgb, color, p};

/// The key row's height.
pub const KEYS: f32 = crate::chrome::panel::FOOTER_H;
/// The row holding the view switch at the top of the column.
pub const SWITCH_ROW: f32 = 42.0;
const TITLE_ROW: f32 = 28.0;
const FILE_ROW: f32 = 28.0;
const DIFF_HEAD: f32 = 36.0;
/// The file column, and its width in a narrow pane.
pub const COLUMN: f32 = 276.0;
pub const COLUMN_NARROW: f32 = 224.0;
/// Below this pane width the column narrows and the diff drops its folders and mode control.
pub const NARROW: f32 = 760.0;
/// Below this pane width the list and what it opens take turns in one column.
pub const SINGLE: f32 = 480.0;
/// Narrowest diff that goes side by side: two columns of about 58 characters and numbers.
pub const SPLIT_MIN: f32 = 1000.0;
/// The commit box's message field, and the stream's pinned commit row.
const MESSAGE_H: f32 = 76.0;
const COMMIT_ROW: f32 = 46.0;

/// Runs `f` on the git view in pane `id` of the active tab, focusing that pane.
pub fn with(s: &mut State, id: PaneId, f: impl FnOnce(&mut View)) {
    let tab = &mut s.tabs[s.active];
    tab.layout.focus = id;
    if let Some(v) = tab.pane_mut(id).and_then(|p| p.git.as_deref_mut()) {
        f(v);
    }
}

/// [`with`], then hands what the view asked for (a pane to open, text to copy) to the app.
pub fn with_tx(s: &mut State, tx: &mut Tx, id: PaneId, f: impl FnOnce(&mut View)) {
    with(s, id, f);
    super::serve(s, tx);
}

/// The width of the file column in a pane `w` wide.
pub fn column_w(w: f32) -> f32 {
    if w < NARROW { COLUMN_NARROW } else { COLUMN }.min(w * 0.5)
}

/// The view of pane `id` at `rect` in the body, dimmed with `dim` while another pane has focus.
pub fn view(v: &View, id: PaneId, rect: Rect, dim: Option<Rgb>) -> El {
    let [x, y, w, h] = rect;
    let body_h = (h - KEYS).max(0.0);
    v.single.set(w < SINGLE);
    let body = match states::page(v, id, w, body_h) {
        Some(page) => page,
        None => match v.mode {
            Mode::Changes if v.loaded && v.status.files.is_empty() => {
                two(v, id, w, body_h, states::clean, states::last_commit)
            }
            Mode::Changes if v.layout == Layout::Stream => stream_layout(v, id, w, body_h),
            Mode::Changes => two(v, id, w, body_h, files_column, diff),
            Mode::History => two(v, id, w, body_h, history_column, states::last_commit),
            // With no list to show, the page that says why takes its place.
            Mode::Prs if v.single.get() && matches!(v.gh, Gh::Missing | Gh::SignedOut) => rune::col()
                .key(format!("git-body-{id}"))
                .children(column_top(v, id, w))
                .child(states::no_gh(v, id, w, (body_h - SWITCH_ROW).max(0.0))),
            Mode::Prs => two(v, id, w, body_h, prs::list, prs::detail),
        },
    };
    let mut root = rune::col()
        .key(format!("pane-{id}"))
        .absolute(x, y)
        .size(w, h)
        .clip_rounded(0.0)
        // A press anywhere on the view focuses it, so ⌘W and the other pane shortcuts reach it.
        .on_press(move |s: &mut State| s.tabs[s.active].layout.focus = id)
        .child(body)
        .child(key_row(v, id, w));
    root = root.children(v.toast.as_ref().map(|t| toast(&t.text, t.ok, w, h)));
    // The confirmation and keys cards dim the view behind them, as the window's overlays do.
    root = root.children((v.confirm.is_some() || v.help).then(|| scrim(id)));
    root = root.children(
        v.confirm
            .as_ref()
            .map(|c| confirm(&c.question, matches!(c.what, Confirmed::Pr(_)), id, w, h)),
    );
    root = root.children(v.help.then(|| help(v, id, w, h)));
    if let Some(surface) = dim {
        root = root.child(
            el().key(format!("dim-{id}"))
                .absolute(0.0, 0.0)
                .size(w, h)
                .fill(color(surface).alpha(0.4)),
        );
    }
    root
}

type Part = fn(&View, PaneId, f32, f32) -> El;

/// The column on the left and a panel on the right, a hairline between them; in a narrow pane,
/// one of the two.
fn two(v: &View, id: PaneId, w: f32, h: f32, left: Part, right: Part) -> El {
    if v.single.get() {
        let clean = v.mode == Mode::Changes && v.status.files.is_empty();
        let part = if v.shows_selected() && !clean { right } else { left };
        return row().key(format!("git-body-{id}")).w(w).h(h).child(part(v, id, w, h));
    }
    let cw = column_w(w);
    let rw = (w - cw - 1.0).max(0.0);
    row()
        .key(format!("git-body-{id}"))
        .w(w)
        .h(h)
        .child(left(v, id, cw, h))
        .child(el().w(1.0).h(h).fill(color(p().line)))
        .child(right(v, id, rw, h))
}

/// The button that goes back to the list, at the start of what it opened in one column.
pub fn back(v: &View, id: PaneId) -> Option<El> {
    v.single.get().then(|| {
        el().key(format!("git-back-{id}"))
            .size(22.0, 22.0)
            .ml(-6.0)
            .center()
            .radius(radius::SM)
            .hover(color(p().raised))
            .role("button")
            .label(crate::t!("git.back"))
            .help(crate::t!("git.back"))
            .on_press(move |s: &mut State| {
                with(s, id, |v| {
                    v.back();
                })
            })
            .child(glyph(&icons::CHEVRON_LEFT, 14.0, p().dim))
    })
}

/// The view switch: Changes, History, Pull requests, with their counts. `short` names the last
/// one "PRs", for a column too narrow for the whole word.
pub fn switch(v: &View, id: PaneId, short: bool) -> El {
    let seg = |key: &str, label: &str, count: Option<usize>, mode: super::Mode| Segment {
        key: key.into(),
        label: label.into(),
        count,
        on: v.mode == mode,
        disabled: false,
        press: Box::new(move |s: &mut State| with(s, id, |v| v.set_mode(mode))),
    };
    let changes = v.loaded.then_some(v.status.files.len());
    let prs = v.prs.as_ref().map(|l| l.len()).filter(|_| v.gh == super::Gh::Ready);
    segmented(
        "git-switch",
        vec![
            seg(
                "git-switch-changes",
                crate::t!("git.switch.changes"),
                changes,
                Mode::Changes,
            ),
            seg(
                "git-switch-history",
                crate::t!("git.switch.history"),
                None,
                Mode::History,
            ),
            seg(
                "git-switch-prs",
                if short {
                    crate::t!("git.switch.prs-short")
                } else {
                    crate::t!("git.switch.prs")
                },
                prs,
                Mode::Prs,
            ),
        ],
    )
}

/// The column's top: the view switch in the list layout. Below a full-width column the switch
/// shortens, and the row clips it, so it never runs over the panel beside the column.
pub fn column_top(v: &View, id: PaneId, w: f32) -> Option<El> {
    (v.layout == Layout::List).then(|| {
        row()
            .key("git-switch-row")
            .w(w)
            .h(SWITCH_ROW)
            .px(8.0)
            .center_y()
            .clip_rounded(0.0)
            .child(switch(v, id, w < COLUMN))
    })
}

/// The stream layout: the files in one scroll, the commit row pinned under them.
fn stream_layout(v: &View, id: PaneId, w: f32, h: f32) -> El {
    if v.single.get() {
        let size = CommitBox::fit(v, w, h).short();
        return rune::col()
            .key(format!("git-body-{id}"))
            .w(w)
            .h(h)
            .child(stream::view(v, id, w, (h - size.height()).max(0.0)))
            .child(commit_box(v, id, w, size).border_sides([1.0, 0.0, 0.0, 0.0], color(p().line)));
    }
    let list_h = (h - COMMIT_ROW).max(0.0);
    let editing = v.commit.is_some();
    let c: &Commit = v.commit.as_ref().unwrap_or(&v.draft);
    let message = c.message();
    let (hint_text, hint_ink) = subject_hint(message);
    let body = if editing && !message.is_empty() {
        message_lines(&c.edit, w - 420.0, 1)
    } else {
        let caret = editing.then(|| el().key("git-commit-caret").size(1.0, 15.0).fill(color(p().fg)));
        row().children(caret).child(
            text(if message.is_empty() {
                crate::t!("git.commit.message").to_string()
            } else {
                message.lines().next().unwrap_or("").to_string()
            })
            .font(ui(font::LABEL, 400.0))
            .color(color(if message.is_empty() { p().faint } else { p().fg }))
            .max_lines(1),
        )
    };
    let input = field("git-commit-field", editing)
        .h(CONTROL_H + 4.0)
        .gap(8.0)
        .center_y()
        .grow(1.0)
        .label(crate::t!("git.commit.message"))
        .on_press(move |s: &mut State| with(s, id, View::open_commit))
        .child(body.shrink().grow(1.0))
        .children((!message.is_empty()).then(|| small_code(hint_text, hint_ink).key("git-commit-length")));
    let (what, ok) = commit_label(v, true);
    let commit = button("git-commit-button", what)
        .primary()
        .keycap("⌘↵")
        .disabled(!ok)
        .build()
        .on_press(move |s: &mut State| with(s, id, View::send_commit));
    let (pull, push) = pull_push(v, id, true, true);
    rune::col()
        .key(format!("git-body-{id}"))
        .w(w)
        .h(h)
        .child(stream::view(v, id, w, list_h))
        .child(
            row()
                .key("git-commit")
                .w(w)
                .h(COMMIT_ROW)
                .px(12.0)
                .gap(8.0)
                .center_y()
                .border_sides([1.0, 0.0, 0.0, 0.0], color(p().line))
                .child(input)
                .child(commit)
                .child(pull)
                .child(push),
        )
}

/// The key row: the keys of what has focus, the view switch first in the stream layout, and
/// "all keys" at the end.
fn key_row(v: &View, id: PaneId, w: f32) -> El {
    let switch = (v.layout == Layout::Stream && states::page(v, id, w, 0.0).is_none())
        .then(|| switch(v, id, v.single.get()).h(CONTROL_H - 4.0));
    let keys = switch
        .into_iter()
        .chain(states::keys(v).into_iter().map(|(k, what)| hint(k, what)));
    crate::chrome::panel::footer("git-keys", keys, Some(hint("?", crate::t!("git.key.all-keys")))).w(w)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_subject_hint_counts_against_50_then_72() {
        assert_eq!(subject_hint("fix: a bug\n\nlong body").0, "10/50");
        assert_eq!(subject_hint(&"x".repeat(60)).0, "60/72");
        assert_eq!(subject_hint(&"x".repeat(80)), ("80/72".to_string(), p().warn));
    }

    #[test]
    fn the_column_narrows_in_a_narrow_pane() {
        assert_eq!(column_w(1100.0), COLUMN);
        assert_eq!(column_w(700.0), COLUMN_NARROW);
    }
}
