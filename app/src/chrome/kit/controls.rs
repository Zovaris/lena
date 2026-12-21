//! The chrome's small controls, so every button, segmented control, keycap and field has the
//! same height, radius and label placement wherever it is drawn: a label is centered on both
//! axes, a keycap sits on the label's middle, and a field is as tall as a button beside it.

use crate::chrome::tokens::{font, radius};
use rune::{El, Icon, el, icon, row, text};

use crate::chrome::{mono, ui};
use crate::theme::{color, p};

/// The height of a button, a segmented control and a one-line field.
pub const CONTROL_H: f32 = 26.0;
/// The corner radius they share; a segment inside a segmented control is inset by
/// [`SEGMENT_INSET`] and rounded by the difference, so the two curves stay parallel.
pub const RADIUS: f32 = crate::chrome::tokens::radius::MD;
pub const SEGMENT_INSET: f32 = 2.0;
/// A keycap's height inside a control.
pub const KEYCAP_H: f32 = 16.0;
/// The label's size in a control.
pub const LABEL: f32 = crate::chrome::tokens::font::LABEL;

/// How a button stands out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    /// The one action the view suggests: filled with the chrome's blue.
    Primary,
    /// Any other action: a hairline.
    Secondary,
}

/// A button: an optional icon, a label, an optional keycap, all centered in a
/// [`CONTROL_H`]-high box. Build with [`button`], then add a press handler to the result.
#[derive(Debug, Clone)]
pub struct Button {
    key: String,
    label: String,
    tone: Tone,
    glyph: Option<&'static Icon>,
    keycap: Option<String>,
    disabled: bool,
    grow: bool,
}

/// A secondary button keyed `key` that says `label`.
pub fn button(key: impl Into<String>, label: impl Into<String>) -> Button {
    Button {
        key: key.into(),
        label: label.into(),
        tone: Tone::Secondary,
        glyph: None,
        keycap: None,
        disabled: false,
        grow: false,
    }
}

impl Button {
    pub fn primary(mut self) -> Self {
        self.tone = Tone::Primary;
        self
    }

    pub fn icon(mut self, glyph: &'static Icon) -> Self {
        self.glyph = Some(glyph);
        self
    }

    pub fn keycap(mut self, k: impl Into<String>) -> Self {
        self.keycap = Some(k.into());
        self
    }

    /// Dimmed and announced as unavailable; it still takes the press handler given, so the
    /// caller can say why it does nothing.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Takes the room left in its row, its content still centered.
    pub fn grow(mut self) -> Self {
        self.grow = true;
        self
    }

    pub fn build(self) -> El {
        let pal = p();
        let primary = self.tone == Tone::Primary && !self.disabled;
        let ink = match () {
            _ if self.disabled => pal.faint,
            _ if primary => crate::theme::chrome().knob,
            _ => pal.fg,
        };
        let label_key = format!("{}-label", self.key);
        let mut b = row()
            .key(self.key)
            .h(CONTROL_H)
            .px(10.0)
            .gap(6.0)
            .center()
            .radius(RADIUS)
            .role("button")
            .label(self.label.clone())
            .disabled(self.disabled)
            .children(
                self.glyph
                    .map(|g| icon(g, 13.0).color(color(ink)).icon_stroke_scale(0.875)),
            )
            .child(
                text(self.label)
                    .key(label_key)
                    .font(ui(LABEL, 500.0))
                    .color(color(ink))
                    .max_lines(1),
            )
            .children(self.keycap.map(|k| keycap_on(k, primary)));
        if self.grow {
            b = b.grow(1.0);
        }
        if primary {
            b.fill(color(crate::theme::chrome().track))
        } else {
            b.border(1.0, color(pal.line2)).hover(color(pal.hover))
        }
    }
}

/// A key or shortcut drawn as a small filled cap, [`KEYCAP_H`] high, its text centered: the one
/// key cap of the chrome and the panels, in buttons, key rows, the help and the settings.
pub fn keycap(k: impl Into<String>) -> El {
    keycap_on(k.into(), false)
}

fn keycap_on(k: String, on_primary: bool) -> El {
    let pal = p();
    let white = crate::theme::chrome().knob;
    let (line, ink) = if on_primary {
        (white, white)
    } else {
        (pal.line2, pal.dim)
    };
    let cap = el()
        .px(4.0)
        .min_w(KEYCAP_H)
        .h(KEYCAP_H)
        .center()
        .radius(radius::SM)
        .border(1.0, color(line).alpha(if on_primary { 0.5 } else { 1.0 }))
        .child(text(k).font(mono(font::CAPTION, 400.0)).color(color(ink)).max_lines(1));
    if on_primary { cap } else { cap.fill(color(pal.hover)) }
}

/// A key and what it does, for a key row.
pub fn hint(k: impl Into<String>, what: impl Into<String>) -> El {
    row().gap(6.0).center_y().child(keycap(k)).child(
        text(what.into())
            .font(ui(font::CAPTION, 400.0))
            .color(color(p().dim))
            .max_lines(1),
    )
}

/// One segment of a [`segmented`] control.
pub struct Segment {
    pub key: String,
    pub label: String,
    /// A count after the label, in the faint color.
    pub count: Option<usize>,
    pub on: bool,
    pub disabled: bool,
    pub press: Box<dyn Fn(&mut crate::State)>,
}

/// A segmented control, [`CONTROL_H`] high: the segment that is on is raised.
pub fn segmented(key: impl Into<String>, segments: Vec<Segment>) -> El {
    let pal = p();
    let inner = CONTROL_H - SEGMENT_INSET * 2.0;
    let mut r = row()
        .key(key.into())
        .h(CONTROL_H)
        .padding(SEGMENT_INSET)
        .gap(2.0)
        .center_y()
        .radius(RADIUS)
        .fill(color(pal.bg))
        .border(1.0, color(pal.line))
        .role("tablist");
    for s in segments {
        let ink = match () {
            _ if s.disabled => pal.faint,
            _ if s.on => pal.fg,
            _ => pal.dim,
        };
        let press = s.press;
        let mut seg = row()
            .key(s.key)
            .h(inner)
            .px(8.0)
            .gap(5.0)
            .center()
            .radius(RADIUS - SEGMENT_INSET)
            .role("tab")
            .label(s.label.clone())
            .disabled(s.disabled)
            .on_press(move |st: &mut crate::State| press(st))
            .child(
                text(s.label)
                    .font(ui(LABEL, if s.on { 500.0 } else { 400.0 }))
                    .color(color(ink))
                    .max_lines(1),
            )
            .children(s.count.map(|n| {
                text(n.to_string())
                    .font(ui(font::CAPTION, 400.0))
                    .color(color(pal.faint))
            }));
        seg = if s.on {
            seg.fill(color(pal.raised))
        } else {
            seg.hover(color(pal.hover))
        };
        r = r.child(seg);
    }
    r
}

/// The frame of a field: a hairline box, [`CONTROL_H`] high at least, with the accent ring
/// while `focused`.
pub fn field(key: impl Into<String>, focused: bool) -> El {
    let pal = p();
    row()
        .key(key.into())
        .min_h(CONTROL_H)
        .px(8.0)
        .radius(RADIUS)
        .fill(color(pal.bg))
        .border(1.0, color(if focused { pal.focus } else { pal.line2 }))
        .role("textbox")
}

/// A shell command to copy: `$ command` in mono and a Copy button at its end, a field's
/// height plus room, as the missing-tool states show their fixes.
pub fn command(key: impl Into<String>, cmd: &str, copy: El) -> El {
    let pal = p();
    row()
        .key(key.into())
        .w_full()
        .h(CONTROL_H + 8.0)
        .pl(12.0)
        .pr(4.0)
        .gap(8.0)
        .center_y()
        .radius(RADIUS)
        .fill(color(pal.bg))
        .border(1.0, color(pal.line2))
        .child(text("$").font(mono(font::LABEL, 400.0)).color(color(pal.faint)))
        .child(
            text(cmd.to_string())
                .font(mono(font::LABEL, 400.0))
                .color(color(pal.fg))
                .max_lines(1)
                .shrink()
                .grow(1.0),
        )
        .child(copy)
}

/// A 28-point square button holding a 15-point icon.
pub fn icon_button(key: &'static str, label: &'static str, glyph: &'static Icon) -> El {
    el().key(key)
        .w(28.0)
        .h(28.0)
        .radius(radius::MD)
        .center()
        .hover(color(p().hover))
        .no_window_drag()
        .label(label)
        .help(label)
        .child(icon(glyph, 15.0).color(color(p().faint)).icon_stroke_scale(0.875))
}

/// Every row icon sits in the same 16-point box, so glyphs of different shapes line up.
pub fn icon_box(glyph: El) -> El {
    el().w(16.0).h(16.0).center().child(glyph)
}

/// A switch's track, 32 × 18, and its white knob: the chrome's blue while on, a raised hairline
/// track while off. Pressed, the knob slides over 150 ms; from the keyboard it lands at once.
pub fn switch(on: bool) -> El {
    let pal = p();
    let chrome = crate::theme::chrome();
    let knob = el()
        .w(14.0)
        .h(14.0)
        .radius(radius::pill(14.0))
        .fill(color(chrome.knob))
        .shadow(1.0, 2.0, rune::Color::srgb_u8(0, 0, 0).alpha(0.3));
    row()
        .w(32.0)
        .h(18.0)
        .padding(1.0)
        .radius(radius::LG)
        .motion(crate::chrome::layer::motion::SWITCH)
        .fill(color(if on { chrome.track } else { pal.raised }))
        .border(1.0, color(if on { chrome.track } else { pal.line2 }))
        .center_y()
        .children(on.then(|| el().grow(1.0)))
        .child(knob)
}

/// Room for a [`slider`]'s track.
pub const SLIDER_W: f32 = 220.0;

/// A horizontal slider over `SLIDER_W` points: `value` from 0 to 1 fills the track in the
/// chrome's blue up to a white knob. A press or a drag anywhere on it calls `set` with the value
/// under the pointer; the arrow keys call `step` with -1 or +1 (Page keys ±10).
pub fn slider(
    key: impl Into<String>,
    label: &'static str,
    value: f32,
    set: impl Fn(&mut crate::State, f32, &mut rune::Tx) + 'static,
    step: impl Fn(&mut crate::State, i32, &mut rune::Tx) + 'static,
) -> El {
    const KNOB: f32 = 16.0;
    let pal = p();
    let chrome = crate::theme::chrome();
    let value = value.clamp(0.0, 1.0);
    let room = SLIDER_W - KNOB;
    let rail = |w: f32, c| el().w(w).h(4.0).radius(radius::pill(4.0)).fill(color(c));
    let knob = el()
        .absolute(room * value, 0.0)
        .w(KNOB)
        .h(KNOB)
        .radius(KNOB / 2.0)
        .fill(color(chrome.knob))
        .border(1.0, color(pal.line2))
        .shadow(1.0, 2.0, rune::Color::srgb_u8(0, 0, 0).alpha(0.3));
    row()
        .key(key.into())
        .w(SLIDER_W)
        .h(KNOB)
        .center_y()
        .role("slider")
        .label(label)
        .range_value(f64::from(value), 0.0, 1.0)
        .focusable(true)
        .focus_ring(2.0, 2.0, crate::chrome::layer::focus_color())
        .on_step(step)
        .on_drag(move |s: &mut crate::State, d: &mut rune::Drag, tx: &mut rune::Tx| {
            tx.instant();
            set(s, ((d.x - KNOB / 2.0) / room).clamp(0.0, 1.0), tx);
        })
        .child(
            row()
                .absolute(KNOB / 2.0, (KNOB - 4.0) / 2.0)
                .w(room)
                .child(rail(room * value, chrome.track))
                .child(rail(room * (1.0 - value), pal.raised)),
        )
        .child(knob)
}

/// A choice of one among a few, as a segmented control: the chosen segment is filled with the
/// chrome's blue, its label white. Each item is its key, its label, whether it is chosen and
/// what a press asks for.
pub fn choice(key: impl Into<String>, items: Vec<(String, &'static str, bool, crate::intent::Intent)>) -> El {
    let pal = p();
    let chrome = crate::theme::chrome();
    row()
        .key(key.into())
        .h(CONTROL_H)
        .padding(SEGMENT_INSET)
        .gap(2.0)
        .center_y()
        .radius(RADIUS)
        .fill(color(pal.bg))
        .border(1.0, color(pal.line2))
        .role("radiogroup")
        .children(items.into_iter().map(|(key, label, on, intent)| {
            let seg = row()
                .key(key)
                .h(CONTROL_H - SEGMENT_INSET * 2.0)
                .px(10.0)
                .center()
                .radius(RADIUS - SEGMENT_INSET)
                .role("radio")
                .a11y_selected(on)
                .label(label)
                .on_press(crate::chrome::ask(intent))
                .child(
                    text(label)
                        .font(ui(LABEL, if on { 500.0 } else { 400.0 }))
                        .color(color(if on { chrome.knob } else { pal.dim }))
                        .max_lines(1),
                );
            if on {
                seg.fill(color(chrome.track))
            } else {
                seg.hover(color(pal.hover))
            }
        }))
}
