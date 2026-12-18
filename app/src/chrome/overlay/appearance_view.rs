//! The Appearance page of the settings: the mode as three window previews (System, Light,
//! Dark), the themes as cards that preview their palette in the current mode, then the font
//! as a list with each name in its own face, its size and ligatures with a live sample.

use rune::{El, el, icon, row, text};

use crate::State;
use crate::chrome::controls::CONTROL_H;
use crate::chrome::form::group;
use crate::chrome::{ask, icons, ui};
use crate::intent::{Intent, Switch};
use crate::theme::{Appearance, Font, Palette, Theme, color, p};

use super::settings_view::{stepper, track};

/// A mode tile's window preview.
const TILE_W: f32 = 112.0;
const TILE_H: f32 = 70.0;
/// The three mode tiles with their rings and gaps.
const MODES_W: f32 = 3.0 * (TILE_W + 2.0 * (RING + RING_GAP)) + 2.0 * 20.0;
/// The height of a theme card's preview.
const CARD_PREVIEW_H: f32 = 108.0;
/// The ring around a chosen tile or card, and the gap inside it.
const RING: f32 = 2.0;
const RING_GAP: f32 = 2.0;
/// Glyph samples, the same in every language: letters easy to confuse, and pairs that join.
const FONT_SAMPLE: &str = "Aa 0O 1lI {}";
const LIGATURE_SAMPLE: &str = "-> != >= =>";
/// A row in the font list and the rows under it.
const ROW_H: f32 = 40.0;

pub fn view(s: &State) -> El {
    rune::col()
        .w_full()
        .child(
            row()
                .w_full()
                .gap(20.0)
                .child(group(crate::t!("settings.group.mode"), modes(s)).w(MODES_W))
                .child(
                    group(crate::t!("settings.group.language"), row().child(languages(s)))
                        .w(0.0)
                        .grow(1.0),
                ),
        )
        .child(group(crate::t!("settings.group.theme"), themes(s)))
        .child(group(crate::t!("settings.group.font"), fonts(s)))
}

/// `body` in an accent ring while `on`; the ring's room is kept either way, so nothing moves.
fn ringed(body: El, on: bool, radius: f32) -> El {
    let r = el()
        .padding(RING + RING_GAP)
        .radius(radius + RING + RING_GAP)
        .child(body);
    if on { r.border(RING, color(p().accent)) } else { r }
}

/// A window of `pal` drawn small: title strip with its buttons, a sidebar, a few lines.
fn mini_window(pal: &Palette, w: f32, h: f32) -> El {
    let line = |w: f32, c| el().w(w).h(4.0).radius(2.0).fill(color(c));
    let dot = |c| el().w(5.0).h(5.0).radius(2.5).fill(color(c));
    let sidebar = rune::col()
        .w(30.0)
        .h_full()
        .pt(14.0)
        .px(5.0)
        .gap(5.0)
        .fill(color(pal.bar))
        .border_sides([0.0, 1.0, 0.0, 0.0], color(pal.line))
        .child(line(20.0, pal.dim))
        .child(el().w_full().h(6.0).radius(2.0).fill(color(pal.accent)))
        .child(line(16.0, pal.faint));
    let lights = row()
        .absolute(5.0, 5.0)
        .gap(3.0)
        .child(dot([0xff, 0x5f, 0x57]))
        .child(dot([0xfe, 0xbc, 0x2e]))
        .child(dot([0x28, 0xc8, 0x40]));
    let body = rune::col()
        .grow(1.0)
        .h_full()
        .pt(14.0)
        .px(7.0)
        .gap(5.0)
        .child(line(34.0, pal.ansi[2]))
        .child(line(52.0, pal.fg))
        .child(line(26.0, pal.dim));
    row()
        .w(w)
        .h(h)
        .radius(6.0)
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
                    .radius(6.0)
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
                    .font(ui(12.0, if on { 600.0 } else { 400.0 }))
                    .color(color(if on { p().fg } else { p().dim })),
            )
    };
    row()
        .key("appearance-modes")
        .gap(20.0)
        .children(Appearance::ALL.into_iter().map(tile))
}

/// A card per theme: its palette in the current mode behind a short shell session and its
/// sixteen colors, its name under it.
fn themes(s: &State) -> El {
    let light = crate::theme::light();
    let card = |t: Theme| {
        let on = s.settings.theme == t;
        let pal = t.palette(light);
        let mono = || crate::chrome::mono(11.0, 400.0);
        let span = |t: &'static str, c| text(t).font(mono()).color(color(c)).max_lines(1);
        let line = |parts: Vec<El>| row().children(parts);
        let swatches = |range: std::ops::Range<usize>| {
            row()
                .w_full()
                .gap(3.0)
                .children(range.map(|i| el().grow(1.0).w(0.0).h(7.0).radius(2.0).fill(color(pal.ansi[i]))))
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
            .child(el().w(10.0).h(10.0).radius(5.0).fill(color(pal.accent)))
            .child(
                text(t.label())
                    .font(ui(12.5, 600.0))
                    .color(color(pal.fg))
                    .max_lines(1)
                    .grow(1.0)
                    .shrink(),
            )
            .children(on.then(|| icon(&icons::CIRCLE_CHECK, 15.0).color(color(p().accent))));
        let body = rune::col()
            .w_full()
            .radius(8.0)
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

/// The terminal's style for `font` at `size`, ligatures as `ligatures` says.
fn face(font: Font, size: f32, ligatures: bool) -> rune::TextStyle {
    rune::TextStyle::new(size, 400.0)
        .family(rune::Family::Named(font.families()))
        .features(if ligatures {
            "'calt' 1, 'liga' 1"
        } else {
            "'calt' 0, 'liga' 0, 'clig' 0"
        })
}

/// A row of the font group: a hairline over it, `name` and an optional line under it on the
/// left, `end` on the right.
fn setting_row(key: &str, name: &'static str, about: Option<&'static str>, end: El) -> El {
    row()
        .key(key.to_string())
        .w_full()
        .min_h(ROW_H + 4.0)
        .py(4.0)
        .gap(12.0)
        .center_y()
        .border_sides([1.0, 0.0, 0.0, 0.0], color(p().line))
        .child(
            rune::col()
                .grow(1.0)
                .shrink()
                .child(text(name).font(ui(13.0, 400.0)).color(color(p().fg)))
                .children(about.map(|a| text(a).font(ui(12.0, 400.0)).color(color(p().faint)).max_lines(2))),
        )
        .child(end)
}

/// The interface language as a segmented control, as the kit draws one.
fn languages(s: &State) -> El {
    use crate::chrome::controls::{LABEL, RADIUS, SEGMENT_INSET};
    let segment = |l: crate::i18n::Language| {
        let on = s.settings.language == l;
        let seg = row()
            .key(format!("language-{}", l.key()))
            .h(CONTROL_H - SEGMENT_INSET * 2.0)
            .px(8.0)
            .center()
            .radius(RADIUS - SEGMENT_INSET)
            .role("radio")
            .a11y_selected(on)
            .label(l.label())
            .on_press(ask(Intent::SetLanguage(l)))
            .child(
                text(l.label())
                    .font(ui(LABEL, if on { 500.0 } else { 400.0 }))
                    .color(color(if on { p().fg } else { p().dim }))
                    .max_lines(1),
            );
        if on {
            seg.fill(color(p().raised))
        } else {
            seg.hover(color(p().hover))
        }
    };
    row()
        .key("language")
        .h(CONTROL_H)
        .padding(SEGMENT_INSET)
        .gap(2.0)
        .center_y()
        .radius(RADIUS)
        .fill(color(p().bg))
        .border(1.0, color(p().line))
        .children(crate::i18n::Language::ALL.into_iter().map(segment))
}

/// The fonts as a list, each name in its own face; then the size and ligatures.
fn fonts(s: &State) -> El {
    let set = &s.settings;
    let font_row = |f: Font| {
        let on = set.font == f;
        let r = row()
            .key(format!("font-{}", f.key()))
            .w_full()
            .h(ROW_H)
            .px(12.0)
            .gap(10.0)
            .center_y()
            .role("radio")
            .a11y_selected(on)
            .label(f.label())
            .on_press(ask(Intent::SetFont(f)))
            .child(
                text(f.label())
                    .font(face(f, 13.0, true))
                    .color(color(p().fg))
                    .max_lines(1)
                    .grow(1.0)
                    .shrink(),
            )
            .child(
                text(FONT_SAMPLE)
                    .font(face(f, 12.0, true))
                    .color(color(p().faint))
                    .max_lines(1),
            )
            .child(
                el().w(16.0)
                    .h(16.0)
                    .center()
                    .children(on.then(|| icon(&icons::CHECK, 14.0).color(color(p().accent)))),
            );
        if on {
            r.fill(color(p().hover))
        } else {
            r.hover(color(p().hover))
        }
    };
    let list = rune::col()
        .key("font-list")
        .w_full()
        .radius(8.0)
        .clip_rounded(8.0)
        .border(1.0, color(p().line2))
        .children(Font::ALL.into_iter().enumerate().map(|(i, f)| {
            let r = font_row(f);
            if i == 0 {
                r
            } else {
                r.border_sides([1.0, 0.0, 0.0, 0.0], color(p().line))
            }
        }));
    let size = setting_row(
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
        .radius(6.0)
        .fill(color(p().bar))
        .border(1.0, color(p().line))
        .child(
            text(LIGATURE_SAMPLE)
                .key("ligatures-sample")
                .font(face(set.font, 13.0, set.ligatures))
                .color(color(p().fg))
                .max_lines(1),
        );
    let ligatures = setting_row(
        "ligatures",
        crate::t!("settings.ligatures"),
        Some(crate::t!("settings.ligatures.about")),
        row().gap(12.0).center_y().child(sample).child(track(set.ligatures)),
    )
    .role("switch")
    .checked(set.ligatures)
    .label(crate::t!("settings.ligatures"))
    .on_press(ask(Intent::Flip(Switch::Ligatures)));
    rune::col()
        .w_full()
        .child(list)
        .child(el().h(10.0))
        .child(size)
        .child(ligatures)
}
