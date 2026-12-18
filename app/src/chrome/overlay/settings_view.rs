//! The settings modal (⌘, or the gear in the sidebar): 920 × 680, sections down the left on the
//! chrome's background with the config file's path at the bottom, the chosen one on the right.
//! Every change applies at once and is written to the config file. Escape, the close button or a
//! click outside closes it, and the keyboard goes back to the terminal.

use rune::{El, Icon, el, icon, row, text};

use crate::State;
use crate::actions::Action;
use crate::chrome::controls::keycap;
use crate::chrome::form::{group, hint, label};
use crate::chrome::{ask, icons, intent, mono, ui};
use crate::intent::{Intent, Switch};
use crate::settings::{Layout, Tint};
use crate::theme::{Appearance, Font, Rgb, Theme, color, p};

pub const W: f32 = 920.0;
const H: f32 = 680.0;
const NAV_W: f32 = 216.0;

/// A page of the settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Section {
    #[default]
    Layout,
    Appearance,
    Terminal,
    StatusBar,
    Shortcuts,
    SshHosts,
    Passwords,
}

impl Section {
    pub const ALL: [Section; 7] = [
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
        let ink = if on { p().fg } else { p().dim };
        let item = row()
            .key(format!("settings-nav-{}", section.key()))
            .h(32.0)
            .px(10.0)
            .gap(10.0)
            .radius(6.0)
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
                    .font(ui(13.0, if on { 500.0 } else { 400.0 }))
                    .color(color(ink)),
            );
        if on {
            item.fill(color(p().raised))
        } else {
            item.hover(color(p().hover))
        }
    });
    let saved = rune::col()
        .px(10.0)
        .gap(2.0)
        .child(
            text(crate::t!("settings.saved-to"))
                .font(ui(12.0, 400.0))
                .color(color(p().faint)),
        )
        .child(
            text("~/.config/lena/config")
                .font(mono(11.5, 400.0))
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
                    .font(ui(12.0, 600.0))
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
        .radius(6.0)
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
                .font(ui(17.0, 600.0))
                .color(color(p().fg))
                .grow(1.0),
        )
        .child(close_button.mr(-12.0));
    let body = match s.section {
        Section::Layout => layout(s),
        Section::Appearance => appearance(s),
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
        .child(
            rune::col()
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(rune::ScrollSpec::default())
                .child(body.key(format!("section-{}", s.section.key()))),
        );
    let panel = row()
        .key("settings-dialog")
        .w(W)
        .h(H)
        .max_w_frac(1.0)
        .max_h_frac(1.0)
        .radius(12.0)
        .clip_rounded(12.0)
        .fill(color(p().bg))
        .border(1.0, color(p().line2))
        .role("dialog")
        .label(crate::t!("settings.title"))
        .modal_tx(true, close)
        .child(nav)
        .child(content);
    Some(
        el().key("settings-scrim")
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .center()
            // Clear of the window buttons' strip in a small window.
            .pt(crate::chrome::TOP + 6.0)
            .pb(24.0)
            .px(24.0)
            .fill(rune::Color::srgb_u8(0x08, 0x09, 0x0a).alpha(if p().light { 0.3 } else { 0.62 }))
            .child(panel),
    )
}

/// A choice among several: filled with a ring while chosen.
fn chip(key: String, body: El, on: bool) -> El {
    let c = row()
        .key(key)
        .h(32.0)
        .px(11.0)
        .gap(8.0)
        .radius(6.0)
        .center_y()
        .a11y_selected(on)
        .child(body);
    if on {
        c.fill(color(p().hover)).border(1.0, color(p().accent))
    } else {
        c.border(1.0, color(p().line2)).hover(color(p().hover))
    }
}

/// A number with buttons to step it down and up.
fn stepper(key: &'static str, value: String, down: Intent, up: Intent) -> El {
    let button = |k: String, glyph: &'static Icon, name: &'static str, f: Intent| {
        el().key(k)
            .w(28.0)
            .h(26.0)
            .radius(5.0)
            .center()
            .hover(color(p().hover))
            .label(name)
            .on_press(ask(f))
            .child(icon(glyph, 12.0).color(color(p().dim)))
    };
    row()
        .key(key)
        .h(28.0)
        .gap(2.0)
        .radius(6.0)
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
                .child(text(value).font(mono(12.0, 400.0)).color(color(p().fg))),
        )
        .child(button(
            format!("{key}-up"),
            &icons::PLUS,
            crate::t!("settings.increase"),
            up,
        ))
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
        let ink = if on { p().line2 } else { p().raised };
        let block = |w: f32| el().w(w).h_full().radius(3.0).fill(color(ink));
        let bar = |h: f32| el().w_full().h(h).radius(3.0).fill(color(ink));
        let mut sketch = rune::col()
            .w_full()
            .h(78.0)
            .padding(6.0)
            .gap(4.0)
            .radius(6.0)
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
                    .font(ui(13.0, 600.0))
                    .color(color(p().fg))
                    .max_lines(1)
                    .shrink()
                    .grow(1.0),
            )
            .children(on.then(|| icon(&icons::CHECK, 13.0).color(color(p().accent))));
        let c = rune::col()
            .key(format!("preset-{}", preset.key()))
            .grow(1.0)
            .w(0.0)
            .padding(8.0)
            .gap(8.0)
            .radius(8.0)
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
            c.border(1.0, color(p().accent)).fill(color(p().hover))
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
            "status-bar".into(),
            crate::t!("settings.status-bar"),
            None,
            s.settings.status_bar,
            intent(Action::StatusBar),
        ))
        .child(switch(
            "pane-captions".into(),
            crate::t!("settings.pane-captions"),
            Some(crate::t!("settings.pane-captions.about")),
            s.settings.pane_captions,
            ask(Intent::Flip(Switch::PaneCaptions)),
        ))
        .child(switch_cap(
            Action::ContextPanel,
            "context-panel".into(),
            crate::t!("settings.context-panel"),
            Some(crate::t!("settings.context-panel.about")),
            s.settings.context_panel,
            intent(Action::ContextPanel),
        ))
        .child(switch(
            "group-tabs".into(),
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
    let body = rune::col()
        .w_full()
        .child(switch(
            "translucent-chrome".into(),
            crate::t!("settings.translucent-chrome"),
            Some(crate::t!("settings.translucent-chrome.about")),
            s.settings.translucent_chrome,
            ask(Intent::Flip(Switch::TranslucentChrome)),
        ))
        .child(switch(
            "hide-window-buttons".into(),
            crate::t!("settings.hide-window-buttons"),
            Some(crate::t!("settings.hide-window-buttons.about")),
            s.settings.hide_window_buttons,
            ask(Intent::Flip(Switch::HideWindowButtons)),
        ));
    Some(group(crate::t!("settings.group.window"), body))
}

/// A theme's swatch: its background with its text, red and blue.
fn swatch(t: Theme) -> El {
    let pal = t.palette(crate::theme::light());
    let dot = |c: Rgb| el().w(10.0).h(10.0).radius(5.0).fill(color(c));
    row()
        .w(54.0)
        .h(18.0)
        .px(5.0)
        .gap(4.0)
        .radius(4.0)
        .center_y()
        .fill(color(pal.bg))
        .border(1.0, color(pal.line2))
        .child(dot(pal.fg))
        .child(dot(pal.ansi[1]))
        .child(dot(pal.accent))
}

/// Theme, font and size, ligatures, and the opacity of a translucent window.
fn appearance(s: &State) -> El {
    let themes = row().w_full().gap(8.0).children(Theme::ALL.into_iter().map(|t| {
        let on = s.settings.theme == t;
        chip(
            format!("theme-{}", t.key()),
            row()
                .gap(8.0)
                .center_y()
                .child(swatch(t))
                .child(text(t.label()).font(ui(13.0, 400.0)).color(color(p().fg))),
            on,
        )
        .label(t.label())
        .on_press(ask(Intent::SetTheme(t)))
    }));
    let modes = row().gap(8.0).children(Appearance::ALL.into_iter().map(|a| {
        let on = s.settings.appearance == a;
        chip(
            format!("appearance-{}", a.key()),
            text(a.label()).font(ui(13.0, 400.0)).color(color(p().fg)),
            on,
        )
        .label(a.label())
        .on_press(ask(Intent::SetAppearance(a)))
    }));
    let languages = row().gap(8.0).children(crate::i18n::Language::ALL.into_iter().map(|l| {
        let on = s.settings.language == l;
        chip(
            format!("language-{}", l.key()),
            text(l.label()).font(ui(13.0, 400.0)).color(color(p().fg)),
            on,
        )
        .label(l.label())
        .on_press(ask(Intent::SetLanguage(l)))
    }));
    let fonts = row().gap(8.0).children(Font::ALL.into_iter().map(|f| {
        let on = s.settings.font == f;
        chip(
            format!("font-{}", f.key()),
            text(f.label())
                .font(
                    rune::TextStyle::new(12.5, if on { 600.0 } else { 400.0 }).family(rune::Family::Named(match f {
                        Font::JetBrainsMono => "JetBrains Mono",
                        Font::Menlo => "Menlo",
                        Font::SfMono => "SF Mono, Menlo",
                    })),
                )
                .color(color(p().fg)),
            on,
        )
        .label(f.label())
        .on_press(ask(Intent::SetFont(f)))
    }));
    let size = crate::t!("settings.font-size", size = s.settings.font_size.round() as u32);
    let family = row()
        .w_full()
        .gap(8.0)
        .center_y()
        .child(fonts)
        .child(el().grow(1.0))
        .child(stepper(
            "font-size",
            size,
            Intent::StepFontSize(-1),
            Intent::StepFontSize(1),
        ));
    rune::col()
        .w_full()
        .child(group(crate::t!("settings.group.mode"), modes))
        .child(group(crate::t!("settings.group.language"), languages))
        .child(group(crate::t!("settings.group.theme"), themes))
        .child(group(crate::t!("settings.group.font"), family))
        .child(
            rune::col()
                .w_full()
                .pt(12.0)
                .child(hint(crate::t!("settings.font-size.hint")))
                .child(el().h(8.0))
                .child(switch(
                    "ligatures".into(),
                    crate::t!("settings.ligatures"),
                    Some(crate::t!("settings.ligatures.about")),
                    s.settings.ligatures,
                    ask(Intent::Flip(Switch::Ligatures)),
                )),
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
                .child(switch(
                    "ssh-tint".into(),
                    crate::t!("settings.ssh-tint"),
                    None,
                    s.settings.ssh_tint != Tint::Off,
                    ask(Intent::Flip(Switch::SshTint)),
                ))
                .child(switch(
                    "show-ip".into(),
                    crate::t!("settings.show-ip"),
                    Some(crate::t!("settings.show-ip.about")),
                    s.settings.show_ip,
                    ask(Intent::Flip(Switch::ShowIp)),
                ))
                .child(switch(
                    "shell-integration".into(),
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
                .child(text(name).font(ui(13.0, 400.0)).color(color(p().fg)).max_lines(1))
                .child(
                    text(about)
                        .font(ui(12.0, 400.0))
                        .color(color(p().faint))
                        .truncate()
                        .grow(1.0)
                        .shrink(),
                )
                .child(track(on))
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
        .radius(6.0)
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
            crate::chrome::statusbar::bar(s, items, PREVIEW_W, true)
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
            "status-bar".into(),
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

/// A switch's track and knob, on or off.
fn track(on: bool) -> El {
    let knob = el()
        .w(14.0)
        .h(14.0)
        .radius(7.0)
        .fill(color(if on { p().bar } else { p().dim }));
    row()
        .w(34.0)
        .h(20.0)
        .padding(2.0)
        .radius(10.0)
        .fill(color(if on { p().accent } else { p().raised }))
        .border(1.0, color(if on { p().accent } else { p().line2 }))
        .center_y()
        .children(on.then(|| el().grow(1.0)))
        .child(knob)
}

/// A setting that is on or off, with a line under its name: its name and what it does, then a
/// switch.
fn switch(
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
                .child(text(name).font(ui(13.0, 400.0)).color(color(p().fg)))
                .children(about.map(|a| text(a).font(ui(12.0, 400.0)).color(color(p().faint)).max_lines(2))),
        )
        .children(cap.map(keycap))
        .child(track(on))
}

/// Every action and its shortcut, from the same table the keys, the palette and the help
/// overlay read, grouped as the help overlay groups them.
fn shortcuts() -> El {
    rune::col()
        .key("shortcut-list")
        .w_full()
        .gap(12.0)
        .children(
            crate::chrome::help::groups("")
                .into_iter()
                .map(|(c, rows)| crate::chrome::help::group("shortcut-group", c, rows)),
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
    fn new_configs_start_balanced() {
        let s = crate::settings::Settings::default();
        assert_eq!(s.layout, Layout::Balanced);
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
        s.modal = true;
        s.section = Section::Shortcuts;
        let mut rt = rune::Runtime::new(s, crate::view, (1200.0, 800.0), rune::Env::new(true, 1.0));
        rt.frame(0.0);
        for c in crate::actions::Category::ALL {
            let key = format!("shortcut-group-{}", c.key());
            assert!(rt.presented(&key).is_some(), "{key}");
        }
    }
}
