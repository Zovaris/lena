//! The terminal's colors and font metrics. A [`Palette`] colors both the chrome and the
//! terminal's ANSI colors; the one in use, the font and its size are set at startup from the
//! settings and change at runtime from the settings modal. The terminal threads read them too,
//! so they live in atomics rather than in the UI state.

use std::sync::atomic::{AtomicU32, Ordering};

/// An sRGB color as the VT thread hands it to the UI.
pub type Rgb = [u8; 3];

/// Every color the window draws with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Palette {
    /// The terminal's default background, also the window's.
    pub bg: Rgb,
    /// The terminal's default text.
    pub fg: Rgb,
    pub cursor: Rgb,
    /// ANSI colors 0–15.
    pub ansi: [Rgb; 16],
    /// Background of the top and bottom bars and the sidebar.
    pub bar: Rgb,
    /// A hovered tab or button.
    pub hover: Rgb,
    /// Hairlines between the bars and the terminal.
    pub line: Rgb,
    /// Secondary text: inactive tabs, status values.
    pub dim: Rgb,
    /// Labels and hints.
    pub faint: Rgb,
    /// SSH marks.
    pub ssh: Rgb,
    /// Output not yet seen.
    pub cyan: Rgb,
    /// Warnings, such as a low battery, and an agent waiting.
    pub warn: Rgb,
    /// Default window background while the active tab is on SSH.
    pub ssh_tint: Rgb,
    /// Background drawn under selected cells.
    pub selection: Rgb,
    /// Background of a search match, and of the selected one.
    pub found: Rgb,
    pub found_current: Rgb,
    /// Switches that are on and the chosen option in the settings.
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

pub const GRAPHITE: Palette = Palette {
    bg: [0x27, 0x2c, 0x30],
    fg: [0xd2, 0xd6, 0xd8],
    cursor: [0xd2, 0xd6, 0xd8],
    ansi: [
        [0x3b, 0x42, 0x48],
        [0xe0, 0x6c, 0x75],
        [0x98, 0xc3, 0x79],
        [0xe5, 0xc0, 0x7b],
        [0x61, 0xaf, 0xef],
        [0xc6, 0x78, 0xdd],
        [0x56, 0xb6, 0xc2],
        [0xd2, 0xd6, 0xd8],
        [0x5c, 0x63, 0x70],
        [0xe0, 0x6c, 0x75],
        [0x98, 0xc3, 0x79],
        [0xe5, 0xc0, 0x7b],
        [0x61, 0xaf, 0xef],
        [0xc6, 0x78, 0xdd],
        [0x56, 0xb6, 0xc2],
        [0xff, 0xff, 0xff],
    ],
    bar: [0x1f, 0x23, 0x27],
    hover: [0x2c, 0x32, 0x36],
    line: [0x36, 0x3c, 0x42],
    dim: [0x8a, 0x92, 0x97],
    faint: [0x5c, 0x63, 0x70],
    ssh: [0xe0, 0x6c, 0x75],
    cyan: [0x56, 0xb6, 0xc2],
    warn: [0xe5, 0xc0, 0x7b],
    ssh_tint: [0x3a, 0x30, 0x34],
    selection: [0x3e, 0x51, 0x62],
    found: [0x5a, 0x4e, 0x2e],
    found_current: [0xb0, 0x80, 0x30],
    accent: [0x7d, 0x93, 0xa1],
    light: false,
};

pub const GRAPHITE_LIGHT: Palette = Palette {
    bg: [0xf5, 0xf6, 0xf7],
    fg: [0x2b, 0x30, 0x35],
    cursor: [0x2b, 0x30, 0x35],
    ansi: [
        [0x38, 0x3a, 0x42],
        [0xd1, 0x4d, 0x58],
        [0x4f, 0x8f, 0x3a],
        [0xa8, 0x76, 0x00],
        [0x35, 0x6f, 0xd8],
        [0x9a, 0x3f, 0xb0],
        [0x1f, 0x86, 0x96],
        [0x9a, 0xa0, 0xa6],
        [0x69, 0x6c, 0x77],
        [0xd1, 0x4d, 0x58],
        [0x4f, 0x8f, 0x3a],
        [0xa8, 0x76, 0x00],
        [0x35, 0x6f, 0xd8],
        [0x9a, 0x3f, 0xb0],
        [0x1f, 0x86, 0x96],
        [0x2b, 0x30, 0x35],
    ],
    bar: [0xe8, 0xea, 0xec],
    hover: [0xdc, 0xdf, 0xe2],
    line: [0xd0, 0xd4, 0xd8],
    dim: [0x55, 0x5d, 0x65],
    faint: [0x8a, 0x91, 0x98],
    ssh: [0xc9, 0x45, 0x50],
    cyan: [0x1f, 0x86, 0x96],
    warn: [0xb3, 0x7d, 0x00],
    ssh_tint: [0xf6, 0xe6, 0xe8],
    selection: [0xc6, 0xd8, 0xea],
    found: [0xf3, 0xe1, 0xa6],
    found_current: [0xe8, 0xb3, 0x4a],
    accent: [0x4f, 0x6b, 0x80],
    light: true,
};

pub const ROSE_PINE: Palette = Palette {
    bg: [0x19, 0x17, 0x24],
    fg: [0xe0, 0xde, 0xf4],
    cursor: [0xe0, 0xde, 0xf4],
    ansi: [
        [0x26, 0x23, 0x3a],
        [0xeb, 0x6f, 0x92],
        [0x31, 0x74, 0x8f],
        [0xf6, 0xc1, 0x77],
        [0x9c, 0xcf, 0xd8],
        [0xc4, 0xa7, 0xe7],
        [0xeb, 0xbc, 0xba],
        [0xe0, 0xde, 0xf4],
        [0x6e, 0x6a, 0x86],
        [0xeb, 0x6f, 0x92],
        [0x31, 0x74, 0x8f],
        [0xf6, 0xc1, 0x77],
        [0x9c, 0xcf, 0xd8],
        [0xc4, 0xa7, 0xe7],
        [0xeb, 0xbc, 0xba],
        [0xe0, 0xde, 0xf4],
    ],
    bar: [0x14, 0x12, 0x1e],
    hover: [0x21, 0x20, 0x2e],
    line: [0x2a, 0x27, 0x3f],
    dim: [0x90, 0x8c, 0xaa],
    faint: [0x6e, 0x6a, 0x86],
    ssh: [0xeb, 0x6f, 0x92],
    cyan: [0x9c, 0xcf, 0xd8],
    warn: [0xf6, 0xc1, 0x77],
    ssh_tint: [0x2a, 0x1c, 0x2c],
    selection: [0x40, 0x3d, 0x52],
    found: [0x4a, 0x3f, 0x34],
    found_current: [0xc0, 0x96, 0x5c],
    accent: [0xc4, 0xa7, 0xe7],
    light: false,
};

/// Ayu Mirage.
pub const AYU: Palette = Palette {
    bg: [0x1f, 0x24, 0x30],
    fg: [0xcc, 0xca, 0xc2],
    cursor: [0xff, 0xcc, 0x66],
    ansi: [
        [0x19, 0x1e, 0x2a],
        [0xed, 0x82, 0x74],
        [0x87, 0xd9, 0x6c],
        [0xfa, 0xcc, 0x6e],
        [0x6d, 0xcb, 0xfa],
        [0xda, 0xba, 0xfa],
        [0x90, 0xe1, 0xc6],
        [0xc7, 0xc7, 0xc7],
        [0x68, 0x68, 0x68],
        [0xf2, 0x87, 0x79],
        [0xd5, 0xff, 0x80],
        [0xff, 0xd1, 0x73],
        [0x73, 0xd0, 0xff],
        [0xdf, 0xbf, 0xff],
        [0x95, 0xe6, 0xcb],
        [0xff, 0xff, 0xff],
    ],
    bar: [0x1a, 0x1f, 0x29],
    hover: [0x24, 0x29, 0x36],
    line: [0x2d, 0x33, 0x40],
    dim: [0x8a, 0x91, 0x99],
    faint: [0x5c, 0x67, 0x73],
    ssh: [0xf2, 0x87, 0x79],
    cyan: [0x95, 0xe6, 0xcb],
    warn: [0xff, 0xcc, 0x66],
    ssh_tint: [0x2e, 0x26, 0x30],
    selection: [0x33, 0x41, 0x5e],
    found: [0x4d, 0x44, 0x2c],
    found_current: [0xb8, 0x8f, 0x3e],
    accent: [0xff, 0xcc, 0x66],
    light: false,
};

/// What the settings point the window at: the theme's index, the font's index, the font size
/// and the opacity (`f32` bits). Each test thread has its own, so tests that change them don't
/// race the others.
const THEME: usize = 0;
const FONT: usize = 1;
const SIZE: usize = 2;
const OPACITY: usize = 3;

#[allow(clippy::declare_interior_mutable_const)]
const INITIAL: [AtomicU32; 4] = [
    AtomicU32::new(0),
    AtomicU32::new(0),
    AtomicU32::new(DEFAULT_SIZE.to_bits()),
    AtomicU32::new(1.0f32.to_bits()),
];

#[cfg(not(test))]
static VALUES: [AtomicU32; 4] = INITIAL;

#[cfg(test)]
thread_local! {
    static VALUES: [AtomicU32; 4] = const { INITIAL };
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

pub fn set_opacity(opacity: f32) {
    set(OPACITY, opacity.clamp(0.5, 1.0).to_bits());
}

pub fn color(c: Rgb) -> rune::Color {
    rune::Color::srgb_u8(c[0], c[1], c[2])
}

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
        assert!(GRAPHITE_LIGHT.light && !GRAPHITE.light);
    }
}
