//! The settings modal (⌘, or the gear in the title bar): sections down the left, the chosen
//! one on the right. Every change applies at once and is written to the config file. Escape or
//! a click outside closes it, and the keyboard goes back to the terminal.

use rune::{El, Icon, el, icon, row, text};

use super::{icons, mono, ui};
use crate::State;
use crate::settings::{Layout, Tint};
use crate::theme::{Font, Rgb, Theme, color, p};

pub const W: f32 = 700.0;
const H: f32 = 470.0;
const NAV_W: f32 = 170.0;

/// A page of the settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Section {
    #[default]
    Layout,
    Theme,
    Font,
    Terminal,
    StatusBar,
    Shortcuts,
    SshHosts,
    Passwords,
}

impl Section {
    pub const ALL: [Section; 8] = [
        Section::Layout,
        Section::Theme,
        Section::Font,
        Section::Terminal,
        Section::StatusBar,
        Section::Shortcuts,
        Section::SshHosts,
        Section::Passwords,
    ];

    fn label(self) -> &'static str {
        match self {
            Section::Layout => "Layout",
            Section::Theme => "Theme",
            Section::Font => "Font",
            Section::Terminal => "Terminal",
            Section::StatusBar => "Status bar",
            Section::Shortcuts => "Shortcuts",
            Section::SshHosts => "Hosts",
            Section::Passwords => "Passwords",
        }
    }

    fn key(self) -> &'static str {
        match self {
            Section::Layout => "layout",
            Section::Theme => "theme",
            Section::Font => "font",
            Section::Terminal => "terminal",
            Section::StatusBar => "status-bar",
            Section::Shortcuts => "shortcuts",
            Section::SshHosts => "hosts",
            Section::Passwords => "passwords",
        }
    }

    fn icon(self) -> &'static Icon {
        match self {
            Section::Layout => &icons::LAYOUT_DASHBOARD,
            Section::Theme => &icons::PALETTE,
            Section::Font => &icons::TYPE,
            Section::Terminal => &icons::SQUARE_TERMINAL,
            Section::StatusBar => &icons::PANEL_BOTTOM,
            Section::Shortcuts => &icons::KEYBOARD,
            Section::SshHosts => &icons::SERVER,
            Section::Passwords => &icons::KEY_ROUND,
        }
    }
}

/// Closes the modal; the terminal takes the keyboard again.
pub fn close(s: &mut State, tx: &mut rune::Tx) {
    s.modal = false;
    tx.blur();
}

/// The modal over a dimmed window, while it is open.
pub fn view(s: &State) -> Option<El> {
    if !s.modal {
        return None;
    }
    let nav = Section::ALL.into_iter().map(|section| {
        let on = s.section == section;
        let mut item = row()
            .key(format!("settings-nav-{}", section.key()))
            .h(30.0)
            .px(10.0)
            .gap(9.0)
            .radius(6.0)
            .center_y()
            .label(section.label())
            .a11y_selected(on)
            .on_press(move |s: &mut State| s.section = section)
            .child(icon(section.icon(), 14.0).color(color(if on { p().fg } else { p().dim })))
            .child(
                text(section.label())
                    .font(ui(12.5, if on { 500.0 } else { 400.0 }))
                    .color(color(if on { p().fg } else { p().dim })),
            );
        item = if on {
            item.fill(color(p().hover))
        } else {
            item.hover(color(p().hover))
        };
        item
    });
    let nav = rune::col()
        .key("settings-nav")
        .w(NAV_W)
        .h_full()
        .padding(10.0)
        .gap(2.0)
        .fill(color(p().bar))
        .border_sides([0.0, 1.0, 0.0, 0.0], color(p().line))
        .child(
            el().h(28.0)
                .px(10.0)
                .center_y()
                .child(text("Settings").font(ui(11.5, 500.0)).color(color(p().faint))),
        )
        .children(nav);
    let close_button = el()
        .key("settings-close")
        .w(24.0)
        .h(24.0)
        .radius(6.0)
        .center()
        .hover(color(p().hover))
        .label("Close settings")
        .on_press(close)
        .child(icon(&icons::X, 13.0).color(color(p().faint)));
    let header = row()
        .w_full()
        .h(28.0)
        .center_y()
        .child(
            text(s.section.label())
                .font(ui(15.0, 600.0))
                .color(color(p().fg))
                .grow(1.0),
        )
        .child(close_button);
    let body = match s.section {
        Section::Layout => layout(s),
        Section::Theme => theme_section(s),
        Section::Font => font(s),
        Section::Terminal => terminal(s),
        Section::StatusBar => status_bar(s),
        Section::Shortcuts => shortcuts(),
        Section::SshHosts => super::hosts::section(s),
        Section::Passwords => super::passwords::section(s),
    };
    let content = rune::col()
        .key("settings-content")
        // Fixed, not grown: a long hint would otherwise widen the page past the dialog and push
        // the switches out of it instead of wrapping.
        .w(W - NAV_W)
        .h_full()
        .px(22.0)
        .py(16.0)
        .gap(14.0)
        .child(header)
        .child(body.key(format!("section-{}", s.section.key())));
    let panel = row()
        .key("settings")
        .w(W)
        .h(H)
        .radius(10.0)
        .clip_rounded(10.0)
        .fill(color(p().bg))
        .border(1.0, color(p().line))
        .role("dialog")
        .label("Settings")
        .modal_tx(true, close)
        .child(nav)
        .child(content);
    Some(
        el().key("settings-scrim")
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .center()
            .fill(rune::Color::srgb_u8(0, 0, 0).alpha(if p().light { 0.25 } else { 0.45 }))
            .child(panel),
    )
}

pub(super) fn label(t: &str) -> El {
    text(t.to_string()).font(ui(12.0, 500.0)).color(color(p().dim))
}

pub(super) fn hint(t: &str) -> El {
    text(t.to_string()).font(ui(11.5, 400.0)).color(color(p().faint))
}

/// A choice among several: filled with a ring while chosen.
fn chip(key: String, body: El, on: bool) -> El {
    let c = row()
        .key(key)
        .h(30.0)
        .px(11.0)
        .gap(8.0)
        .radius(6.0)
        .center_y()
        .a11y_selected(on)
        .child(body);
    if on {
        c.fill(color(p().hover)).border(1.0, color(p().accent))
    } else {
        c.border(1.0, color(p().line)).hover(color(p().hover))
    }
}

/// A setting that is on or off: its name, then a switch.
fn toggle(key: &'static str, name: &'static str, on: bool, flip: fn(&mut State)) -> El {
    let knob = el()
        .w(14.0)
        .h(14.0)
        .radius(7.0)
        .fill(color(if p().light { [0xff, 0xff, 0xff] } else { p().fg }));
    let switch = row()
        .w(32.0)
        .h(18.0)
        .padding(2.0)
        .radius(9.0)
        .fill(color(if on { p().accent } else { p().line }))
        .children(on.then(|| el().grow(1.0)))
        .child(knob);
    row()
        .key(key)
        .w_full()
        .h(36.0)
        .center_y()
        .border_sides([1.0, 0.0, 0.0, 0.0], color(p().line))
        .role("switch")
        .checked(on)
        .label(name)
        .on_press(flip)
        .child(text(name).font(ui(12.5, 400.0)).color(color(p().fg)).grow(1.0))
        .child(switch)
}

/// A number with buttons to step it down and up.
fn stepper(key: &'static str, value: String, down: fn(&mut State), up: fn(&mut State)) -> El {
    let button = |k: String, glyph: &'static Icon, name: &'static str, f: fn(&mut State)| {
        el().key(k)
            .w(26.0)
            .h(26.0)
            .radius(5.0)
            .center()
            .hover(color(p().hover))
            .label(name)
            .on_press(f)
            .child(icon(glyph, 12.0).color(color(p().dim)))
    };
    row()
        .key(key)
        .h(30.0)
        .px(2.0)
        .gap(4.0)
        .radius(6.0)
        .center_y()
        .border(1.0, color(p().line))
        .child(button(format!("{key}-down"), &icons::MINUS, "Decrease", down))
        .child(
            el().w(52.0)
                .center()
                .child(text(value).font(mono(11.5, 400.0)).color(color(p().fg))),
        )
        .child(button(format!("{key}-up"), &icons::PLUS, "Increase", up))
}

pub(super) fn group(name: &str, body: El) -> El {
    rune::col().w_full().gap(8.0).child(label(name)).child(body)
}

fn layout(s: &State) -> El {
    let card = |preset: Layout| {
        let on = s.settings.layout == preset;
        let (name, about) = match preset {
            Layout::Minimal => ("Minimal", "Tabs on top only"),
            Layout::Balanced => ("Balanced", "Sidebar and status bar"),
            Layout::Full => ("Full", "Plus the context panel"),
        };
        let block = |w: f32| el().w(w).h_full().radius(2.0).fill(color(p().hover));
        let top = el().w_full().h(6.0).radius(2.0).fill(color(p().hover));
        let foot = el().w_full().h(4.0).radius(2.0).fill(color(p().line));
        let mut sketch = rune::col()
            .w_full()
            .h(64.0)
            .padding(8.0)
            .gap(4.0)
            .radius(6.0)
            .fill(color(p().bar));
        sketch = match preset {
            Layout::Minimal => sketch.child(top).child(block(0.0).grow(1.0).w_full()),
            Layout::Balanced | Layout::Full => sketch
                .child(
                    row()
                        .w_full()
                        .grow(1.0)
                        .gap(4.0)
                        .child(block(34.0))
                        .child(block(0.0).grow(1.0))
                        .children((preset == Layout::Full).then(|| block(34.0))),
                )
                .child(foot),
        };
        let c = rune::col()
            .key(format!("preset-{}", preset.key()))
            .grow(1.0)
            .padding(8.0)
            .gap(8.0)
            .radius(8.0)
            .a11y_selected(on)
            .label(name)
            .on_press(move |s: &mut State| s.set_layout(preset))
            .child(sketch)
            .child(
                rune::col()
                    .px(2.0)
                    .gap(2.0)
                    .child(text(name).font(ui(12.5, 600.0)).color(color(p().fg)))
                    .child(hint(about)),
            );
        if on {
            c.border(1.5, color(p().accent)).fill(color(p().bar))
        } else {
            c.border(1.0, color(p().line)).hover(color(p().hover))
        }
    };
    let cards = row().w_full().gap(10.0).children(Layout::ALL.into_iter().map(card));
    rune::col().w_full().gap(16.0).child(group("Preset", cards)).child(
        rune::col()
            .w_full()
            .child(toggle("status-bar", "Status bar", s.settings.status_bar, |s| {
                s.settings.status_bar = !s.settings.status_bar;
                s.changed(&["status-bar"]);
            }))
            .child(toggle(
                "context-panel",
                "Context panel",
                s.settings.context_panel,
                super::context::toggle,
            ))
            .child(toggle(
                "pane-captions",
                "Pane captions",
                s.settings.pane_captions,
                |s| {
                    s.settings.pane_captions = !s.settings.pane_captions;
                    s.changed(&["pane-captions"]);
                },
            ))
            .child(toggle(
                "group-tabs",
                "Group tabs by project",
                s.settings.group_tabs,
                |s| {
                    s.settings.group_tabs = !s.settings.group_tabs;
                    s.changed(&["group-tabs"]);
                },
            )),
    )
}

/// A theme's swatch: its background with its accent and SSH colors.
fn swatch(t: Theme) -> El {
    let pal = t.palette();
    let dot = |c: Rgb| el().w(4.0).h(10.0).radius(1.0).fill(color(c));
    row()
        .w(18.0)
        .h(14.0)
        .px(2.0)
        .gap(1.0)
        .radius(3.0)
        .center()
        .fill(color(pal.bg))
        .border(1.0, color(pal.line))
        .child(dot(pal.fg))
        .child(dot(pal.ansi[1]))
        .child(dot(pal.ansi[4]))
}

fn theme_section(s: &State) -> El {
    let chips = row().w_full().gap(8.0).children(Theme::ALL.into_iter().map(|t| {
        let on = s.settings.theme == t;
        chip(
            format!("theme-{}", t.key()),
            row()
                .gap(8.0)
                .center_y()
                .child(swatch(t))
                .child(text(t.label()).font(ui(12.5, 400.0)).color(color(p().fg))),
            on,
        )
        .label(t.label())
        .on_press(move |s: &mut State| {
            s.settings.theme = t;
            s.changed(&["theme"]);
        })
    }));
    let percent = (s.settings.opacity * 100.0).round() as u32;
    let fill = (s.settings.opacity - 0.5) / 0.5;
    let meter = el()
        .grow(1.0)
        .h(4.0)
        .radius(2.0)
        .fill(color(p().line))
        .child(el().w_frac(fill).h_full().radius(2.0).fill(color(p().accent)));
    let opacity = row().w_full().gap(12.0).center_y().child(meter).child(stepper(
        "opacity",
        format!("{percent}%"),
        |s| s.step_opacity(-0.05),
        |s| s.step_opacity(0.05),
    ));
    rune::col()
        .w_full()
        .gap(18.0)
        .child(group("Theme", chips))
        .child(group("Window opacity", opacity))
        .child(hint(
            "Below 100% the desktop shows through the background, blurred; text stays opaque.",
        ))
}

fn font(s: &State) -> El {
    let chips = row().gap(8.0).children(Font::ALL.into_iter().map(|f| {
        let on = s.settings.font == f;
        chip(
            format!("font-{}", f.key()),
            text(f.label())
                .font(
                    rune::TextStyle::new(12.0, if on { 600.0 } else { 400.0 }).family(rune::Family::Named(match f {
                        Font::JetBrainsMono => "JetBrains Mono",
                        Font::Menlo => "Menlo",
                        Font::SfMono => "SF Mono, Menlo",
                    })),
                )
                .color(color(p().fg)),
            on,
        )
        .label(f.label())
        .on_press(move |s: &mut State| {
            s.settings.font = f;
            s.changed(&["font"]);
        })
    }));
    let size = format!("{} pt", s.settings.font_size.round() as u32);
    let family = row()
        .w_full()
        .gap(8.0)
        .center_y()
        .child(chips)
        .child(el().grow(1.0))
        .child(stepper(
            "font-size",
            size,
            |s| s.step_font_size(-1.0),
            |s| s.step_font_size(1.0),
        ));
    rune::col()
        .w_full()
        .gap(16.0)
        .child(group("Family and size", family))
        .child(hint(
            "⌘+ and ⌘− change the size from the keyboard, ⌘0 goes back to 13 pt.",
        ))
        .child(
            rune::col()
                .w_full()
                .child(toggle("ligatures", "Ligatures", s.settings.ligatures, |s| {
                    s.settings.ligatures = !s.settings.ligatures;
                    s.changed(&["ligatures"]);
                })),
        )
}

fn terminal(s: &State) -> El {
    let rows = s.settings.scrollback;
    rune::col()
        .w_full()
        .gap(16.0)
        .child(
            rune::col()
                .w_full()
                .child(toggle(
                    "ssh-tint",
                    "Tint the window on SSH",
                    s.settings.ssh_tint != Tint::Off,
                    |s| {
                        s.settings.ssh_tint = match s.settings.ssh_tint {
                            Tint::Off => Tint::Theme,
                            _ => Tint::Off,
                        };
                        s.changed(&["ssh-tint"]);
                    },
                ))
                .child(toggle(
                    "show-ip",
                    "Show IP addresses in the status bar",
                    s.settings.show_ip,
                    |s| {
                        s.settings.show_ip = !s.settings.show_ip;
                        s.changed(&["show-ip"]);
                    },
                ))
                .child(toggle(
                    "shell-integration",
                    "Shell integration",
                    s.settings.shell_integration,
                    |s| {
                        s.settings.shell_integration = !s.settings.shell_integration;
                        s.changed(&["shell-integration"]);
                    },
                )),
        )
        .child(hint(
            "Marks zsh prompts and commands for ⌘↑ ⌘↓ and command blocks. New panes follow a change.",
        ))
        .child(group(
            "Scrollback",
            hint(&format!(
                "{rows} rows per pane. Set `scrollback` in ~/.config/terminal/config; new panes use it."
            )),
        ))
}

/// A switch per part of the status bar, under the bar's own switch.
fn status_bar(s: &State) -> El {
    let items = crate::settings::Item::ALL.into_iter().map(|item| {
        let on = s.settings.status_items.shows(item);
        let (name, about) = item.label();
        switch(item.key().to_string(), name, Some(about), on, move |s: &mut State| {
            let on = s.settings.status_items.shows(item);
            s.settings.status_items.set(item, !on);
            s.changed(&[item.key()]);
        })
    });
    rune::col()
        .w_full()
        .child(switch(
            "status-bar".into(),
            "Status bar",
            Some("⇧⌘J shows or hides it"),
            s.settings.status_bar,
            |s: &mut State| {
                s.settings.status_bar = !s.settings.status_bar;
                s.changed(&["status-bar"]);
            },
        ))
        .children(items)
}

/// A setting that is on or off, with a line under its name: its name and what it does, then a
/// switch.
fn switch(
    key: String,
    name: &'static str,
    about: Option<&'static str>,
    on: bool,
    flip: impl Fn(&mut State) + 'static,
) -> El {
    let knob = el()
        .w(14.0)
        .h(14.0)
        .radius(7.0)
        .fill(color(if on { p().bar } else { p().dim }));
    let track = row()
        .w(34.0)
        .h(20.0)
        .padding(2.0)
        .radius(10.0)
        .fill(color(if on { p().accent } else { p().raised }))
        .border(1.0, color(if on { p().accent } else { p().line2 }))
        .center_y()
        .children(on.then(|| el().grow(1.0)))
        .child(knob);
    row()
        .key(key)
        .w_full()
        .min_h(40.0)
        .py(4.0)
        .gap(12.0)
        .center_y()
        .border_sides([1.0, 0.0, 0.0, 0.0], color(p().line))
        .role("switch")
        .checked(on)
        .label(name)
        .on_press(flip)
        .child(
            rune::col()
                .grow(1.0)
                .shrink()
                .child(text(name).font(ui(13.0, 400.0)).color(color(p().fg)))
                .children(about.map(|a| text(a).font(ui(12.0, 400.0)).color(color(p().faint)).max_lines(2))),
        )
        .child(track)
}

/// Every action and its shortcut, from the same table the keys, the palette and the help
/// overlay read, grouped as the help overlay groups them.
fn shortcuts() -> El {
    rune::col()
        .key("shortcut-list")
        .w_full()
        .gap(12.0)
        .children(
            super::help::groups("")
                .into_iter()
                .map(|(c, rows)| super::help::group("shortcut-group", c, rows)),
        )
        .child(hint("⌘+, ⌘− and ⌘0 make the font bigger, smaller or the default size."))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_section_has_a_distinct_key() {
        let mut keys: Vec<&str> = Section::ALL.iter().map(|s| s.key()).collect();
        keys.dedup();
        assert_eq!(keys.len(), Section::ALL.len());
    }

    #[test]
    fn the_shortcuts_section_lists_every_action() {
        let mut s = crate::init();
        s.modal = true;
        s.section = Section::Shortcuts;
        let mut rt = rune::Runtime::new(s, crate::view, (1200.0, 800.0), rune::Env::new(true, 1.0));
        rt.frame(0.0);
        for c in crate::actions::Category::ALL {
            let key = format!("shortcut-group-{}", c.title().to_lowercase().replace(' ', "-"));
            assert!(rt.presented(&key).is_some(), "{key}");
        }
    }
}
