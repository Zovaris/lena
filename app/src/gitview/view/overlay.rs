//! What floats over the view: the toast, the confirmation card and the keys card.

use crate::chrome::tokens::{font, radius};
use rune::{El, ScrollSpec, el, row, text};

use crate::State;
use crate::chrome::controls::{button, keycap};
use crate::chrome::layer::motion;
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
        .radius(radius::MD)
        .center_y()
        .fill(color(p().bar))
        .border(1.0, color(p().line))
        .role("status")
        // The view lands its changes at once; its toast slides in and fades as the window's do.
        .animated_changes()
        .transition(rune::Transition::offset(0.0, 4.0))
        .transition_motion(motion::ENTER, motion::EXIT)
        .child(glyph(g, 14.0, ink))
        .child(label(message.to_string(), font::LABEL, p().fg).shrink())
}

/// The scrim under a card: the window's overlay dim over the whole pane. A press on it closes
/// the card (a confirmation answers no), so the view behind takes no clicks while it shows.
pub(super) fn scrim(id: PaneId) -> El {
    crate::chrome::layer::scrim("git-scrim")
        .animated_changes()
        .on_press(move |s: &mut State| {
            with(s, id, |v| {
                v.confirm = None;
                v.help = false;
            })
        })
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
        .radius(radius::LG)
        .fill(color(p().bg))
        .border(1.0, color(p().line2))
        // Opened with a click it rises from 98% over its fading scrim, as the window's overlays
        // do; from a key it shows at once.
        .animated_changes()
        .transition(rune::Transition::scale(0.98))
        .transition_motion(motion::ENTER, motion::EXIT)
}

pub(super) fn confirm(question: &str, merge: bool, id: PaneId, w: f32, h: f32) -> El {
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
    card("git-confirm", w, h, 360.0, 110.0)
        .role("alertdialog")
        .label(question.to_string())
        .child(
            text(question.to_string())
                .font(ui(font::BODY, 500.0))
                .color(color(p().fg)),
        )
        .child(label(
            if merge {
                crate::t!("git.confirm.merge-note")
            } else {
                crate::t!("git.confirm.undo-note")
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
                    button("git-confirm-cancel", crate::t!("git.confirm.cancel"))
                        .keycap("esc")
                        .build()
                        .on_press(answer(false)),
                )
                .child(
                    button(
                        "git-confirm-yes",
                        if merge {
                            crate::t!("git.confirm.merge-button")
                        } else {
                            crate::t!("git.confirm.discard-button")
                        },
                    )
                    .primary()
                    .keycap("y")
                    .build()
                    .on_press(answer(true)),
                ),
        )
}

/// Every key of the view.
pub fn keys_all() -> [(&'static str, &'static str); 16] {
    [
        ("1 2 3", crate::t!("git.help.modes")),
        ("L", crate::t!("git.help.layout")),
        ("j k ↑ ↓", crate::t!("git.help.move")),
        ("⇥", crate::t!("git.help.switch")),
        ("↩ l", crate::t!("git.help.open")),
        ("space", crate::t!("git.help.stage")),
        ("v", crate::t!("git.help.select")),
        ("] [", crate::t!("git.help.hunks")),
        ("a", crate::t!("git.help.stage-all")),
        ("x d", crate::t!("git.help.discard")),
        ("c", crate::t!("git.help.write")),
        ("⌘↵", crate::t!("git.help.commit")),
        ("A", crate::t!("git.help.amend")),
        ("P p", crate::t!("git.help.push-pull")),
        ("s", crate::t!("git.help.split")),
        ("r", crate::t!("git.help.refresh")),
    ]
}

/// About how tall the keys card is: its title, a row for each key and its padding.
const HELP_H: f32 = 28.0 + 20.0 + 30.0 * 16.0;

pub(super) fn help(_v: &View, id: PaneId, w: f32, h: f32) -> El {
    let mut c = card("git-help", w, h, 400.0, 400.0)
        .role("dialog")
        .label(crate::t!("git.help.label"))
        .on_press(move |s: &mut State| with(s, id, |v| v.help = false))
        .child(
            text(crate::t!("git.help.title"))
                .font(ui(font::BODY, 600.0))
                .color(color(p().fg)),
        );
    for (k, what) in keys_all() {
        c = c.child(
            row()
                .w_full()
                .h(20.0)
                .gap(10.0)
                .center_y()
                .child(row().w(80.0).child(keycap(k)))
                .child(label(what, font::LABEL, p().dim)),
        );
    }
    if HELP_H > h - 16.0 {
        // Too tall for the pane: it fills it and scrolls.
        c = c
            .absolute((w - 400.0_f32.min(w - 16.0)) / 2.0, 8.0)
            .h((h - 16.0).max(0.0))
            .scroll(ScrollSpec::default())
            .scroll_edge_fade(12.0);
    }
    c
}
