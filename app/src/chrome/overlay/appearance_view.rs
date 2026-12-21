//! The Appearance page of the settings, four sections one under the other: the mode as three
//! window previews (System, Light, Dark), the themes as cards that preview their palette in the
//! current mode, the text (the font as a list with each name in its own face, its size, and
//! ligatures with a live sample), and the window (its opacity, the blur behind it and the
//! translucent bars).

use crate::chrome::tokens::{font, radius};
use rune::{El, el, icon, row, text};

use crate::State;
use crate::chrome::controls::{CONTROL_H, slider, switch};
use crate::chrome::form::{SECTION_GAP, field, hint, inset, section, setting, switch_setting};
use crate::chrome::{ask, icons, ui};
use crate::intent::{Intent, Switch};
use crate::theme::{Appearance, Palette, Theme, color, p};

use super::settings_view::stepper;

/// A mode tile's window preview.
const TILE_W: f32 = 72.0;
const TILE_H: f32 = 45.0;
/// The height of a theme card's preview.
const CARD_PREVIEW_H: f32 = 108.0;
/// The ring around a chosen tile or card, and the gap inside it.
const RING: f32 = 2.0;
const RING_GAP: f32 = 2.0;
/// Glyph samples, the same in every language: letters easy to confuse, and pairs that join.
const FONT_SAMPLE: &str = "Aa 0O 1lI {}";
const LIGATURE_SAMPLE: &str = "-> != >= =>";
/// A row in the font list and the rows under it.
const ROW_H: f32 = 44.0;
/// How many fonts the list shows before it scrolls.
const FONT_ROWS: usize = 6;

pub fn view(s: &State) -> El {
    rune::col()
        .w_full()
        .pt(8.0)
        .pb(8.0)
        .gap(SECTION_GAP)
        .child(section("mode", crate::t!("settings.group.mode"), modes(s)))
        .child(section("theme", crate::t!("settings.group.theme"), themes(s)))
        .child(section("text", crate::t!("settings.group.text"), fonts(s)))
        .child(section("window", crate::t!("settings.group.window"), window(s)))
}

/// `body` in a ring of the chrome's blue while `on`; the ring's room is kept either way, so
/// nothing moves.
fn ringed(body: El, on: bool, radius: f32) -> El {
    let r = el()
        .padding(RING + RING_GAP)
        .radius(radius + RING + RING_GAP)
        .child(body);
    if on {
        r.border(RING, color(crate::theme::chrome().brand))
    } else {
        r
    }
}

/// A window of `pal` drawn small: title strip with its buttons, a sidebar, a few lines; its
/// parts scale with `w` (112 points wide at full size).
fn mini_window(pal: &Palette, w: f32, h: f32) -> El {
    let k = w / 112.0;
    let line = |w: f32, c| el().w(w * k).h(4.0 * k).radius(2.0 * k).fill(color(c));
    let dot = |c| el().w(5.0 * k).h(5.0 * k).radius(2.5 * k).fill(color(c));
    let sidebar = rune::col()
        .w(30.0 * k)
        .h_full()
        .pt(14.0 * k)
        .px(5.0 * k)
        .gap(5.0 * k)
        .fill(color(pal.bar))
        .border_sides([0.0, 1.0, 0.0, 0.0], color(pal.line))
        .child(line(20.0, pal.dim))
        .child(el().w_full().h(6.0 * k).radius(2.0 * k).fill(color(pal.accent)))
        .child(line(16.0, pal.faint));
    let lights = row()
        .absolute(5.0 * k, 5.0 * k)
        .gap(3.0 * k)
        .child(dot([0xff, 0x5f, 0x57]))
        .child(dot([0xfe, 0xbc, 0x2e]))
        .child(dot([0x28, 0xc8, 0x40]));
    let body = rune::col()
        .grow(1.0)
        .h_full()
        .pt(14.0 * k)
        .px(7.0 * k)
        .gap(5.0 * k)
        .child(line(34.0, pal.ansi[2]))
        .child(line(52.0, pal.fg))
        .child(line(26.0, pal.dim));
    row()
        .w(w)
        .h(h)
        .radius(radius::MD)
        .clip_rounded(6.0)
        .fill(color(pal.bg))
        .border(1.0, color(pal.line2))
        .child(sidebar)
        .child(body)
        .child(lights)
}

/// System, Light and Dark as macOS shows them: a window in each, System split down the middle.
fn modes(s: &State) -> El {
    let theme = s.settings.theme;
    let (light, dark) = (theme.palette(true), theme.palette(false));
    let tile = |a: Appearance| {
        let on = s.settings.appearance == a;
        let preview = match a {
            Appearance::Light => mini_window(light, TILE_W, TILE_H),
            Appearance::Dark => mini_window(dark, TILE_W, TILE_H),
            Appearance::System => {
                let half = |pal: &Palette, right: bool| {
                    let inner = mini_window(pal, TILE_W, TILE_H);
                    el().w(TILE_W / 2.0).h(TILE_H).clip_rounded(0.0).child(if right {
                        inner.ml(-TILE_W / 2.0)
                    } else {
                        inner
                    })
                };
                row()
                    .w(TILE_W)
                    .h(TILE_H)
                    .radius(radius::MD)
                    .clip_rounded(6.0)
                    .child(half(light, false))
                    .child(half(dark, true))
            }
        };
        rune::col()
            .key(format!("appearance-{}", a.key()))
            .gap(6.0)
            .center()
            .role("radio")
            .a11y_selected(on)
            .label(a.label())
            .on_press(ask(Intent::SetAppearance(a)))
            .child(ringed(preview, on, 6.0))
            .child(
                text(a.label())
                    .font(ui(font::CAPTION, if on { 600.0 } else { 400.0 }))
                    .color(color(if on { p().fg } else { p().dim })),
            )
    };
    row()
        .key("appearance-modes")
        .gap(16.0)
        .children(Appearance::ALL.into_iter().map(tile))
}

/// A card per theme: its palette in the current mode behind a short shell session and its
/// sixteen colors, its name under it.
fn themes(s: &State) -> El {
    let light = crate::theme::light();
    let card = |t: Theme| {
        let on = s.settings.theme == t;
        let pal = t.palette(light);
        let mono = || crate::chrome::mono(font::CAPTION, 400.0);
        let span = |t: &'static str, c| text(t).font(mono()).color(color(c)).max_lines(1);
        let line = |parts: Vec<El>| row().children(parts);
        let swatches = |range: std::ops::Range<usize>| {
            row()
                .w_full()
                .gap(3.0)
                .children(range.map(|i| el().grow(1.0).w(0.0).h(7.0).radius(radius::SM).fill(color(pal.ansi[i]))))
        };
        let preview = rune::col()
            .w_full()
            .h(CARD_PREVIEW_H)
            .px(12.0)
            .pt(10.0)
            .pb(10.0)
            .gap(2.0)
            .fill(color(pal.bg))
            .child(line(vec![span("~/code ", pal.ansi[4]), span("main", pal.ansi[5])]))
            .child(line(vec![span("$ ", pal.ansi[2]), span("cargo test", pal.fg)]))
            .child(line(vec![span("ok ", pal.ansi[2]), span("12 passed", pal.dim)]))
            .child(line(vec![span("err ", pal.ansi[1]), span("1 failed", pal.fg)]))
            .child(el().grow(1.0))
            .child(swatches(0..8))
            .child(swatches(8..16).mt(1.0));
        let footer = row()
            .w_full()
            .h(34.0)
            .px(12.0)
            .gap(8.0)
            .center_y()
            .fill(color(pal.bar))
            .border_sides([1.0, 0.0, 0.0, 0.0], color(pal.line))
            .child(el().w(10.0).h(10.0).radius(radius::pill(10.0)).fill(color(pal.accent)))
            .child(
                text(t.label())
                    .font(ui(font::LABEL, 600.0))
                    .color(color(pal.fg))
                    .max_lines(1)
                    .grow(1.0)
                    .shrink(),
            )
            .children(on.then(|| icon(&icons::CIRCLE_CHECK, 15.0).color(color(crate::theme::chrome().brand))));
        let body = rune::col()
            .w_full()
            .radius(radius::MD)
            .clip_rounded(8.0)
            .border(1.0, color(pal.line2))
            .child(preview)
            .child(footer);
        ringed(body, on, 8.0)
            .key(format!("theme-{}", t.key()))
            .w(0.0)
            .grow(1.0)
            .role("radio")
            .a11y_selected(on)
            .label(t.label())
            .on_press(ask(Intent::SetTheme(t)))
    };
    row()
        .key("theme-cards")
        .w_full()
        .gap(8.0)
        .children(Theme::ALL.into_iter().map(card))
}

/// The terminal's style for the `family` at `size`, ligatures as `ligatures` says.
fn face(family: &str, size: f32, ligatures: bool) -> rune::TextStyle {
    rune::TextStyle::new(size, 400.0)
        .family(rune::Family::Named(crate::theme::families_for(family)))
        .features(if ligatures {
            "'calt' 1, 'liga' 1"
        } else {
            "'calt' 0, 'liga' 0, 'clig' 0"
        })
}

/// The installed monospaced fonts as a searchable list, each name and a sample line in its own
/// face; then the size and ligatures.
fn fonts(s: &State) -> El {
    let set = &s.settings;
    let font_row = |(i, f): (usize, String)| {
        let on = set.font_family == f;
        let r = row()
            .key(format!("font-{i}"))
            .w_full()
            .h(ROW_H)
            .px(crate::chrome::form::ROW_INSET)
            .gap(10.0)
            .center_y()
            .role("radio")
            .a11y_selected(on)
            .label(f.clone())
            .child(
                text(f.clone())
                    .font(face(&f, 13.0, true))
                    .color(color(p().fg))
                    .max_lines(1)
                    .grow(1.0)
                    .shrink(),
            )
            .child(
                text(FONT_SAMPLE)
                    .font(face(&f, 12.0, true))
                    .color(color(p().faint))
                    .max_lines(1),
            )
            .child(
                el().w(16.0)
                    .h(16.0)
                    .center()
                    .children(on.then(|| icon(&icons::CHECK, 14.0).color(color(crate::theme::chrome().brand)))),
            )
            .on_press(ask(Intent::SetFont(f)));
        if on { r } else { r.hover(color(p().hover)) }
    };
    let offered = s.fonts.offered(&set.font_family);
    let first = offered.first().cloned().unwrap_or_else(|| set.font_family.clone());
    let search = field(
        "font-search",
        crate::t!("settings.font.search"),
        &s.fonts.query,
        |s| &mut s.fonts.query,
        Intent::SetFont(first),
    );
    let count = offered.len();
    let mut list = inset("font-list", offered.into_iter().enumerate().map(font_row));
    if count == 0 {
        list = inset(
            "font-list",
            [hint(crate::t!("settings.font.none"))
                .px(crate::chrome::form::ROW_INSET)
                .py(12.0)],
        );
    } else if count > FONT_ROWS {
        list = list
            .h(FONT_ROWS as f32 * ROW_H + ROW_H / 2.0)
            .scroll(rune::ScrollSpec::default());
    }
    let status = s
        .fonts
        .loading()
        .then(|| hint(crate::t!("settings.font.loading")).key("font-loading"));
    let size = setting(
        "font-size-row",
        crate::t!("settings.font-size.name"),
        Some(crate::t!("settings.font-size.hint")),
        stepper(
            "font-size",
            crate::t!("settings.font-size", size = set.font_size.round() as u32),
            Intent::StepFontSize(-1),
            Intent::StepFontSize(1),
        ),
    );
    let sample = el()
        .h(CONTROL_H)
        .px(10.0)
        .center()
        .radius(radius::MD)
        .fill(color(p().bg))
        .border(1.0, color(p().line))
        .child(
            text(LIGATURE_SAMPLE)
                .key("ligatures-sample")
                .font(face(&set.font_family, 13.0, set.ligatures))
                .color(color(p().fg))
                .max_lines(1),
        );
    let ligatures = setting(
        "ligatures",
        crate::t!("settings.ligatures"),
        Some(crate::t!("settings.ligatures.about")),
        row().gap(12.0).center_y().child(sample).child(switch(set.ligatures)),
    )
    .role("switch")
    .checked(set.ligatures)
    .label(crate::t!("settings.ligatures"))
    .on_press(ask(Intent::Flip(Switch::Ligatures)));
    rune::col()
        .w_full()
        .gap(10.0)
        .child(search)
        .child(list)
        .children(status)
        .child(inset("font-options", [size, ligatures]))
}

/// The window's opacity as a slider from 50 to 100%, the blur behind it (which does nothing
/// while the window is opaque), and the translucent sidebar and bars.
fn window(s: &State) -> El {
    let set = &s.settings;
    let percent = (set.opacity * 100.0).round() as u8;
    let slider = slider(
        "opacity",
        crate::t!("settings.opacity"),
        (set.opacity - 0.5) / 0.5,
        |s: &mut State, v: f32, tx: &mut rune::Tx| {
            let percent = (50.0 + v * 50.0).round() as u8;
            crate::intent::Intents::ask(s, Intent::SetOpacity(percent), tx);
        },
        |s: &mut State, by: i32, tx: &mut rune::Tx| {
            crate::intent::Intents::ask(s, Intent::StepOpacity(by.clamp(-50, 50) as i8), tx);
        },
    );
    let value = text(crate::t!("settings.opacity.value", percent = percent))
        .key("opacity-value")
        .font(crate::chrome::mono(font::LABEL, 400.0))
        .color(color(p().dim))
        .max_lines(1);
    let opacity = setting(
        "opacity-row",
        crate::t!("settings.opacity"),
        Some(crate::t!("settings.opacity.about")),
        row()
            .gap(12.0)
            .center_y()
            .child(slider)
            .child(el().w(40.0).child(value)),
    );
    let opaque = set.opacity >= 1.0;
    let blur = switch_setting(
        "blur",
        crate::t!("settings.blur"),
        Some(crate::t!("settings.blur.about")),
        set.blur,
        Intent::Flip(Switch::Blur),
    )
    .disabled(opaque)
    .opacity(if opaque { 0.5 } else { 1.0 });
    let translucent = switch_setting(
        "translucent-chrome",
        crate::t!("settings.translucent-chrome"),
        Some(crate::t!("settings.translucent-chrome.about")),
        set.translucent_chrome,
        Intent::Flip(Switch::TranslucentChrome),
    );
    inset("window-group", [opacity, blur, translucent])
}
