//! Settings → Hosts: a form that adds a host to Terminal's own hosts file (or edits one there),
//! and every host the connect picker (⇧⌘H) lists, with where it comes from. Only saved hosts
//! can be edited or removed; `~/.ssh/config` is read, never written.

use rune::{El, Icon, TextEdit, el, icon, row, text, text_input};

use crate::State;
use crate::chrome::settings_view::{group, hint};
use crate::chrome::{icons, mono, ui};
use crate::hosts::{Host, Kind};
use crate::theme::{color, p};

/// A one-line text field bound to `lens`; Return runs `submit`.
pub(super) fn field(
    key: &'static str,
    placeholder: &'static str,
    edit: &TextEdit,
    lens: fn(&mut State) -> &mut TextEdit,
    submit: fn(&mut State),
) -> El {
    boxed(
        key,
        text_input(edit, ui(12.5, 400.0))
            .key(format!("{key}-input"))
            .single_line()
            .grow(1.0)
            .color(color(p().fg))
            .placeholder(placeholder, color(p().faint))
            .label(placeholder)
            .on_edit(lens)
            .on_submit(move |s: &mut State, _: &mut rune::Tx| submit(s)),
    )
}

/// A field's frame.
pub(super) fn boxed(key: &'static str, input: El) -> El {
    row()
        .key(key)
        .h(30.0)
        .px(8.0)
        .radius(6.0)
        .center_y()
        .border(1.0, color(p().line))
        .focus_within_ring(1.0, 0.0, color(p().accent))
        .child(input)
}

/// A button with a word on it.
pub(super) fn button(key: &'static str, name: &'static str, primary: bool, press: fn(&mut State)) -> El {
    let b = el()
        .key(key)
        .h(30.0)
        .px(12.0)
        .radius(6.0)
        .center()
        .role("button")
        .label(name)
        .on_press(press)
        .child(text(name).font(ui(12.5, 500.0)).color(color(p().fg)));
    if primary {
        b.fill(color(p().hover)).border(1.0, color(p().accent))
    } else {
        b.border(1.0, color(p().line)).hover(color(p().hover))
    }
}

/// A small square button with an icon, for a row.
pub(super) fn row_button(key: String, name: &'static str, glyph: &'static Icon) -> El {
    el().key(key)
        .w(24.0)
        .h(24.0)
        .radius(5.0)
        .center()
        .hover(color(p().hover))
        .role("button")
        .label(name)
        .help(name)
        .child(icon(glyph, 12.5).color(color(p().faint)))
}

pub fn section(s: &State) -> El {
    let d = &s.hosts.draft;
    let save = |s: &mut State| {
        s.hosts.save_draft();
    };
    let inputs = row()
        .w_full()
        .gap(6.0)
        .child(field("host-name", "Name", &d.name, |s| &mut s.hosts.draft.name, save).w(96.0))
        .child(
            field(
                "host-address",
                "Address",
                &d.hostname,
                |s| &mut s.hosts.draft.hostname,
                save,
            )
            .grow(1.0),
        )
        .child(field("host-user", "User", &d.user, |s| &mut s.hosts.draft.user, save).w(80.0))
        .child(field("host-port", "Port", &d.port, |s| &mut s.hosts.draft.port, save).w(60.0));
    let editing = d.editing.is_some();
    let actions = row()
        .w_full()
        .gap(8.0)
        .center_y()
        .child(match &d.error {
            Some(why) => text(why.clone()).font(ui(11.5, 400.0)).color(color(p().warn)).grow(1.0),
            None => hint("Saved to ~/.config/lena/hosts. ~/.ssh/config is only read.").grow(1.0),
        })
        .children(editing.then(|| {
            button("host-cancel", "Cancel", false, |s| {
                s.hosts.draft = crate::hosts::Draft::default();
            })
        }))
        .child(button(
            "host-save",
            if editing { "Save" } else { "Add host" },
            true,
            save,
        ));
    let hosts = s.hosts.all();
    let list = rune::col()
        .key("host-list")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(rune::ScrollSpec::default())
        .scroll_edge_fade(10.0)
        .children(hosts.iter().enumerate().map(|(i, h)| line(i, h)))
        .children(
            hosts
                .is_empty()
                .then(|| hint("No hosts yet: add one above, or to ~/.ssh/config.").pt(8.0)),
        );
    rune::col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(14.0)
        .child(group(
            if editing { "Edit host" } else { "Add a host" },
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
                        .child(crate::chrome::settings_view::label("Hosts").grow(1.0))
                        .child(hint("⇧⌘H connects")),
                )
                .child(list),
        )
}

/// A host's row: where it comes from, its name and address, an online dot for a Tailscale
/// peer, and for a saved host the buttons to edit or remove it.
fn line(i: usize, h: &Host) -> El {
    let online = h.online.map(|on| {
        let dot = el().size(6.0, 6.0).radius(3.0);
        let (dot, word) = if on {
            (dot.fill(color(p().dim)), "online")
        } else {
            (dot.border(1.0, color(p().faint)), "offline")
        };
        row()
            .gap(5.0)
            .center_y()
            .child(dot)
            .child(text(word).font(ui(11.0, 400.0)).color(color(p().faint)))
    });
    let saved = h.kind == Kind::Saved;
    let (edit, remove) = (h.name.clone(), h.name.clone());
    row()
        .key(format!("host-{i}"))
        .w_full()
        .h(32.0)
        .px(6.0)
        .gap(10.0)
        .center_y()
        .border_sides([1.0, 0.0, 0.0, 0.0], color(p().line))
        .child(
            icon(icons::host(h.kind), 14.0)
                .color(color(p().faint))
                .icon_stroke_scale(0.875),
        )
        .child(
            text(h.name.clone())
                .font(ui(12.5, 500.0))
                .color(color(p().fg))
                .max_lines(1),
        )
        .child(
            text(h.detail())
                .font(mono(11.0, 400.0))
                .color(color(p().faint))
                .truncate_head()
                .shrink(),
        )
        .children(online)
        .child(el().grow(1.0))
        .child(text(h.kind.label()).font(ui(11.0, 400.0)).color(color(p().faint)))
        .children(saved.then(|| {
            row_button(format!("host-{i}-edit"), "Edit host", &icons::PENCIL)
                .on_press(move |s: &mut State| s.hosts.edit(&edit))
        }))
        .children(saved.then(|| {
            row_button(format!("host-{i}-remove"), "Remove host", &icons::TRASH)
                .on_press(move |s: &mut State| s.hosts.remove(&remove))
        }))
}
