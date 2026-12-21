//! Settings → Hosts, as a pane of three lists: the pinned hosts, the Tailscale devices and the
//! SSH hosts (saved, `~/.ssh/config`, recent), then the form that adds a host to Lena's own hosts
//! file (or edits one there). Each row badges where the host comes from and says what is known of
//! it (online or offline from Tailscale, reachable when port 22 answered, when it was last
//! connected to). Only a host that answers SSH offers Connect, as only those are in the Connect
//! sheet (⇧⌘H); the rest say why (offline, no SSH, Git only) and are hidden unless the switch
//! shows them, or pinned. Only saved hosts can be edited or removed; `~/.ssh/config` is read,
//! never written.

use crate::chrome::tokens::{font, radius};
use rune::{El, el, icon, row, text};

use crate::State;
use crate::chrome::controls::{button, switch};
use crate::chrome::form::{ROW_INSET, SECTION_GAP, field, group, hint, inset, row_button};
use crate::chrome::{ask, icons, mono, ui};
use crate::hosts::tailscale::Absence;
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
            Some(why) => text(why.clone())
                .font(ui(font::CAPTION, 400.0))
                .color(color(p().warn))
                .grow(1.0),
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
    let sections = s.hosts.sections();
    let tailnet = s.hosts.tailnet.as_ref().filter(|t| t.connected());
    let now = s.hosts.now();
    let mut i = 0;
    let mut rows = |list: &[Host]| -> Vec<El> {
        list.iter()
            .map(|h| {
                i += 1;
                line(i - 1, h, &s.hosts, now)
            })
            .collect()
    };
    let pinned_rows = rows(&sections.pinned);
    let device_rows: Vec<El> = match tailnet {
        None => vec![empty_row(match s.hosts.absence {
            Some(Absence::NotInstalled) => crate::t!("hosts.no-tailscale"),
            Some(Absence::Failed) => crate::t!("hosts.tailscale-failed"),
            None => crate::t!("hosts.no-tailnet"),
        })],
        Some(_) if sections.devices.is_empty() => vec![empty_row(crate::t!("hosts.no-devices"))],
        Some(_) => rows(&sections.devices),
    };
    let ssh_rows: Vec<El> = if sections.ssh.is_empty() {
        vec![empty_row(crate::t!("hosts.empty"))]
    } else {
        rows(&sections.ssh)
    };
    let list = rune::col()
        .key("host-list")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(SECTION_GAP)
        .scroll(rune::ScrollSpec::default())
        .scroll_edge_fade(10.0)
        .children((!pinned_rows.is_empty()).then(|| {
            crate::chrome::form::section(
                "pinned-hosts",
                crate::t!("hosts.section.pinned"),
                inset("host-pinned", pinned_rows),
            )
        }))
        .child(crate::chrome::form::section(
            "tailscale-devices",
            crate::t!("hosts.section.tailscale"),
            inset("host-devices", device_rows),
        ))
        .child(crate::chrome::form::section(
            "ssh-hosts",
            crate::t!("hosts.section.ssh"),
            inset("host-ssh", ssh_rows),
        ))
        .child(group(
            if editing {
                crate::t!("hosts.edit-title")
            } else {
                crate::t!("hosts.add-title")
            },
            rune::col().w_full().gap(8.0).child(inputs).child(actions),
        ));
    rune::col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(14.0)
        .child(
            text(crate::t!("hosts.legend"))
                .key("host-legend")
                .w_full()
                .font(ui(font::LABEL, 400.0))
                .color(color(p().faint))
                .max_lines(2),
        )
        .child(
            row()
                .w_full()
                .gap(8.0)
                .center_y()
                .child(hint(crate::t!("hosts.connect-hint")).grow(1.0))
                .child(
                    row()
                        .key("host-show-all")
                        .gap(8.0)
                        .center_y()
                        .role("switch")
                        .checked(s.hosts.show_all)
                        .label(crate::t!("hosts.show-all"))
                        .on_press(ask(Intent::ShowAllHosts))
                        .child(
                            text(crate::t!("hosts.show-all"))
                                .font(ui(font::LABEL, 400.0))
                                .color(color(p().dim)),
                        )
                        .child(switch(s.hosts.show_all)),
                ),
        )
        .child(list)
}

/// The one row of an empty list: why it is empty.
fn empty_row(why: &str) -> El {
    row().w_full().min_h(36.0).px(ROW_INSET).center_y().child(hint(why))
}

/// A host's row, in two lines: its name (with an online dot for a Tailscale peer) over its
/// `user@host:port`; then where it comes from, as a badge, what is known of whether it answers,
/// when it was last connected to, the pin, and a Connect button (a double press on the row does
/// the same) when it answers SSH, or a muted word saying why not; a saved host also has the
/// buttons to edit or remove it.
fn line(i: usize, h: &Host, hosts: &crate::hosts::Hosts, now: u64) -> El {
    let online = h.online.map(|on| {
        let dot = el().size(6.0, 6.0).radius(radius::pill(6.0));
        if on {
            dot.fill(color(p().dim))
        } else {
            dot.border(1.0, color(p().faint))
        }
    });
    let saved = h.kind == Kind::Saved;
    let (edit, remove, pin) = (h.name.clone(), h.name.clone(), h.name.clone());
    let end = match h.reach.label() {
        None => {
            let connect = Intent::Connect(h.argv());
            button(format!("host-{i}-connect"), crate::t!("hosts.connect"))
                .build()
                .help(crate::t!("hosts.connect-help"))
                .on_press(ask(connect))
        }
        Some(why) => text(why)
            .key(format!("host-{i}-reach"))
            .font(ui(font::CAPTION, 400.0))
            .color(color(p().faint)),
    };
    let connectable = h.connectable();
    let argv = h.argv();
    let name_ink = if connectable { p().fg } else { p().dim };
    let badge = row()
        .key(format!("host-{i}-source"))
        .h(18.0)
        .px(6.0)
        .radius(radius::SM)
        .center_y()
        .border(1.0, color(p().line))
        .child(
            text(h.kind.title())
                .font(ui(font::CAPTION, 500.0))
                .color(color(p().dim)),
        );
    let facts = [
        hosts.status(h).map(str::to_string),
        h.last.map(|t| crate::hosts::ago(now, t)),
    ];
    let pin_button = row_button(
        format!("host-{i}-pin"),
        if h.pinned {
            crate::t!("hosts.unpin")
        } else {
            crate::t!("hosts.pin")
        },
        &icons::PIN,
    )
    .focusable(true)
    .focus_ring(2.0, 2.0, crate::chrome::layer::focus_color())
    .on_press(ask(Intent::TogglePin(pin)));
    let pin_button = if h.pinned {
        pin_button.fill(color(crate::theme::chrome().brand).alpha(0.18))
    } else {
        pin_button
    };
    row()
        .key(format!("host-{i}"))
        .w_full()
        .h(48.0)
        .px(ROW_INSET)
        .gap(10.0)
        .center_y()
        .label(h.name.clone())
        .on_double_press(move |s: &mut State, tx: &mut rune::Tx| {
            if connectable {
                s.ask(Intent::Connect(argv.clone()), tx);
            }
        })
        .child(
            icon(icons::host(h.kind), 14.0)
                .color(color(p().faint))
                .icon_stroke_scale(0.875),
        )
        .child(
            rune::col()
                .gap(2.0)
                .shrink()
                .child(
                    row()
                        .gap(6.0)
                        .center_y()
                        .child(
                            text(h.name.clone())
                                .font(ui(font::LABEL, 600.0))
                                .color(color(name_ink))
                                .max_lines(1),
                        )
                        .children(online),
                )
                .child(
                    text(h.address())
                        .font(mono(font::CAPTION, 400.0))
                        .color(color(p().faint))
                        .truncate_head()
                        .shrink(),
                ),
        )
        .child(el().grow(1.0))
        .children(
            facts
                .into_iter()
                .flatten()
                .map(|f| text(f).font(ui(font::CAPTION, 400.0)).color(color(p().faint))),
        )
        .child(badge)
        .children(saved.then(|| {
            row_button(format!("host-{i}-edit"), crate::t!("hosts.edit"), &icons::PENCIL)
                .on_press(ask(Intent::EditHost(edit)))
        }))
        .children(saved.then(|| {
            row_button(format!("host-{i}-remove"), crate::t!("hosts.remove"), &icons::TRASH)
                .on_press(ask(Intent::RemoveHost(remove)))
        }))
        .child(pin_button)
        .child(end)
}
