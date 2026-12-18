//! Settings → Hosts: a form that adds a host to Terminal's own hosts file (or edits one there),
//! and every host the connect picker (⇧⌘H) lists, with where it comes from. Only saved hosts
//! can be edited or removed; `~/.ssh/config` is read, never written.

use rune::{El, el, icon, row, text};

use crate::State;
use crate::chrome::controls::button;
use crate::chrome::form::{field, group, hint, label, row_button};
use crate::chrome::{ask, icons, mono, ui};
use crate::hosts::{Host, Kind};
use crate::intent::{Intent, Intents};
use crate::theme::{color, p};

pub fn section(s: &State) -> El {
    let d = &s.hosts.draft;
    let inputs = row()
        .w_full()
        .gap(6.0)
        .child(
            field(
                "host-name",
                crate::t!("hosts.name"),
                &d.name,
                |s| &mut s.hosts.draft.name,
                Intent::SaveHost,
            )
            .w(96.0),
        )
        .child(
            field(
                "host-address",
                crate::t!("hosts.address"),
                &d.hostname,
                |s| &mut s.hosts.draft.hostname,
                Intent::SaveHost,
            )
            .grow(1.0),
        )
        .child(
            field(
                "host-user",
                crate::t!("hosts.user"),
                &d.user,
                |s| &mut s.hosts.draft.user,
                Intent::SaveHost,
            )
            .w(80.0),
        )
        .child(
            field(
                "host-port",
                crate::t!("hosts.port"),
                &d.port,
                |s| &mut s.hosts.draft.port,
                Intent::SaveHost,
            )
            .w(60.0),
        );
    let editing = d.editing.is_some();
    let actions = row()
        .w_full()
        .gap(8.0)
        .center_y()
        .child(match &d.error {
            Some(why) => text(why.clone()).font(ui(11.5, 400.0)).color(color(p().warn)).grow(1.0),
            None => hint(crate::t!("hosts.saved-hint")).grow(1.0),
        })
        .children(editing.then(|| {
            button("host-cancel", crate::t!("hosts.cancel"))
                .build()
                .on_press(ask(Intent::CancelHost))
        }))
        .child(
            button(
                "host-save",
                if editing {
                    crate::t!("hosts.save")
                } else {
                    crate::t!("hosts.add")
                },
            )
            .primary()
            .build()
            .on_press(ask(Intent::SaveHost)),
        );
    let hosts = s.hosts.all();
    let list = rune::col()
        .key("host-list")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(rune::ScrollSpec::default())
        .scroll_edge_fade(10.0)
        .children(hosts.iter().enumerate().map(|(i, h)| line(i, h)))
        .children(hosts.is_empty().then(|| hint(crate::t!("hosts.empty")).pt(8.0)));
    rune::col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(14.0)
        .child(group(
            if editing {
                crate::t!("hosts.edit-title")
            } else {
                crate::t!("hosts.add-title")
            },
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
                        .child(label(crate::t!("hosts.list")).grow(1.0))
                        .child(hint(crate::t!("hosts.connect-hint"))),
                )
                .child(list),
        )
}

/// A host's row: where it comes from, its name and address, an online dot for a Tailscale
/// peer, a Connect button (a double press on the row does the same), and for a saved host the
/// buttons to edit or remove it. An offline peer cannot be connected to.
fn line(i: usize, h: &Host) -> El {
    let online = h.online.map(|on| {
        let dot = el().size(6.0, 6.0).radius(3.0);
        let (dot, word) = if on {
            (dot.fill(color(p().dim)), crate::t!("hosts.online"))
        } else {
            (dot.border(1.0, color(p().faint)), crate::t!("hosts.offline"))
        };
        row()
            .gap(5.0)
            .center_y()
            .child(dot)
            .child(text(word).font(ui(11.0, 400.0)).color(color(p().faint)))
    });
    let saved = h.kind == Kind::Saved;
    let (edit, remove) = (h.name.clone(), h.name.clone());
    let offline = h.online == Some(false);
    let connect = Intent::Connect(h.argv());
    let connect_button = button(format!("host-{i}-connect"), crate::t!("hosts.connect"))
        .disabled(offline)
        .build()
        .help(if offline {
            crate::t!("hosts.peer-offline")
        } else {
            crate::t!("hosts.connect-help")
        })
        .on_press(move |s: &mut State, tx: &mut rune::Tx| {
            if !offline {
                s.ask(connect.clone(), tx);
            }
        });
    row()
        .key(format!("host-{i}"))
        .w_full()
        .h(32.0)
        .px(6.0)
        .gap(10.0)
        .center_y()
        .border_sides([1.0, 0.0, 0.0, 0.0], color(p().line))
        .label(h.name.clone())
        .on_double_press({
            let argv = h.argv();
            move |s: &mut State, tx: &mut rune::Tx| {
                if !offline {
                    s.ask(Intent::Connect(argv.clone()), tx);
                }
            }
        })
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
        .child(connect_button)
        .children(saved.then(|| {
            row_button(format!("host-{i}-edit"), crate::t!("hosts.edit"), &icons::PENCIL)
                .on_press(ask(Intent::EditHost(edit)))
        }))
        .children(saved.then(|| {
            row_button(format!("host-{i}-remove"), crate::t!("hosts.remove"), &icons::TRASH)
                .on_press(ask(Intent::RemoveHost(remove)))
        }))
}
