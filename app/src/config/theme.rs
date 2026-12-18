//! The terminal's colors and font metrics. A [`Palette`] colors both the chrome and the
//! terminal's ANSI colors; the one in use, the font and its size are set at startup from the
//! settings and change at runtime from the settings modal. The terminal threads read them too,
//! so they live in atomics rather than in the UI state.

use std::sync::atomic::{AtomicU32, Ordering};

/// An sRGB color as the VT thread hands it to the UI.
pub type Rgb = [u8; 3];

/// Every color the window draws with. The names follow DESIGN.md's tokens: `bar` is `bg0`,
/// `bg` is `bg1`, `hover` is `bg2`, `raised` is `bg3`, `dim` is `fg2`, `faint` is `fg3`, `warn` is
/// `attn` and `accent` is `blue`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Palette {
    /// `bg1`: the terminal's default background, the unfocused caption and the modal.
    pub bg: Rgb,
    /// `fg`: primary text, and the terminal's default text.
    pub fg: Rgb,
    pub cursor: Rgb,
    /// ANSI colors 0–15.
    pub ansi: [Rgb; 16],
    /// `bg0`: the sidebar, the tab row, the status bar and the context panel.
    pub bar: Rgb,
    /// `bg2`: a hovered row or button, the focused caption, key caps.
    pub hover: Rgb,
    /// `bg3`: the active tab, a selected row, tracks and switches that are off.
    pub raised: Rgb,
    /// `line`: hairlines between regions and under captions.
    pub line: Rgb,
    /// `line2`: the divider between panes, control and modal borders.
    pub line2: Rgb,
    /// `fg2`: secondary text, inactive tabs, status values.
    pub dim: Rgb,
    /// `fg3`: tertiary text and idle icons; never on `raised`.
    pub faint: Rgb,
    /// `focus`: outlines of a selected diff line.
    pub focus: Rgb,
    /// SSH marks and deletions.
    pub ssh: Rgb,
    /// Additions, passing checks.
    pub green: Rgb,
    /// Output not yet seen.
    pub cyan: Rgb,
    /// `attn`: an agent waiting, "changed", and warnings such as a low battery.
    pub warn: Rgb,
    /// `attn-bg`: the fill of the "needs you" block.
    pub attn_bg: Rgb,
    /// Default window background while the active tab is on SSH.
    pub ssh_tint: Rgb,
    /// Background drawn under selected cells.
    pub selection: Rgb,
    /// Background of a search match, and of the selected one.
    pub found: Rgb,
    pub found_current: Rgb,
    /// `blue`: switches that are on, the chosen option, the focused caption's icon, meters.
    pub accent: Rgb,
    /// Whether the palette is light, so text over the accent stays readable.
    pub light: bool,
}

/// The themes the settings offer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Theme {
    #[default]
    Graphite,
    GraphiteLight,
    RosePine,
    Ayu,
}

impl Theme {
    pub const ALL: [Theme; 4] = [Theme::Graphite, Theme::GraphiteLight, Theme::RosePine, Theme::Ayu];

    /// The name the settings modal shows.
    pub fn label(self) -> &'static str {
        match self {
            Theme::Graphite => "Graphite",
            Theme::GraphiteLight => "Graphite Light",
            Theme::RosePine => "Rosé Pine",
            Theme::Ayu => "Ayu",
        }
    }

    /// The value of the `theme` setting.
    pub fn key(self) -> &'static str {
        match self {
            Theme::Graphite => "graphite",
            Theme::GraphiteLight => "graphite-light",
            Theme::RosePine => "rose-pine",
            Theme::Ayu => "ayu",
        }
    }

    pub fn from_key(key: &str) -> Option<Theme> {
        Theme::ALL.into_iter().find(|t| t.key() == key)
    }

    pub fn palette(self) -> &'static Palette {
        match self {
            Theme::Graphite => &GRAPHITE,
            Theme::GraphiteLight => &GRAPHITE_LIGHT,
            Theme::RosePine => &ROSE_PINE,
            Theme::Ayu => &AYU,
        }
    }
}

const fn hex(v: u32) -> Rgb {
    [(v >> 16) as u8, (v >> 8) as u8, v as u8]
}

/// The D2 palette: a darker chrome (`bg0`) around the terminal (`bg1`), three text greys that
/// all pass 4.5:1, and color only for attention, hosts and diffs.
pub const GRAPHITE: Palette = Palette {
    bg: hex(0x17191b),
    fg: hex(0xd2d6d8),
    cursor: hex(0xd2d6d8),
    ansi: [
        hex(0x2a2e32),
        hex(0xc68782),
        hex(0xa3b899),
        hex(0xb8aa8e),
        hex(0x91aab9),
        hex(0xbba9a2),
        hex(0x9db6bd),
        hex(0xd2d6d8),
        hex(0x868f95),
        hex(0xd49a95),
        hex(0xb5c8ab),
        hex(0xc8bb9f),
        hex(0xa5bac7),
        hex(0xcbbab3),
        hex(0xb0c5cb),
        hex(0xffffff),
    ],
    bar: hex(0x111315),
    hover: hex(0x1f2225),
    raised: hex(0x2a2e32),
    line: hex(0x272b2e),
    line2: hex(0x3a4045),
    dim: hex(0xa4acb1),
    faint: hex(0x868f95),
    focus: hex(0x66717a),
    ssh: hex(0xc68782),
    green: hex(0xa3b899),
    cyan: hex(0x9db6bd),
    warn: hex(0xd9b26a),
    attn_bg: hex(0x211d14),
    ssh_tint: hex(0x201a1b),
    selection: hex(0x33414b),
    found: hex(0x4a4128),
    found_current: hex(0xb08030),
    accent: hex(0x91aab9),
    light: false,
};

pub const GRAPHITE_LIGHT: Palette = Palette {
    bg: hex(0xf5f6f7),
    fg: hex(0x2b3035),
    cursor: hex(0x2b3035),
    ansi: [
        hex(0x383a42),
        hex(0xb8434d),
        hex(0x4f7a3a),
        hex(0x8a6a00),
        hex(0x35609e),
        hex(0x8a3f9e),
        hex(0x1f7480),
        hex(0x9aa0a6),
        hex(0x646c74),
        hex(0xb8434d),
        hex(0x4f7a3a),
        hex(0x8a6a00),
        hex(0x35609e),
        hex(0x8a3f9e),
        hex(0x1f7480),
        hex(0x2b3035),
    ],
    bar: hex(0xe8eaec),
    hover: hex(0xdfe2e5),
    raised: hex(0xd3d7db),
    line: hex(0xd6dade),
    line2: hex(0xbac0c6),
    dim: hex(0x4b535b),
    faint: hex(0x5f676f),
    focus: hex(0x8a939b),
    ssh: hex(0xb3404a),
    green: hex(0x4a7536),
    cyan: hex(0x1f7480),
    warn: hex(0x8a5d00),
    attn_bg: hex(0xf5ead2),
    ssh_tint: hex(0xf6e6e8),
    selection: hex(0xc6d8ea),
    found: hex(0xf3e1a6),
    found_current: hex(0xe8b34a),
    accent: hex(0x4f6b80),
    light: true,
};

pub const ROSE_PINE: Palette = Palette {
    bg: hex(0x191724),
    fg: hex(0xe0def4),
    cursor: hex(0xe0def4),
    ansi: [
        hex(0x26233a),
        hex(0xeb6f92),
        hex(0x31748f),
        hex(0xf6c177),
        hex(0x9ccfd8),
        hex(0xc4a7e7),
        hex(0xebbcba),
        hex(0xe0def4),
        hex(0x6e6a86),
        hex(0xeb6f92),
        hex(0x31748f),
        hex(0xf6c177),
        hex(0x9ccfd8),
        hex(0xc4a7e7),
        hex(0xebbcba),
        hex(0xe0def4),
    ],
    bar: hex(0x13111d),
    hover: hex(0x211f2e),
    raised: hex(0x2a2739),
    line: hex(0x26233a),
    line2: hex(0x393552),
    dim: hex(0xb8b4d0),
    faint: hex(0x9590ae),
    focus: hex(0x6e6a86),
    ssh: hex(0xeb6f92),
    green: hex(0x9ccfb0),
    cyan: hex(0x9ccfd8),
    warn: hex(0xf6c177),
    attn_bg: hex(0x2a2119),
    ssh_tint: hex(0x231a28),
    selection: hex(0x403d52),
    found: hex(0x4a3f34),
    found_current: hex(0xc0965c),
    accent: hex(0xc4a7e7),
    light: false,
};

/// Ayu Mirage.
pub const AYU: Palette = Palette {
    bg: hex(0x1f2430),
    fg: hex(0xcccac2),
    cursor: hex(0xffcc66),
    ansi: [
        hex(0x191e2a),
        hex(0xed8274),
        hex(0x87d96c),
        hex(0xfacc6e),
        hex(0x6dcbfa),
        hex(0xdabafa),
        hex(0x90e1c6),
        hex(0xc7c7c7),
        hex(0x8a9199),
        hex(0xf28779),
        hex(0xd5ff80),
        hex(0xffd173),
        hex(0x73d0ff),
        hex(0xdfbfff),
        hex(0x95e6cb),
        hex(0xffffff),
    ],
    bar: hex(0x1a1f29),
    hover: hex(0x252b38),
    raised: hex(0x2f3646),
    line: hex(0x2b3140),
    line2: hex(0x3d4556),
    dim: hex(0xaeb3ba),
    faint: hex(0x8e959d),
    focus: hex(0x5c6773),
    ssh: hex(0xf28779),
    green: hex(0x87d96c),
    cyan: hex(0x95e6cb),
    warn: hex(0xffad66),
    attn_bg: hex(0x2d2720),
    ssh_tint: hex(0x2a2430),
    selection: hex(0x33415e),
    found: hex(0x4d442c),
    found_current: hex(0xb88f3e),
    accent: hex(0xffcc66),
    light: false,
};

/// What the settings point the window at: the theme's index, the font's index, the font size
/// and the opacity (`f32` bits). Each test thread has its own, so tests that change them don't
/// race the others.
const THEME: usize = 0;
const FONT: usize = 1;
const SIZE: usize = 2;
const OPACITY: usize = 3;
/// The height of the caption over each pane, 0 while captions are off.
const CAPTION: usize = 4;
/// Whether the chrome is translucent over a blur of the desktop: 1 or 0.
const TRANSLUCENT: usize = 5;

#[allow(clippy::declare_interior_mutable_const)]
const INITIAL: [AtomicU32; 6] = [
    AtomicU32::new(0),
    AtomicU32::new(0),
    AtomicU32::new(DEFAULT_SIZE.to_bits()),
    AtomicU32::new(1.0f32.to_bits()),
    AtomicU32::new(CAPTION_H.to_bits()),
    AtomicU32::new(0),
];

#[cfg(not(test))]
static VALUES: [AtomicU32; 6] = INITIAL;

#[cfg(test)]
thread_local! {
    static VALUES: [AtomicU32; 6] = const { INITIAL };
}

fn get(i: usize) -> u32 {
    #[cfg(not(test))]
    return VALUES[i].load(Ordering::Relaxed);
    #[cfg(test)]
    return VALUES.with(|v| v[i].load(Ordering::Relaxed));
}

fn set(i: usize, value: u32) {
    #[cfg(not(test))]
    VALUES[i].store(value, Ordering::Relaxed);
    #[cfg(test)]
    VALUES.with(|v| v[i].store(value, Ordering::Relaxed));
}

/// The palette in use.
pub fn p() -> &'static Palette {
    theme().palette()
}

pub fn theme() -> Theme {
    Theme::ALL[(get(THEME) as usize).min(Theme::ALL.len() - 1)]
}

/// Switches the palette; tabs must repaint to show it (see `Tab::repaint`).
pub fn set_theme(theme: Theme) {
    let i = Theme::ALL.iter().position(|t| *t == theme).unwrap_or(0);
    set(THEME, i as u32);
}

/// The terminal fonts the settings offer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Font {
    #[default]
    JetBrainsMono,
    Menlo,
    SfMono,
}

impl Font {
    pub const ALL: [Font; 3] = [Font::JetBrainsMono, Font::Menlo, Font::SfMono];

    pub fn label(self) -> &'static str {
        match self {
            Font::JetBrainsMono => "JetBrains Mono",
            Font::Menlo => "Menlo",
            Font::SfMono => "SF Mono",
        }
    }

    /// The value of the `font` setting.
    pub fn key(self) -> &'static str {
        match self {
            Font::JetBrainsMono => "jetbrains-mono",
            Font::Menlo => "menlo",
            Font::SfMono => "sf-mono",
        }
    }

    pub fn from_key(key: &str) -> Option<Font> {
        Font::ALL.into_iter().find(|f| f.key() == key)
    }

    /// The grid's families: the font, then the bundled Nerd Font symbols for the icons prompts
    /// and file managers draw from the Private Use Area.
    pub fn families(self) -> &'static str {
        match self {
            Font::JetBrainsMono => "JetBrains Mono, Symbols Nerd Font Mono",
            Font::Menlo => "Menlo, Symbols Nerd Font Mono",
            Font::SfMono => "SF Mono, SFMono-Regular, Menlo, Symbols Nerd Font Mono",
        }
    }
}

/// The bundled font, registered with the app.
pub const FAMILY: &str = "JetBrains Mono";

/// The font size the settings start at, in points.
pub const DEFAULT_SIZE: f32 = 13.0;
/// The smallest and largest font sizes the settings allow.
pub const MIN_SIZE: f32 = 9.0;
pub const MAX_SIZE: f32 = 24.0;

pub fn font() -> Font {
    Font::ALL[(get(FONT) as usize).min(Font::ALL.len() - 1)]
}

/// The font size in points, as the settings show it.
pub fn size() -> f32 {
    f32::from_bits(get(SIZE))
}

/// Sets the grid's font and size; tabs must restyle their rows to show it.
pub fn set_font(font: Font, size: f32) {
    let i = Font::ALL.iter().position(|f| *f == font).unwrap_or(0);
    set(FONT, i as u32);
    set(SIZE, size.clamp(MIN_SIZE, MAX_SIZE).to_bits());
}

/// A cell's width for a font of `size` points: the 0.6 em advance the offered fonts share,
/// rounded to half a point so a cell is a whole number of pixels at 2× and every glyph lands on
/// the same pixel phase. 13 pt gives 8 points.
pub fn cell_w_for(size: f32) -> f32 {
    (size * 0.6 * 2.0).round() / 2.0
}

/// A cell's height for a font of `size` points, in whole points. 13 pt gives 16 points.
pub fn cell_h_for(size: f32) -> f32 {
    (size * 1.2).round()
}

pub fn cell_w() -> f32 {
    cell_w_for(size())
}

pub fn cell_h() -> f32 {
    cell_h_for(size())
}

/// The size glyphs are drawn at: the one whose advance fills the cell exactly.
pub fn glyph_size() -> f32 {
    cell_w() / 0.6
}

/// How opaque the window's background is, from 0.5 to 1; text stays opaque.
pub fn opacity() -> f32 {
    f32::from_bits(get(OPACITY))
}

/// Height of a pane's caption: the program, where it runs and the pane's position.
pub const CAPTION_H: f32 = crate::chrome::TOP;

/// The height every pane's caption takes, 0 while captions are hidden.
pub fn caption_h() -> f32 {
    f32::from_bits(get(CAPTION))
}

/// Shows or hides the panes' captions; the grids are refitted on the next frame.
pub fn set_captions(shown: bool) {
    set(CAPTION, if shown { CAPTION_H } else { 0.0 }.to_bits());
}

pub fn set_opacity(opacity: f32) {
    set(OPACITY, opacity.clamp(0.5, 1.0).to_bits());
}

pub fn color(c: Rgb) -> rune::Color {
    rune::Color::srgb_u8(c[0], c[1], c[2])
}

/// Whether the chrome shows a blur of the desktop through its fills ("Translucent chrome").
pub fn translucent() -> bool {
    get(TRANSLUCENT) != 0
}

pub fn set_translucent(on: bool) {
    set(TRANSLUCENT, u32::from(on));
}

/// How opaque the chrome's fills are over the desktop's blur while translucent.
pub const CHROME_ALPHA: f32 = 0.9;

/// A background the desktop shows through when the window is translucent.
pub fn backdrop(c: Rgb) -> rune::Color {
    color(c).alpha(opacity())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thirteen_points_keep_the_eight_by_sixteen_cell() {
        assert_eq!((cell_w_for(13.0), cell_h_for(13.0)), (8.0, 16.0));
        assert_eq!((cell_w_for(14.0), cell_h_for(14.0)), (8.5, 17.0));
        assert_eq!((cell_w_for(12.0), cell_h_for(12.0)), (7.0, 14.0));
    }

    #[test]
    fn settings_names_round_trip() {
        for t in Theme::ALL {
            assert_eq!(Theme::from_key(t.key()), Some(t));
        }
        for f in Font::ALL {
            assert_eq!(Font::from_key(f.key()), Some(f));
        }
    }
}
