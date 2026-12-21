//! The commit box: the message field, amend, and Pull and Push.

use crate::chrome::tokens::font;
use rune::{El, TextEdit, el, row, text};

use crate::State;
use crate::chrome::controls::{CONTROL_H, button, field};
use crate::chrome::{icons, ui};
use crate::gitview::git::Section;
use crate::gitview::look::small_code;
use crate::gitview::{Commit, SUBJECT_HARD, SUBJECT_SOFT, View};
use crate::panes::PaneId;
use crate::theme::{Rgb, color, p};

use super::*;

/// How tall the commit box is: its field, the commit button, Pull and Push, and padding.
pub(super) fn commit_box_h() -> f32 {
    8.0 + MESSAGE_H + 8.0 + CONTROL_H + 8.0 + CONTROL_H + 10.0
}

/// The count on the first line against the length it should keep to.
pub(super) fn subject_hint(message: &str) -> (String, Rgb) {
    let n = message.lines().next().unwrap_or("").chars().count();
    let limit = if n <= SUBJECT_SOFT { SUBJECT_SOFT } else { SUBJECT_HARD };
    let ink = if n > SUBJECT_HARD { p().warn } else { p().faint };
    (format!("{n}/{limit}"), ink)
}

/// What the commit button says and whether it can commit.
pub(super) fn commit_label(v: &View, short: bool) -> (String, bool) {
    let amend = v.commit.as_ref().is_some_and(|c| c.amend);
    let n = v.status.count(Section::Staged);
    if amend {
        return (crate::t!("git.commit.amend").into(), true);
    }
    let text = match (n, short) {
        (0, _) => crate::t!("git.commit.nothing-staged").to_string(),
        (n, true) => crate::tn!("git.commit.files", n),
        (n, false) => crate::tn!("git.commit.staged-files", n),
    };
    (text, n > 0)
}

/// Pull and Push, with how many commits each moves and their keys.
pub(super) fn pull_push(v: &View, id: PaneId, compact: bool) -> (El, El) {
    let st = &v.status;
    let busy = v.busy;
    let count = |n: u32| if n > 0 { format!(" {n}") } else { String::new() };
    let (pull, push) = if compact {
        (count(st.behind).trim().to_string(), count(st.ahead).trim().to_string())
    } else {
        (
            if st.behind > 0 {
                crate::t!("git.pull-n", count = st.behind)
            } else {
                crate::t!("git.pull").into()
            },
            if st.ahead > 0 {
                crate::t!("git.push-n", count = st.ahead)
            } else {
                crate::t!("git.push").into()
            },
        )
    };
    let mut pull = button(
        "git-pull",
        if busy == Some("Pulling") {
            super::busy_word("Pulling")
        } else {
            pull
        },
    )
    .icon(&icons::ARROW_DOWN)
    .keycap("p")
    .disabled(busy.is_some());
    let mut push = button(
        "git-push",
        if busy == Some("Pushing") {
            super::busy_word("Pushing")
        } else {
            push
        },
    )
    .icon(&icons::ARROW_UP)
    .keycap("P")
    .disabled(busy.is_some());
    if !compact {
        (pull, push) = (pull.grow(), push.grow());
    }
    (
        pull.build().on_press(move |s: &mut State| with(s, id, View::pull)),
        push.build().on_press(move |s: &mut State| with(s, id, View::push)),
    )
}

/// The commit box under the file list: the message (summary with its count, then the
/// description), the commit button, then Pull and Push.
pub(super) fn commit_box(v: &View, id: PaneId, w: f32) -> El {
    let editing = v.commit.is_some();
    let c: &Commit = v.commit.as_ref().unwrap_or(&v.draft);
    let inner = w - 16.0;
    let message = c.message();
    let (hint_text, hint_ink) = subject_hint(message);
    let summary: El = if editing && !message.is_empty() {
        message_lines(&c.edit, inner - 60.0, 4)
    } else {
        let first = message.lines().next().unwrap_or("");
        let rest = message.split_once('\n').map_or("", |(_, r)| r.trim());
        let caret = editing.then(|| el().key("git-commit-caret").size(1.0, 15.0).fill(color(p().fg)));
        rune::col()
            .gap(3.0)
            .child(
                row().children(caret).child(
                    text(if first.is_empty() {
                        if c.amend {
                            crate::t!("git.commit.keep-message")
                        } else {
                            crate::t!("git.commit.summary")
                        }
                        .to_string()
                    } else {
                        first.to_string()
                    })
                    .font(ui(font::LABEL, 400.0))
                    .color(color(if first.is_empty() { p().faint } else { p().fg }))
                    .max_lines(2),
                ),
            )
            .child(
                text(if rest.is_empty() {
                    crate::t!("git.commit.description").to_string()
                } else {
                    rest.to_string()
                })
                .font(ui(font::LABEL, 400.0))
                .color(color(if rest.is_empty() { p().faint } else { p().dim }))
                .max_lines(2),
            )
    };
    let message_field = field("git-commit-field", editing)
        .w(inner)
        .h(MESSAGE_H)
        .py(8.0)
        .gap(8.0)
        .label(crate::t!("git.commit.message"))
        .on_press(move |s: &mut State| with(s, id, View::open_commit))
        .child(summary.shrink().grow(1.0).h_full())
        .children((!message.is_empty()).then(|| {
            small_code(hint_text, hint_ink)
                .key("git-commit-length")
                .help(crate::t!("git.commit.length-help"))
        }));
    let (what, ok) = commit_label(v, false);
    let commit = button("git-commit-button", what)
        .primary()
        .keycap("⌘↵")
        .disabled(!ok)
        .grow()
        .build()
        .on_press(move |s: &mut State| with(s, id, View::send_commit));
    let (pull, push) = pull_push(v, id, false);
    rune::col()
        .key("git-commit")
        .w(w)
        .px(8.0)
        .pt(8.0)
        .pb(10.0)
        .gap(8.0)
        .child(message_field)
        .child(row().w(inner).child(commit))
        .child(row().w(inner).gap(8.0).child(pull).child(push))
}

/// Lines of the message a box shows at once, the caret's among them.
pub(super) const MESSAGE_CHAR_W: f32 = 6.6;

/// The lines of `edit` in sight (at most `most`), each as its text with the selection marked
/// and the caret drawn where it is. A line too long for `w` keeps its end before the caret in
/// sight.
pub(super) fn message_lines(edit: &TextEdit, w: f32, most: usize) -> El {
    let text = edit.text.as_str();
    let (a, b) = edit.range();
    let caret = edit.focus.min(text.len());
    let mut starts = vec![0];
    starts.extend(text.match_indices('\n').map(|(i, _)| i + 1));
    let caret_line = starts.iter().rposition(|&s| s <= caret).unwrap_or(0);
    let first = caret_line
        .saturating_sub(most - 1)
        .min(starts.len().saturating_sub(most));
    let fit = ((w / MESSAGE_CHAR_W) as usize).max(8);
    let piece = |s: &str, ink: Rgb| text_el(s, ink);
    let mut col = rune::col().w_full().gap(1.0);
    for (n, &start) in starts.iter().enumerate().skip(first).take(most) {
        let end = starts.get(n + 1).map_or(text.len(), |&next| next - 1);
        let clip = |i: usize| i.clamp(start, end);
        let (sa, sb) = (clip(a), clip(b));
        let mut from = start;
        if n == caret_line {
            let before = text[start..caret].chars().count();
            if before > fit {
                from = text[start..caret]
                    .char_indices()
                    .nth(before - fit)
                    .map_or(caret, |(i, _)| start + i);
            }
        }
        let ink = if n == 0 { p().fg } else { p().dim };
        let mut line = row()
            .key(format!("git-commit-line-{n}"))
            .w_full()
            .h(16.0)
            .center_y()
            .clip_rounded(0.0);
        if from > start {
            line = line.child(piece("…", p().faint));
        }
        let cursor = || {
            el().key("git-commit-caret")
                .size(1.0, 15.0)
                .fill(color(p().fg))
                .ime_cursor()
        };
        let sel_from = sa.max(from);
        line = line.child(piece(&text[from..sel_from.max(from)], ink));
        if n == caret_line && caret == sel_from {
            line = line.child(cursor());
        }
        if sb > sel_from {
            line = line.child(el().fill(color(p().selection)).child(piece(&text[sel_from..sb], ink)));
        }
        if n == caret_line && caret == sb && sb != sel_from {
            line = line.child(cursor());
        }
        line = line.child(piece(&text[sb.max(from)..end], ink));
        col = col.child(line);
    }
    col
}

pub(super) fn text_el(s: &str, ink: Rgb) -> El {
    text(s.to_string())
        .font(ui(font::LABEL, 400.0))
        .color(color(ink))
        .max_lines(1)
}

/// What the view says while the worker pulls or pushes; `busy` is the worker's `Pulling` or
/// `Pushing`.
pub(super) fn busy_word(busy: &str) -> String {
    match busy {
        "Pushing" => crate::t!("git.busy.pushing").into(),
        _ => crate::t!("git.busy.pulling").into(),
    }
}
