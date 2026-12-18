//! The chrome's small controls, so every button, segmented control, keycap and field has the
//! same height, radius and label placement wherever it is drawn: a label is centered on both
//! axes, a keycap sits on the label's middle, and a field is as tall as a button beside it.

use rune::{El, Icon, el, icon, row, text};

use crate::chrome::{mono, ui};
use crate::theme::{color, p};

/// The height of a button, a segmented control and a one-line field.
pub const CONTROL_H: f32 = 26.0;
/// The corner radius they share; a segment inside a segmented control is inset by
/// [`SEGMENT_INSET`] and rounded by the difference, so the two curves stay parallel.
pub const RADIUS: f32 = 6.0;
pub const SEGMENT_INSET: f32 = 2.0;
/// A keycap's height inside a control.
pub const KEYCAP_H: f32 = 16.0;
/// The label's size in a control.
pub const LABEL: f32 = 12.0;

/// How a button stands out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    /// The one action the view suggests: filled with the accent blue.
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
            _ if primary => pal.bg,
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
            b.fill(color(pal.accent))
        } else {
            b.border(1.0, color(pal.line2)).hover(color(pal.hover))
        }
    }
}

/// A key drawn as a small cap, [`KEYCAP_H`] high, its text centered.
pub fn keycap(k: impl Into<String>) -> El {
    keycap_on(k.into(), false)
}

fn keycap_on(k: String, on_primary: bool) -> El {
    let pal = p();
    let (line, ink) = if on_primary {
        (pal.bg, pal.bg)
    } else {
        (pal.line2, pal.dim)
    };
    el().px(4.0)
        .min_w(KEYCAP_H)
        .h(KEYCAP_H)
        .center()
        .radius(4.0)
        .border(1.0, color(line).alpha(if on_primary { 0.5 } else { 1.0 }))
        .child(text(k).font(mono(10.5, 400.0)).color(color(ink)).max_lines(1))
}

/// A key and what it does, for a key row.
pub fn hint(k: impl Into<String>, what: impl Into<String>) -> El {
    row().gap(6.0).center_y().child(keycap(k)).child(
        text(what.into())
            .font(ui(11.5, 400.0))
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
            .children(
                s.count
                    .map(|n| text(n.to_string()).font(ui(11.0, 400.0)).color(color(pal.faint))),
            );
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
        .child(text("$").font(mono(12.5, 400.0)).color(color(pal.faint)))
        .child(
            text(cmd.to_string())
                .font(mono(12.5, 400.0))
                .color(color(pal.fg))
                .max_lines(1)
                .shrink()
                .grow(1.0),
        )
        .child(copy)
}

/// A keyboard shortcut drawn as a filled keycap: a size up from [`keycap`] and filled, for the
/// sidebar, the help, the settings, the context panel and the password hint.
pub fn shortcut(keys: impl Into<String>) -> El {
    el().px(5.0)
        .min_w(18.0)
        .h(16.0)
        .center()
        .radius(4.0)
        .fill(color(p().hover))
        .border(1.0, color(p().line2))
        .child(text(keys.into()).font(mono(11.0, 400.0)).color(color(p().dim)))
}

/// A 28-point square button holding a 15-point icon.
pub fn icon_button(key: &'static str, label: &'static str, glyph: &'static Icon) -> El {
    el().key(key)
        .w(28.0)
        .h(28.0)
        .radius(6.0)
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
