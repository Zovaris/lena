//! Settings → Passwords: a form that saves a password to the Keychain under a label (and an
//! optional host), and the saved labels with a button to forget each. A secret is typed into a
//! masked field and never shown again. Also the hint offered at a password prompt.

use rune::{Align, El, Side, el, icon, row, secret_input, text};

use crate::State;
use crate::actions::Action;
use crate::chrome::hosts_view::{boxed, button, field, row_button};
use crate::chrome::settings_view::{group, hint, label};
use crate::chrome::{icons, keycap, ui};
use crate::panes::Pane;
use crate::passwords::Entry;
use crate::theme::{cell_h, cell_w, color, p};

pub fn section(s: &State) -> El {
    let d = &s.vault.draft;
    let save = |s: &mut State| {
        s.vault.save_draft();
    };
    let secret = boxed(
        "password-secret",
        secret_input(&d.secret, ui(12.5, 400.0))
            .key("password-secret-input")
            .grow(1.0)
            .color(color(p().fg))
            .placeholder("Password", color(p().faint))
            .label("Password")
            .on_secret_edit(|s: &mut State| &mut s.vault.draft.secret)
            .on_submit(move |s: &mut State, _: &mut rune::Tx| save(s)),
    );
    let inputs = row()
        .w_full()
        .gap(6.0)
        .child(field("password-label", "Label", &d.label, |s| &mut s.vault.draft.label, save).w(130.0))
        .child(
            field(
                "password-host",
                "Host (optional)",
                &d.host,
                |s| &mut s.vault.draft.host,
                save,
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
                .font(ui(11.5, 400.0))
                .color(color(p().warn))
                .grow(1.0)
                .shrink(),
            None => hint("The secret goes to the macOS Keychain; only the label is kept here.")
                .grow(1.0)
                .shrink(),
        })
        .child(button("password-save", "Save password", true, save));
    let list = rune::col()
        .key("password-list")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(rune::ScrollSpec::default())
        .scroll_edge_fade(10.0)
        .children(s.vault.entries.iter().enumerate().map(|(i, e)| line(i, e)))
        .children(s.vault.entries.is_empty().then(|| hint("No passwords yet.").pt(8.0)));
    rune::col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(14.0)
        .child(group(
            "Add a password",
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
                        .child(label("Saved").grow(1.0))
                        .child(hint("⇧⌘K pastes one; a password prompt offers it")),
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
                .font(ui(12.5, 500.0))
                .color(color(p().fg))
                .max_lines(1),
        )
        .child(
            text(e.host.clone().unwrap_or_default())
                .font(ui(11.5, 400.0))
                .color(color(p().faint))
                .max_lines(1)
                .shrink(),
        )
        .child(el().grow(1.0))
        .child(text("••••••••").font(ui(11.0, 400.0)).color(color(p().faint)))
        .child(
            row_button(format!("password-{i}-remove"), "Forget password", &icons::TRASH).on_press(
                move |s: &mut State| {
                    if let Err(e) = s.vault.remove(&forget) {
                        eprintln!("lena: cannot remove the password \"{forget}\" from the Keychain: {e}");
                    }
                },
            ),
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
        .radius(11.0)
        .center_y()
        .fill(color(p().bar))
        .border(1.0, color(p().line))
        .hover(color(p().hover))
        .role("button")
        .label("Paste a saved password")
        .on_press(|s: &mut State| {
            s.run(Action::PastePassword);
        })
        .child(icon(&icons::KEY_ROUND, 11.0).color(color(p().faint)))
        .child(
            text("Paste a saved password")
                .font(ui(11.5, 400.0))
                .color(color(p().dim)),
        )
        .child(keycap("⇧⌘K"))
}

/// [`hint_view`] for the focused pane, when it is at a password prompt.
pub fn prompt_hint(s: &State, pane: &Pane, origin: (f32, f32)) -> Option<El> {
    crate::passwords::offer(s).then(|| hint_view(origin, pane.cursor))
}
