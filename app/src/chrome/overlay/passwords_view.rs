//! Settings → Passwords: a form that saves a password to the Keychain under a label (and an
//! optional host), and the saved labels with a button to forget each. A secret is typed into a
//! masked field and never shown again. Also the hint offered at a password prompt.

use crate::chrome::tokens::{font, radius};
use rune::{Align, El, Side, el, icon, row, secret_input, text};

use crate::State;
use crate::actions::Action;
use crate::chrome::controls::button;
use crate::chrome::controls::keycap;
use crate::chrome::form::{boxed, field, group, hint, label, row_button};
use crate::chrome::{ask, icons, ui};
use crate::intent::Intent;
use crate::panes::Pane;
use crate::passwords::Entry;
use crate::theme::{cell_h, cell_w, color, p};

pub fn section(s: &State) -> El {
    let d = &s.vault.draft;
    let secret = boxed(
        "password-secret",
        secret_input(&d.secret, ui(font::LABEL, 400.0))
            .key("password-secret-input")
            .grow(1.0)
            .color(color(p().fg))
            .placeholder(crate::t!("passwords.password"), color(p().faint))
            .label(crate::t!("passwords.password"))
            .on_secret_edit(|s: &mut State| &mut s.vault.draft.secret)
            .on_submit(ask(Intent::SavePassword)),
    );
    let inputs = row()
        .w_full()
        .gap(6.0)
        .child(
            field(
                "password-label",
                crate::t!("passwords.label"),
                &d.label,
                |s| &mut s.vault.draft.label,
                Intent::SavePassword,
            )
            .w(130.0),
        )
        .child(
            field(
                "password-host",
                crate::t!("passwords.host"),
                &d.host,
                |s| &mut s.vault.draft.host,
                Intent::SavePassword,
            )
            .w(130.0),
        )
        .child(secret.grow(1.0));
    let actions = row()
        .w_full()
        .gap(8.0)
        .center_y()
        .child(match &d.error {
            Some(why) => text(why.clone())
                .font(ui(font::CAPTION, 400.0))
                .color(color(p().warn))
                .grow(1.0)
                .shrink(),
            None => hint(crate::t!("passwords.keychain-hint")).grow(1.0).shrink(),
        })
        .child(
            button("password-save", crate::t!("passwords.save"))
                .primary()
                .build()
                .on_press(ask(Intent::SavePassword)),
        );
    let list = rune::col()
        .key("password-list")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(rune::ScrollSpec::default())
        .scroll_edge_fade(10.0)
        .children(s.vault.entries.iter().enumerate().map(|(i, e)| line(i, e)))
        .children(
            s.vault
                .entries
                .is_empty()
                .then(|| hint(crate::t!("passwords.empty")).pt(8.0)),
        );
    rune::col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(14.0)
        .child(group(
            crate::t!("passwords.add-title"),
            rune::col().w_full().gap(8.0).child(inputs).child(actions),
        ))
        .child(
            rune::col()
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .gap(4.0)
                .child(
                    row()
                        .w_full()
                        .child(label(crate::t!("passwords.saved")).grow(1.0))
                        .child(hint(crate::t!("passwords.saved-hint"))),
                )
                .child(list),
        )
}

/// A saved password's row: its label, its host, and a button to forget it. The secret is not
/// read to draw it.
fn line(i: usize, e: &Entry) -> El {
    let forget = e.label.clone();
    row()
        .key(format!("password-{i}"))
        .w_full()
        .h(32.0)
        .px(6.0)
        .gap(10.0)
        .center_y()
        .border_sides([1.0, 0.0, 0.0, 0.0], color(p().line))
        .child(
            icon(&icons::KEY_ROUND, 14.0)
                .color(color(p().faint))
                .icon_stroke_scale(0.875),
        )
        .child(
            text(e.label.clone())
                .font(ui(font::LABEL, 500.0))
                .color(color(p().fg))
                .max_lines(1),
        )
        .child(
            text(e.host.clone().unwrap_or_default())
                .font(ui(font::CAPTION, 400.0))
                .color(color(p().faint))
                .max_lines(1)
                .shrink(),
        )
        .child(el().grow(1.0))
        .child(text("••••••••").font(ui(font::CAPTION, 400.0)).color(color(p().faint)))
        .child(
            row_button(
                format!("password-{i}-remove"),
                crate::t!("passwords.forget"),
                &icons::TRASH,
            )
            .on_press(ask(Intent::ForgetPassword(forget))),
        )
}

/// A small note beside the cursor while the focused pane asks for a password and some are
/// saved: a press (or ⇧⌘K) lists them.
pub fn hint_view(origin: (f32, f32), cursor: (u16, u16)) -> El {
    let x = origin.0 + f32::from(cursor.0) * cell_w();
    let y = origin.1 + f32::from(cursor.1) * cell_h();
    row()
        .key("password-hint")
        .anchored_rect([x, y, 0.0, cell_h()], Side::Right, Align::Center, 10.0)
        .h(22.0)
        .px(8.0)
        .gap(6.0)
        .radius(radius::LG)
        .center_y()
        .fill(color(p().bar))
        .border(1.0, color(p().line))
        .hover(color(p().hover))
        .role("button")
        .label(crate::t!("passwords.paste-saved"))
        .on_press(crate::chrome::intent(Action::PastePassword))
        .child(icon(&icons::KEY_ROUND, 11.0).color(color(p().faint)))
        .child(
            text(crate::t!("passwords.paste-saved"))
                .font(ui(font::CAPTION, 400.0))
                .color(color(p().dim)),
        )
        .child(keycap("⇧⌘K"))
}

/// [`hint_view`] for the focused pane, when it is at a password prompt.
pub fn prompt_hint(s: &State, pane: &Pane, origin: (f32, f32)) -> Option<El> {
    crate::passwords::offer(s).then(|| hint_view(origin, pane.cursor))
}
