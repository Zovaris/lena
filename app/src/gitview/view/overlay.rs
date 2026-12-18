//! What floats over the view: the toast, the confirmation card and the keys card.

use rune::{El, el, row, text};

use crate::State;
use crate::chrome::controls::{button, keycap};
use crate::chrome::{icons, ui};
use crate::gitview::View;
use crate::gitview::look::{glyph, label};
use crate::panes::PaneId;
use crate::theme::{color, p};

use super::*;

pub(super) fn toast(message: &str, ok: bool, w: f32, h: f32) -> El {
    let (g, ink) = if ok {
        (&icons::CIRCLE_CHECK, p().dim)
    } else {
        (&icons::CIRCLE_X, p().warn)
    };
    let card_w = (w - 24.0).clamp(0.0, 420.0);
    row()
        .key("git-toast")
        .absolute(w - card_w - 12.0, h - KEYS - 44.0)
        .w(card_w)
        .h(32.0)
        .px(10.0)
        .gap(8.0)
        .radius(8.0)
        .center_y()
        .fill(color(p().bar))
        .border(1.0, color(p().line))
        .role("status")
        .child(glyph(g, 14.0, ink))
        .child(label(message.to_string(), 12.0, p().fg).shrink())
}

/// A card over the middle of the pane.
pub(super) fn card(key: &'static str, w: f32, h: f32, card_w: f32, card_h: f32) -> El {
    let card_w = card_w.min(w - 16.0).max(0.0);
    rune::col()
        .key(key)
        .absolute(((w - card_w) / 2.0).max(0.0), ((h - card_h) / 2.5).max(0.0))
        .w(card_w)
        .padding(14.0)
        .gap(10.0)
        .radius(10.0)
        .fill(color(p().bg))
        .border(1.0, color(p().line2))
}

pub(super) fn confirm(question: &str, id: PaneId, w: f32, h: f32) -> El {
    let answer = |yes: bool| {
        move |s: &mut State| {
            with(s, id, |v| {
                if let Some(c) = v.confirm.take()
                    && yes
                {
                    v.confirmed(c.what);
                }
            })
        }
    };
    let merge = question.starts_with("Merge");
    card("git-confirm", w, h, 360.0, 110.0)
        .role("alertdialog")
        .label(question.to_string())
        .child(text(question.to_string()).font(ui(13.0, 500.0)).color(color(p().fg)))
        .child(label(
            if merge {
                "Merges on GitHub with a merge commit."
            } else {
                "This cannot be undone."
            },
            11.5,
            p().faint,
        ))
        .child(
            row()
                .w_full()
                .gap(8.0)
                .center_y()
                .child(el().grow(1.0))
                .child(
                    button("git-confirm-cancel", "Cancel")
                        .keycap("esc")
                        .build()
                        .on_press(answer(false)),
                )
                .child(
                    button("git-confirm-yes", if merge { "Merge" } else { "Discard" })
                        .primary()
                        .keycap("y")
                        .build()
                        .on_press(answer(true)),
                ),
        )
}

/// Every key of the view.
pub const KEYS_ALL: &[(&str, &str)] = &[
    ("1 2 3", "Changes, History, Pull requests"),
    ("L", "List or stream layout"),
    ("j k ↑ ↓", "Move"),
    ("⇥", "Switch between files and diff"),
    ("↩ l", "Open the diff; in the stream, fold"),
    ("space", "Stage or unstage the file, hunk or line"),
    ("v", "Select a range of lines"),
    ("] [", "Next or previous hunk"),
    ("a", "Stage or unstage everything"),
    ("x d", "Discard, after asking"),
    ("c", "Write the commit message"),
    ("⌘↵", "Commit"),
    ("A", "Amend the last commit"),
    ("P p", "Push, pull"),
    ("s", "Side by side, when wide"),
    ("r", "Refresh, or check again"),
];

pub(super) fn help(_v: &View, id: PaneId, w: f32, h: f32) -> El {
    let mut c = card("git-help", w, h, 400.0, 400.0)
        .role("dialog")
        .label("Git view keys")
        .on_press(move |s: &mut State| with(s, id, |v| v.help = false))
        .child(text("Keys").font(ui(13.0, 600.0)).color(color(p().fg)));
    for (k, what) in KEYS_ALL {
        c = c.child(
            row()
                .w_full()
                .h(20.0)
                .gap(10.0)
                .center_y()
                .child(row().w(80.0).child(keycap(*k)))
                .child(label(*what, 12.0, p().dim)),
        );
    }
    c
}
