//! The settings modal (⌘, or the gear in the title bar): sections down the left, the chosen
//! one on the right. Every change applies at once and is written to the config file. Escape or
//! a click outside closes it, and the keyboard goes back to the terminal.

use rune::{El, Icon, el, icon, row, text};

use super::{icons, keycap, mono, ui};
use crate::State;
use crate::settings::{Layout, Tint};
use crate::theme::{Font, Rgb, Theme, color, p};

const W: f32 = 700.0;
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
    Shortcuts,
    SshHosts,
    Passwords,
}

impl Section {
    const ALL: [Section; 7] = [
        Section::Layout,
        Section::Theme,
        Section::Font,
        Section::Terminal,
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
            Section::Shortcuts => "Shortcuts",
            Section::SshHosts => "SSH hosts",
            Section::Passwords => "Passwords",
        }
    }

    fn key(self) -> &'static str {
        match self {
            Section::Layout => "layout",
            Section::Theme => "theme",
            Section::Font => "font",
            Section::Terminal => "terminal",
            Section::Shortcuts => "shortcuts",
            Section::SshHosts => "ssh-hosts",
            Section::Passwords => "passwords",
        }
    }

    fn icon(self) -> &'static Icon {
        match self {
            Section::Layout => &icons::LAYOUT_DASHBOARD,
            Section::Theme => &icons::PALETTE,
            Section::Font => &icons::TYPE,
            Section::Terminal => &icons::SQUARE_TERMINAL,
            Section::Shortcuts => &icons::KEYBOARD,
            Section::SshHosts => &icons::SERVER,
            Section::Passwords => &icons::KEY_ROUND,
        }
    }
}

/// The window's shortcuts as the Shortcuts section lists them.
pub const SHORTCUTS: &[(&str, &str)] = &[
    ("⌘T", "New tab"),
    ("⌘W", "Close the pane, or the tab with its last one"),
    ("⌘1 – ⌘9", "Go to a tab (⌘9 the last)"),
    ("⌘⇧[  ⌘⇧]", "Previous and next tab"),
    ("⌘B", "Toggle the sidebar"),
    ("⌘⇧B", "Toggle the context panel"),
    ("⌘.", "Focus mode: only the terminal"),
    ("⌘D  ⌘⇧D", "Split right and down"),
    ("⌘⌥ arrows", "Move focus between panes"),
    ("⌘⌃ arrows", "Resize the pane"),
    ("⌘⇧↩", "Zoom the pane"),
    ("⌘⇧L  ⌘⇧O  ⌘⇧M", "Git, Docker and system panels"),
    ("⌘F", "Find"),
    ("⌘G  ⌘⇧G", "Next and previous match"),
    ("⌘C  ⌘V", "Copy and paste"),
    ("⌘+  ⌘−  ⌘0", "Bigger, smaller and default font size"),
    ("⌘,", "Settings"),
];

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
        Section::Shortcuts => shortcuts(),
        Section::SshHosts => soon("Saved SSH hosts to open in a tab with one click."),
        Section::Passwords => soon("Passwords from the Keychain, typed into a prompt on request."),
    };
    let content = rune::col()
        .key("settings-content")
        .grow(1.0)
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

fn label(t: &str) -> El {
    text(t.to_string()).font(ui(12.0, 500.0)).color(color(p().dim))
}

fn hint(t: &str) -> El {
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

fn group(name: &str, body: El) -> El {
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

fn shortcuts() -> El {
    rune::col()
        .key("shortcut-list")
        .w_full()
        .children(SHORTCUTS.iter().map(|(keys, what)| {
            row()
                .w_full()
                .h(25.0)
                .center_y()
                .border_sides([0.0, 0.0, 1.0, 0.0], color(p().line))
                .child(text(*what).font(ui(12.0, 400.0)).color(color(p().fg)).grow(1.0))
                .child(keycap(keys))
        }))
}

fn soon(about: &str) -> El {
    rune::col()
        .w_full()
        .gap(6.0)
        .pt(8.0)
        .child(text("Coming soon").font(ui(13.0, 500.0)).color(color(p().dim)))
        .child(hint(about))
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
}
