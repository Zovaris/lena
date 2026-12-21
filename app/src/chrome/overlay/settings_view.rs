//! The settings modal (⌘, or the gear in the sidebar): 920 × 680, sections down the left on the
//! chrome's background with the config file's path at the bottom, the chosen one on the right.
//! Every change applies at once and is written to the config file. Escape, the close button or a
//! click outside closes it, and the keyboard goes back to the terminal.

use crate::chrome::tokens::{font, radius};
use rune::{El, Icon, el, icon, row, text};

use crate::State;
use crate::actions::Action;
use crate::chrome::controls::{CONTROL_H, keycap};
use crate::chrome::form::{group, hint, label};
use crate::chrome::{ask, icons, intent, mono, ui};
use crate::intent::{Intent, Switch};
use crate::settings::{Key, Layout, Tint};
use crate::theme::{color, p};

/// The chrome's blue, whatever the theme.
fn brand() -> crate::theme::Rgb {
    crate::theme::chrome().brand
}

pub const W: f32 = 920.0;
pub const H: f32 = 680.0;
/// The least room left beside the modal.
pub const MARGIN: f32 = 24.0;
const NAV_W: f32 = 216.0;
/// How far a scrolled page fades out at its top and bottom edges.
const EDGE_FADE: f32 = 20.0;

/// A page of the settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Section {
    #[default]
    General,
    Layout,
    Appearance,
    Terminal,
    StatusBar,
    Shortcuts,
    SshHosts,
    Passwords,
}

impl Section {
    pub const ALL: [Section; 8] = [
        Section::General,
        Section::Layout,
        Section::Appearance,
        Section::Terminal,
        Section::StatusBar,
        Section::Shortcuts,
        Section::SshHosts,
        Section::Passwords,
    ];

    fn label(self) -> &'static str {
        match self {
            Section::General => crate::t!("settings.section.general"),
            Section::Layout => crate::t!("settings.section.layout"),
            Section::Appearance => crate::t!("settings.section.appearance"),
            Section::Terminal => crate::t!("settings.section.terminal"),
            Section::StatusBar => crate::t!("settings.section.status-bar"),
            Section::Shortcuts => crate::t!("settings.section.shortcuts"),
            Section::SshHosts => crate::t!("settings.section.hosts"),
            Section::Passwords => crate::t!("settings.section.passwords"),
        }
    }

    fn key(self) -> &'static str {
        match self {
            Section::General => "general",
            Section::Layout => "layout",
            Section::Appearance => "appearance",
            Section::Terminal => "terminal",
            Section::StatusBar => "status-bar",
            Section::Shortcuts => "shortcuts",
            Section::SshHosts => "hosts",
            Section::Passwords => "passwords",
        }
    }

    fn icon(self) -> &'static Icon {
        match self {
            Section::General => &icons::SETTINGS,
            Section::Layout => &icons::LAYOUT_DASHBOARD,
            Section::Appearance => &icons::PALETTE,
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
    tx.instant();
    s.close_settings();
    tx.blur();
}

/// Whether the settings or the hub, which are the same size, are open in a window `w` wide that
/// leaves them over part of the sidebar.
pub fn covers_sidebar(s: &State, w: f32) -> bool {
    (s.settings_open() || s.hub().is_some()) && ((w - W) / 2.0).max(MARGIN) < crate::chrome::SIDEBAR_W
}

/// The modal over a dimmed window, while it is open.
pub fn view(s: &State) -> Option<El> {
    if !s.settings_open() {
        return None;
    }
    let nav = Section::ALL.into_iter().map(|section| {
        let on = s.section == section;
        let ink = if on { p().fg } else { p().dim };
        let item = row()
            .key(format!("settings-nav-{}", section.key()))
            .h(32.0)
            .px(10.0)
            .gap(10.0)
            .radius(radius::MD)
            .center_y()
            .label(section.label())
            .a11y_selected(on)
            .on_press(ask(Intent::SettingsSection(section)))
            .child(
                icon(section.icon(), 15.0)
                    .color(color(if on { p().fg } else { p().faint }))
                    .icon_stroke_scale(0.875),
            )
            .child(
                text(section.label())
                    .font(ui(font::BODY, if on { 500.0 } else { 400.0 }))
                    .color(color(ink)),
            );
        crate::chrome::list::row_state(item, on, 32.0)
    });
    let saved = rune::col()
        .px(10.0)
        .gap(2.0)
        .child(
            text(crate::t!("settings.saved-to"))
                .font(ui(font::LABEL, 400.0))
                .color(color(p().faint)),
        )
        .child(
            text("~/.config/lena/config")
                .font(mono(font::CAPTION, 400.0))
                .color(color(p().dim))
                .max_lines(1),
        );
    let nav = rune::col()
        .key("settings-nav")
        .w(NAV_W)
        .h_full()
        .px(10.0)
        .pt(16.0)
        .pb(16.0)
        .gap(2.0)
        .fill(color(p().bar))
        .border_sides([0.0, 1.0, 0.0, 0.0], color(p().line))
        .child(
            el().px(10.0).pt(2.0).pb(10.0).child(
                text(crate::t!("settings.title"))
                    .font(ui(font::LABEL, 600.0))
                    .color(color(p().dim)),
            ),
        )
        .children(nav)
        .child(el().grow(1.0))
        .child(saved);
    let close_button = el()
        .key("settings-close")
        .w(28.0)
        .h(28.0)
        .radius(radius::MD)
        .center()
        .hover(color(p().hover))
        .label(crate::t!("settings.close"))
        .on_press(close)
        .child(icon(&icons::X, 15.0).color(color(p().faint)));
    let header = row()
        .w_full()
        .h(32.0)
        .center_y()
        .child(
            text(s.section.label())
                .font(ui(font::TITLE, 600.0))
                .color(color(p().fg))
                .grow(1.0),
        )
        .child(close_button.mr(-12.0));
    let body = match s.section {
        Section::General => general(s),
        Section::Layout => layout(s),
        Section::Appearance => super::appearance_view::view(s),
        Section::Terminal => terminal(s),
        Section::StatusBar => status_bar(s),
        Section::Shortcuts => shortcuts(),
        Section::SshHosts => crate::chrome::hosts_view::section(s),
        Section::Passwords => crate::chrome::passwords_view::section(s),
    };
    let content = rune::col()
        .key("settings-content")
        // Fixed, not grown: a long hint would otherwise widen the page past the dialog and push
        // the switches out of it instead of wrapping.
        .w(0.0)
        .grow(1.0)
        .h_full()
        .pl(28.0)
        .pr(28.0)
        .pt(16.0)
        .pb(20.0)
        .gap(6.0)
        .child(header)
        .child(stop_at(
            rune::col()
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(scroll_spec())
                // A page scrolled under its title fades there instead of being sliced.
                .scroll_edge_fade(EDGE_FADE)
                .scroll_margin(EDGE_FADE)
                .child(body.key(format!("section-{}", s.section.key()))),
        ));
    let panel = row()
        .key("settings-dialog")
        .w(W)
        .h(H)
        .max_w_frac(1.0)
        .max_h_frac(1.0)
        .radius(radius::LG)
        .clip_rounded(12.0)
        .fill(color(p().bg))
        .role("dialog")
        .label(crate::t!("settings.title"))
        .modal_tx(true, close)
        .child(nav)
        .child(content);
    Some(
        crate::chrome::layer::scrim("settings-scrim")
            .center()
            // Clear of the window buttons' strip in a small window.
            .pt(crate::chrome::TOP + 6.0)
            .pb(24.0)
            .px(MARGIN)
            .child(crate::chrome::layer::panel(panel)),
    )
}

/// Scenes that show the end of a long page set this, so the page opens scrolled to its end.
#[cfg(any(test, feature = "tooling"))]
pub static SCROLL_END: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Scenes that show the Text group set this with [`SCROLL_END`], so the page scrolls down only
/// until the group reaches the top.
#[cfg(any(test, feature = "tooling"))]
pub static STOP_AT_TEXT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn stop_at(page: El) -> El {
    #[cfg(any(test, feature = "tooling"))]
    if STOP_AT_TEXT.load(std::sync::atomic::Ordering::Relaxed) {
        return page.stick_bottom_stop_at("section-text", EDGE_FADE);
    }
    page
}

fn scroll_spec() -> rune::ScrollSpec {
    #[cfg(any(test, feature = "tooling"))]
    if SCROLL_END.load(std::sync::atomic::Ordering::Relaxed) {
        return rune::ScrollSpec::stick_bottom();
    }
    rune::ScrollSpec::default()
}

/// A number with buttons to step it down and up.
pub(super) fn stepper(key: &'static str, value: String, down: Intent, up: Intent) -> El {
    let button = |k: String, glyph: &'static Icon, name: &'static str, f: Intent| {
        el().key(k)
            .w(28.0)
            .h(CONTROL_H - 2.0)
            .radius(radius::SM)
            .center()
            .hover(color(p().hover))
            .label(name)
            .on_press(ask(f))
            .child(icon(glyph, 12.0).color(color(p().dim)))
    };
    row()
        .key(key)
        .h(CONTROL_H)
        .gap(2.0)
        .radius(radius::MD)
        .center_y()
        .border(1.0, color(p().line2))
        .child(button(
            format!("{key}-down"),
            &icons::MINUS,
            crate::t!("settings.decrease"),
            down,
        ))
        .child(
            el().w(52.0)
                .center()
                .child(text(value).font(mono(font::LABEL, 400.0)).color(color(p().fg))),
        )
        .child(button(
            format!("{key}-up"),
            &icons::PLUS,
            crate::t!("settings.increase"),
            up,
        ))
}

/// The General page: the language, notifications, then the update check.
fn general(s: &State) -> El {
    use crate::chrome::form::{SECTION_GAP, inset, section, setting};
    let languages = crate::chrome::controls::choice(
        "language",
        crate::i18n::Language::ALL
            .into_iter()
            .map(|l| {
                (
                    format!("language-{}", l.key()),
                    l.label(),
                    s.settings.language == l,
                    Intent::SetLanguage(l),
                )
            })
            .collect(),
    );
    rune::col()
        .w_full()
        .pt(8.0)
        .gap(SECTION_GAP)
        .child(section(
            "language",
            crate::t!("settings.group.language"),
            inset(
                "language-group",
                [setting(
                    "language-row",
                    crate::t!("settings.language.name"),
                    Some(crate::t!("settings.language.about")),
                    languages,
                )],
            ),
        ))
        .child(notifications(s))
        .child(super::updates_view::section_view(s))
}

/// Where notifications go, whether they make a sound, and how long a command must run for its
/// end to notify.
fn notifications(s: &State) -> El {
    use crate::chrome::form::{inset, section, setting, switch_setting};
    use crate::settings::{LONG_COMMANDS, Notify};
    let notify = crate::chrome::controls::choice(
        "notify",
        Notify::ALL
            .into_iter()
            .map(|n| {
                (
                    format!("notify-{}", n.key()),
                    n.label(),
                    s.settings.notify == n,
                    Intent::SetNotify(n),
                )
            })
            .collect(),
    );
    let long = crate::chrome::controls::choice(
        "long-command",
        LONG_COMMANDS
            .into_iter()
            .map(|secs| {
                let label = match secs {
                    5 => crate::t!("settings.long-command.5"),
                    10 => crate::t!("settings.long-command.10"),
                    _ => crate::t!("settings.long-command.30"),
                };
                (
                    format!("long-command-{secs}"),
                    label,
                    s.settings.long_command == secs,
                    Intent::SetLongCommand(secs),
                )
            })
            .collect(),
    );
    section(
        "notifications",
        crate::t!("settings.group.notifications"),
        inset(
            "notifications-group",
            [
                setting(
                    "notify-row",
                    crate::t!("settings.notify"),
                    Some(crate::t!("settings.notify.about")),
                    notify,
                ),
                switch_setting(
                    "sounds",
                    crate::t!("settings.sounds"),
                    Some(crate::t!("settings.sounds.about")),
                    s.settings.sounds,
                    Intent::Flip(Switch::Sounds),
                ),
                setting(
                    "long-command-row",
                    crate::t!("settings.long-command"),
                    Some(crate::t!("settings.long-command.about")),
                    long,
                ),
            ],
        ),
    )
}

fn layout(s: &State) -> El {
    let card = |preset: Layout| {
        let on = s.settings.layout == preset;
        let (name, about) = match preset {
            Layout::TerminalOnly => (
                crate::t!("settings.preset.terminal-only"),
                crate::t!("settings.preset.terminal-only.about"),
            ),
            Layout::Minimal => (
                crate::t!("settings.preset.minimal"),
                crate::t!("settings.preset.minimal.about"),
            ),
            Layout::Balanced => (
                crate::t!("settings.preset.balanced"),
                crate::t!("settings.preset.balanced.about"),
            ),
            Layout::Full => (
                crate::t!("settings.preset.full"),
                crate::t!("settings.preset.full.about"),
            ),
        };
        let ink = if on {
            color(brand()).alpha(0.3)
        } else {
            color(p().raised)
        };
        let block = |w: f32| el().w(w).h_full().radius(radius::SM).fill(ink);
        let bar = |h: f32| el().w_full().h(h).radius(radius::SM).fill(ink);
        let mut sketch = rune::col()
            .w_full()
            .h(78.0)
            .padding(6.0)
            .gap(4.0)
            .radius(radius::MD)
            .fill(color(p().bar))
            .border(1.0, color(p().line));
        sketch = match preset {
            Layout::TerminalOnly => sketch.child(block(0.0).grow(1.0).w_full()),
            Layout::Minimal => sketch.child(bar(6.0)).child(block(0.0).grow(1.0).w_full()),
            Layout::Balanced | Layout::Full => sketch
                .child(
                    row()
                        .w_full()
                        .grow(1.0)
                        .gap(4.0)
                        .child(block(28.0))
                        .child(block(0.0).grow(1.0))
                        .children((preset == Layout::Full).then(|| block(28.0))),
                )
                .child(bar(6.0)),
        };
        let title = row()
            .w_full()
            .center_y()
            .child(
                text(name)
                    .font(ui(font::BODY, 600.0))
                    .color(color(p().fg))
                    .max_lines(1)
                    .shrink()
                    .grow(1.0),
            )
            .children(on.then(|| icon(&icons::CHECK, 13.0).color(color(brand()))));
        let c = rune::col()
            .key(format!("preset-{}", preset.key()))
            .grow(1.0)
            .w(0.0)
            .padding(8.0)
            .gap(8.0)
            .radius(radius::MD)
            .a11y_selected(on)
            .label(name)
            .on_press(ask(Intent::SetLayout(preset)))
            .child(sketch)
            .child(
                rune::col()
                    .w_full()
                    .px(2.0)
                    .gap(1.0)
                    .child(title)
                    .child(hint(about).w_full().max_lines(2)),
            );
        if on {
            c.border(1.0, color(brand())).fill(color(p().hover))
        } else {
            c.border(1.0, color(p().line2)).hover(color(p().hover))
        }
    };
    let cards = row().w_full().gap(12.0).children(Layout::ALL.into_iter().map(card));
    let show = rune::col()
        .w_full()
        .child(switch_cap(
            Action::ToggleSidebar,
            "sidebar".into(),
            crate::t!("settings.sidebar"),
            Some(crate::t!("settings.sidebar.about")),
            s.sidebar,
            intent(Action::ToggleSidebar),
        ))
        .child(switch_cap(
            Action::StatusBar,
            Key::StatusBar.as_str().into(),
            crate::t!("settings.status-bar"),
            None,
            s.settings.status_bar,
            intent(Action::StatusBar),
        ))
        .child(switch(
            Key::PaneCaptions.as_str().into(),
            crate::t!("settings.pane-captions"),
            Some(crate::t!("settings.pane-captions.about")),
            s.settings.pane_captions,
            ask(Intent::Flip(Switch::PaneCaptions)),
        ))
        .child(switch_cap(
            Action::ContextPanel,
            Key::ContextPanel.as_str().into(),
            crate::t!("settings.context-panel"),
            Some(crate::t!("settings.context-panel.about")),
            s.settings.context_panel,
            intent(Action::ContextPanel),
        ))
        .child(switch(
            Key::GroupTabs.as_str().into(),
            crate::t!("settings.group-tabs"),
            Some(crate::t!("settings.group-tabs.about")),
            s.settings.group_tabs,
            ask(Intent::Flip(Switch::GroupTabs)),
        ));
    rune::col()
        .w_full()
        .child(group(crate::t!("settings.group.preset"), cards))
        .child(group(crate::t!("settings.group.show"), show))
        .children(window(s))
}

/// The Window group of the Layout page.
fn window(s: &State) -> Option<El> {
    let body = rune::col().w_full().child(switch(
        Key::HideWindowButtons.as_str().into(),
        crate::t!("settings.hide-window-buttons"),
        Some(crate::t!("settings.hide-window-buttons.about")),
        s.settings.hide_window_buttons,
        ask(Intent::Flip(Switch::HideWindowButtons)),
    ));
    Some(group(crate::t!("settings.group.window"), body))
}

fn terminal(s: &State) -> El {
    let rows = s.settings.scrollback;
    rune::col()
        .w_full()
        .gap(16.0)
        .child(
            rune::col()
                .w_full()
                .child(switch(
                    Key::SshTint.as_str().into(),
                    crate::t!("settings.ssh-tint"),
                    None,
                    s.settings.ssh_tint != Tint::Off,
                    ask(Intent::Flip(Switch::SshTint)),
                ))
                .child(switch(
                    Key::ShowIp.as_str().into(),
                    crate::t!("settings.show-ip"),
                    Some(crate::t!("settings.show-ip.about")),
                    s.settings.show_ip,
                    ask(Intent::Flip(Switch::ShowIp)),
                ))
                .child(switch(
                    Key::ShellIntegration.as_str().into(),
                    crate::t!("settings.shell-integration"),
                    Some(crate::t!("settings.shell-integration.about")),
                    s.settings.shell_integration,
                    ask(Intent::Flip(Switch::ShellIntegration)),
                )),
        )
        .child(group(
            crate::t!("settings.group.scrollback"),
            hint(&crate::t!(
                "settings.scrollback.hint",
                rows = thousands(rows),
                default = thousands(crate::settings::DEFAULT_SCROLLBACK),
            )),
        ))
}

/// `n` with a comma between each group of three digits: 10,000.
fn thousands(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// The bar's own switch, a preview of the bar at the page's width, then a switch per part in two
/// columns that mirror the bar, and the order in which parts leave a narrow window.
fn status_bar(s: &State) -> El {
    use crate::settings::Item;
    let items = s.settings.bar_items();
    let column = |left: bool| {
        let rows = Item::ALL.into_iter().filter(move |i| i.left() == left).map(|item| {
            let on = s.settings.status_items.shows(item);
            let (name, about) = item.label();
            row()
                .key(item.key())
                .w_full()
                .h(34.0)
                .gap(8.0)
                .center_y()
                .border_sides([0.0, 0.0, 1.0, 0.0], color(p().line))
                .role("switch")
                .checked(on)
                .label(name)
                .on_press(ask(Intent::Flip(Switch::Item(item))))
                .child(
                    icon(crate::chrome::statusbar::glyph(item), 14.0)
                        .color(color(p().faint))
                        .icon_stroke_scale(0.875),
                )
                .child(text(name).font(ui(font::BODY, 400.0)).color(color(p().fg)).max_lines(1))
                .child(
                    text(about)
                        .font(ui(font::LABEL, 400.0))
                        .color(color(p().faint))
                        .truncate()
                        .grow(1.0)
                        .shrink(),
                )
                .child(crate::chrome::controls::switch(on))
        });
        let (title, about) = if left {
            (
                crate::t!("settings.status.left"),
                crate::t!("settings.status.left.about"),
            )
        } else {
            (
                crate::t!("settings.status.right"),
                crate::t!("settings.status.right.about"),
            )
        };
        rune::col()
            .w(0.0)
            .grow(1.0)
            .child(row().h(28.0).gap(6.0).center_y().child(label(title)).child(hint(about)))
            .children(rows)
    };
    let preview = rune::col()
        .key("status-preview")
        .w_full()
        .mt(8.0)
        .radius(radius::MD)
        .border(1.0, color(p().line2))
        .clip_rounded(6.0)
        .child(
            el().w_full()
                .px(12.0)
                .py(6.0)
                .border_sides([0.0, 0.0, 1.0, 0.0], color(p().line))
                .child(hint(crate::t!("settings.status.preview"))),
        )
        .child(
            crate::chrome::statusbar::bar(s, items, PREVIEW_W, false)
                .w_full()
                .h(30.0)
                .px(8.0)
                .fill(color(p().bar)),
        );
    let minimal = (s.settings.layout == Layout::Minimal).then(|| hint(crate::t!("settings.status.minimal")).mt(8.0));
    rune::col()
        .w_full()
        .child(switch_cap(
            Action::StatusBar,
            Key::StatusBar.as_str().into(),
            crate::t!("settings.status.show"),
            None,
            s.settings.status_bar,
            intent(Action::StatusBar),
        ))
        .child(preview)
        .children(minimal)
        .child(
            row()
                .key("status-columns")
                .w_full()
                .pt(14.0)
                .gap(28.0)
                .child(column(true))
                .child(column(false)),
        )
        .child(hint(crate::t!("settings.status.order")).pt(16.0))
}

/// Room for the preview's parts: the page's width less the preview's padding.
const PREVIEW_W: f32 = W - NAV_W - 56.0 - 18.0 - 16.0;

/// A setting that is on or off, with a line under its name: its name and what it does, then a
/// switch.
pub(super) fn switch(
    key: String,
    name: &'static str,
    about: Option<&'static str>,
    on: bool,
    flip: impl Fn(&mut State, &mut rune::Tx) + 'static,
) -> El {
    switch_with(key, name, about, None, on, flip)
}

/// [`switch`] with the key cap of `action`'s shortcut, as bound now, left of the switch.
fn switch_cap(
    action: Action,
    key: String,
    name: &'static str,
    about: Option<&'static str>,
    on: bool,
    flip: impl Fn(&mut State, &mut rune::Tx) + 'static,
) -> El {
    let cap = crate::actions::ACTIONS
        .iter()
        .find(|e| e.action == action)
        .and_then(crate::keymap::chord)
        .map(|c| c.label());
    switch_with(key, name, about, cap, on, flip)
}

fn switch_with(
    key: String,
    name: &'static str,
    about: Option<&'static str>,
    cap: Option<String>,
    on: bool,
    flip: impl Fn(&mut State, &mut rune::Tx) + 'static,
) -> El {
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
                .child(text(name).font(ui(font::BODY, 400.0)).color(color(p().fg)))
                .children(about.map(|a| {
                    text(a)
                        .font(ui(font::LABEL, 400.0))
                        .color(color(p().faint))
                        .max_lines(2)
                })),
        )
        .children(cap.map(keycap))
        .child(crate::chrome::controls::switch(on))
}

/// Every action and its shortcut, from the same table the keys, the palette and the help
/// overlay read, grouped as the hub groups them.
fn shortcuts() -> El {
    rune::col()
        .key("shortcut-list")
        .w_full()
        .gap(12.0)
        .children(
            crate::chrome::hub::groups("")
                .into_iter()
                .map(|(c, rows)| crate::chrome::hub::group("shortcut-group", c, rows)),
        )
        .child(hint(crate::t!("settings.shortcuts.font-hint")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thousands_groups_digits() {
        assert_eq!(thousands(0), "0");
        assert_eq!(thousands(1000), "1,000");
        assert_eq!(thousands(10_000), "10,000");
        assert_eq!(thousands(1_234_567), "1,234,567");
    }

    #[test]
    fn new_configs_start_minimal() {
        let s = crate::settings::Settings::default();
        assert_eq!(s.layout, Layout::Minimal);
        assert!(!s.context_panel);
    }

    #[test]
    fn every_section_has_a_distinct_key() {
        let mut keys: Vec<&str> = Section::ALL.iter().map(|s| s.key()).collect();
        keys.dedup();
        assert_eq!(keys.len(), Section::ALL.len());
    }

    #[test]
    fn the_shortcuts_section_lists_every_action() {
        let mut s = crate::init();
        s.overlay = crate::app::Overlay::Settings;
        s.section = Section::Shortcuts;
        let mut rt = rune::Runtime::new(s, crate::view, (1200.0, 800.0), rune::Env::new(true, 1.0));
        rt.frame(0.0);
        for c in crate::actions::Category::ALL {
            let key = format!("shortcut-group-{}", c.key());
            assert!(rt.presented(&key).is_some(), "{key}");
        }
    }
}
