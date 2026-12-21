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
    /// `bg3`: the active tab, a pressed segment, tracks and switches that are off.
    pub raised: Rgb,
    /// A selected row in a list (the palette, the hub, the settings, the sidebar): about 1.5:1
    /// on `bar`, with an accent mark at its start. Only `fg` text reads on it.
    pub picked: Rgb,
    /// `line`: hairlines between regions and under captions.
    pub line: Rgb,
    /// `line2`: the divider between panes and the modal's border.
    pub line2: Rgb,
    /// The boundary of a control (a field, a secondary button, a segmented control, a switch
    /// that is off): 3:1 on `bg`, `bar` and `hover`.
    pub edge: Rgb,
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

/// A theme family; each has a dark and a light palette, and the appearance picks one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Theme {
    #[default]
    Graphite,
    RosePine,
    Ayu,
}

impl Theme {
    pub const ALL: [Theme; 3] = [Theme::Graphite, Theme::RosePine, Theme::Ayu];

    /// The name the settings modal shows.
    pub fn label(self) -> &'static str {
        match self {
            Theme::Graphite => "Graphite",
            Theme::RosePine => "Rosé Pine",
            Theme::Ayu => "Ayu",
        }
    }

    /// The value of the `theme` setting.
    pub fn key(self) -> &'static str {
        match self {
            Theme::Graphite => "graphite",
            Theme::RosePine => "rose-pine",
            Theme::Ayu => "ayu",
        }
    }

    /// The family named by `key`, and the variant when the key names one: `graphite-light`
    /// (the old light theme) or `rose-pine-dark` say light or dark, `graphite` says neither.
    pub fn parse(key: &str) -> Option<(Theme, Option<bool>)> {
        let (family, light) = match key.rsplit_once('-') {
            Some((family, "light")) => (family, Some(true)),
            Some((family, "dark")) => (family, Some(false)),
            _ => (key, None),
        };
        let family = match family {
            "rose-pine-dawn" => return Some((Theme::RosePine, Some(true))),
            "ayu-mirage" => return Some((Theme::Ayu, Some(false))),
            f => f,
        };
        Theme::ALL.into_iter().find(|t| t.key() == family).map(|t| (t, light))
    }

    /// The variant's key, as the session server takes it: `graphite` or `graphite-light`.
    pub fn variant_key(self, light: bool) -> String {
        if light {
            format!("{}-light", self.key())
        } else {
            self.key().into()
        }
    }

    pub fn palette(self, light: bool) -> &'static Palette {
        match (self, light) {
            (Theme::Graphite, false) => &GRAPHITE,
            (Theme::Graphite, true) => &GRAPHITE_LIGHT,
            (Theme::RosePine, false) => &ROSE_PINE,
            (Theme::RosePine, true) => &ROSE_PINE_DAWN,
            (Theme::Ayu, false) => &AYU,
            (Theme::Ayu, true) => &AYU_LIGHT,
        }
    }
}

/// Whether the light or the dark palette of the theme shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Appearance {
    /// Follows macOS's light or dark appearance, and switches when it does.
    #[default]
    System,
    Light,
    Dark,
}

impl Appearance {
    pub const ALL: [Appearance; 3] = [Appearance::System, Appearance::Light, Appearance::Dark];

    pub fn label(self) -> &'static str {
        match self {
            Appearance::System => crate::t!("settings.appearance.system"),
            Appearance::Light => crate::t!("settings.appearance.light"),
            Appearance::Dark => crate::t!("settings.appearance.dark"),
        }
    }

    /// The value of the `appearance` setting.
    pub fn key(self) -> &'static str {
        match self {
            Appearance::System => "system",
            Appearance::Light => "light",
            Appearance::Dark => "dark",
        }
    }

    pub fn from_key(key: &str) -> Option<Appearance> {
        Appearance::ALL.into_iter().find(|a| a.key() == key)
    }

    /// Whether the light palette shows while the system is dark or not.
    pub fn light(self, system_dark: bool) -> bool {
        match self {
            Appearance::System => !system_dark,
            Appearance::Light => true,
            Appearance::Dark => false,
        }
    }
}

const fn hex(v: u32) -> Rgb {
    [(v >> 16) as u8, (v >> 8) as u8, v as u8]
}

/// The D2 palette: a darker chrome (`bg0`) around the terminal (`bg1`), three text greys that
/// all pass 4.5:1, and color only for attention, hosts and diffs. Its red, yellow and blue are
/// the app icon's rose (`#c68782`), sand (`#b8aa8e`) and blue (`#91aab9`) bands.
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
    picked: hex(0x33373a),
    line: hex(0x272b2e),
    line2: hex(0x3a4045),
    edge: hex(0x6a6d6f),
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

/// Graphite Light takes its red, yellow and blue from the app icon's rose, sand and blue bands,
/// darkened to read on its paper. The light palettes keep every text color at 4.5:1 or more on the terminal and the chrome
/// (see the tests): ANSI colors are darker than their dark-theme cousins rather than paler.
pub const GRAPHITE_LIGHT: Palette = Palette {
    bg: hex(0xf5f6f7),
    fg: hex(0x2b3035),
    cursor: hex(0x2b3035),
    ansi: [
        hex(0x383a42),
        hex(0x9e4640),
        hex(0x456e33),
        hex(0x7a6230),
        hex(0x3b6680),
        hex(0x803a93),
        hex(0x1b6c76),
        hex(0x9aa0a6),
        hex(0x646c74),
        hex(0xa8504a),
        hex(0x4f7a3a),
        hex(0x846a36),
        hex(0x406f8c),
        hex(0x8a3f9e),
        hex(0x1f7480),
        hex(0x2b3035),
    ],
    bar: hex(0xe8eaec),
    hover: hex(0xdfe2e5),
    raised: hex(0xd3d7db),
    picked: hex(0xbdc1c6),
    line: hex(0xd6dade),
    line2: hex(0xbac0c6),
    edge: hex(0x7d8084),
    dim: hex(0x4b535b),
    faint: hex(0x5b636b),
    focus: hex(0x7c868f),
    ssh: hex(0x973741),
    green: hex(0x41632d),
    cyan: hex(0x1b6c76),
    warn: hex(0x845900),
    attn_bg: hex(0xf5ead2),
    ssh_tint: hex(0xf6e6e8),
    selection: hex(0xc6d8ea),
    found: hex(0xf3e1a6),
    found_current: hex(0xe8b34a),
    accent: hex(0x4a6578),
    light: true,
};

pub const ROSE_PINE: Palette = Palette {
    bg: hex(0x191724),
    fg: hex(0xe0def4),
    cursor: hex(0xe0def4),
    ansi: [
        hex(0x26233a),
        hex(0xeb6f92),
        hex(0x3e92b4),
        hex(0xf6c177),
        hex(0x9ccfd8),
        hex(0xc4a7e7),
        hex(0xebbcba),
        hex(0xe0def4),
        hex(0x89859f),
        hex(0xeb6f92),
        hex(0x3e92b4),
        hex(0xf6c177),
        hex(0x9ccfd8),
        hex(0xc4a7e7),
        hex(0xebbcba),
        hex(0xe0def4),
    ],
    bar: hex(0x13111d),
    hover: hex(0x211f2e),
    raised: hex(0x2a2739),
    picked: hex(0x373547),
    line: hex(0x26233a),
    line2: hex(0x393552),
    edge: hex(0x6c6a7a),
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
    picked: hex(0x383f4d),
    line: hex(0x2b3140),
    line2: hex(0x3d4556),
    edge: hex(0x737576),
    dim: hex(0xaeb3ba),
    faint: hex(0x8e959d),
    focus: hex(0x64707d),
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

/// Rosé Pine Dawn, darkened where its colors fall short of 4.5:1 on its paper background.
pub const ROSE_PINE_DAWN: Palette = Palette {
    bg: hex(0xfaf4ed),
    fg: hex(0x4d496b),
    cursor: hex(0x4d496b),
    ansi: [
        hex(0x3b3753),
        hex(0xa8445f),
        hex(0x286983),
        hex(0x8f5a0a),
        hex(0x3d6f8e),
        hex(0x7a5f9c),
        hex(0x9a5652),
        hex(0xc2bdb8),
        hex(0x6e6a86),
        hex(0xb04d68),
        hex(0x2f7590),
        hex(0x9a6210),
        hex(0x427490),
        hex(0x7e62a2),
        hex(0xa25a55),
        hex(0x4d496b),
    ],
    bar: hex(0xf2e9e1),
    hover: hex(0xebe2da),
    raised: hex(0xdfd8d3),
    picked: hex(0xc6bfc1),
    line: hex(0xe6ddd5),
    line2: hex(0xcecacd),
    edge: hex(0x847e92),
    dim: hex(0x5f5a80),
    faint: hex(0x646078),
    focus: hex(0x888297),
    ssh: hex(0x903c4f),
    green: hex(0x34624a),
    cyan: hex(0x286983),
    warn: hex(0x8c580a),
    attn_bg: hex(0xf6e7cf),
    ssh_tint: hex(0xf7e7e6),
    selection: hex(0xdfd8e6),
    found: hex(0xf3dfb5),
    found_current: hex(0xe9b675),
    accent: hex(0x725790),
    light: true,
};

/// Ayu Light, its pastel accents darkened to read on white.
pub const AYU_LIGHT: Palette = Palette {
    bg: hex(0xfcfcfc),
    fg: hex(0x4d5359),
    cursor: hex(0xea6d00),
    ansi: [
        hex(0x3d4247),
        hex(0xc4434a),
        hex(0x4f7a00),
        hex(0x946100),
        hex(0x1f6fb8),
        hex(0x7d55a8),
        hex(0x1d7a68),
        hex(0xc2c5c9),
        hex(0x6d7278),
        hex(0xc74848),
        hex(0x527f00),
        hex(0x996800),
        hex(0x2975be),
        hex(0x8a5fb5),
        hex(0x207f6c),
        hex(0x4d5359),
    ],
    bar: hex(0xf3f4f5),
    hover: hex(0xeaecee),
    raised: hex(0xdfe2e5),
    picked: hex(0xc6c9cd),
    line: hex(0xe4e6e9),
    line2: hex(0xcdd1d5),
    edge: hex(0x83878c),
    dim: hex(0x5c6166),
    faint: hex(0x656a70),
    focus: hex(0x8a9199),
    ssh: hex(0x9d383f),
    green: hex(0x436600),
    cyan: hex(0x1b7664),
    warn: hex(0xa35400),
    attn_bg: hex(0xfdf0dc),
    ssh_tint: hex(0xfbeced),
    selection: hex(0xd3e1f5),
    found: hex(0xfbe3b0),
    found_current: hex(0xffba5a),
    accent: hex(0xa05500),
    light: true,
};

/// What the settings point the window at: the theme's index, the font size and the opacity (`f32` bits). Each test thread has its own, so tests that change them don't
/// race the others.
const THEME: usize = 0;
// Slot 1 held the font's index; the family list is kept in `families` now.
const SIZE: usize = 2;
const OPACITY: usize = 3;
/// The height of the caption over each pane, 0 while captions are off.
const CAPTION: usize = 4;
/// Whether the chrome is translucent over a blur of the desktop: 1 or 0.
const TRANSLUCENT: usize = 5;
/// Whether the theme's light palette shows: 1 or 0.
const LIGHT: usize = 6;
/// Whether macOS is in dark mode, as the window last saw it: 1 or 0.
const SYSTEM_DARK: usize = 7;

#[allow(clippy::declare_interior_mutable_const)]
const INITIAL: [AtomicU32; 8] = [
    AtomicU32::new(0),
    AtomicU32::new(0),
    AtomicU32::new(DEFAULT_SIZE.to_bits()),
    AtomicU32::new(1.0f32.to_bits()),
    AtomicU32::new(0),
    AtomicU32::new(0),
    AtomicU32::new(0),
    AtomicU32::new(1),
];

#[cfg(not(test))]
static VALUES: [AtomicU32; 8] = INITIAL;

#[cfg(test)]
thread_local! {
    static VALUES: [AtomicU32; 8] = const { INITIAL };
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

/// `fill` laid over a cell's own background `cell` so that the background shows through, and
/// the color for the cell's text `ink` on the mix. The mix is as strong as it can be, up to
/// 60%, while the text still reaches `min`:1 in its own color or one of the palette's.
pub fn tint_in(pal: &Palette, cell: Rgb, fill: Rgb, ink: Rgb, min: f64) -> (Rgb, Rgb) {
    let mut out = (cell, readable_in(pal, ink, cell, min));
    for t in [0.6, 0.45, 0.3, 0.15] {
        let mix = blend(cell, fill, t);
        let ink = readable_in(pal, ink, mix, min);
        if contrast(ink, mix) >= min {
            out = (mix, ink);
            break;
        }
    }
    out
}

/// The WCAG relative luminance of `c`.
fn luminance(c: Rgb) -> f64 {
    let lin = |v: u8| {
        let v = f64::from(v) / 255.0;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * lin(c[0]) + 0.7152 * lin(c[1]) + 0.0722 * lin(c[2])
}

/// The WCAG contrast ratio between `a` and `b`, from 1 to 21.
pub fn contrast(a: Rgb, b: Rgb) -> f64 {
    let (x, y) = (luminance(a), luminance(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

/// `a` with `t` of `b` over it, as a fill at alpha `t` draws.
pub fn blend(a: Rgb, b: Rgb, t: f64) -> Rgb {
    std::array::from_fn(|i| (f64::from(a[i]) + (f64::from(b[i]) - f64::from(a[i])) * t).round() as u8)
}

/// `ink` when it reaches `min`:1 on `on`; otherwise whichever of the palette's text and
/// background colors reads better there.
pub fn readable(ink: Rgb, on: Rgb, min: f64) -> Rgb {
    readable_in(p(), ink, on, min)
}

/// [`readable`] with the text colors of `pal`.
pub fn readable_in(pal: &Palette, ink: Rgb, on: Rgb, min: f64) -> Rgb {
    if contrast(ink, on) >= min {
        return ink;
    }
    if contrast(pal.fg, on) >= contrast(pal.bg, on) {
        pal.fg
    } else {
        pal.bg
    }
}

/// The palette in use.
pub fn p() -> &'static Palette {
    theme().palette(light())
}

pub fn theme() -> Theme {
    Theme::ALL[(get(THEME) as usize).min(Theme::ALL.len() - 1)]
}

/// Whether the light palette of the theme is in use.
pub fn light() -> bool {
    get(LIGHT) != 0
}

/// Switches the palette; tabs must repaint to show it (see `Tab::repaint`).
pub fn set_theme(theme: Theme, light: bool) {
    let i = Theme::ALL.iter().position(|t| *t == theme).unwrap_or(0);
    set(THEME, i as u32);
    set(LIGHT, u32::from(light));
}

/// Whether macOS is in dark mode, as the window last reported it; dark until it does.
pub fn system_dark() -> bool {
    get(SYSTEM_DARK) != 0
}

/// Records the system's appearance; true when it changed.
pub fn set_system_dark(dark: bool) -> bool {
    let changed = system_dark() != dark;
    set(SYSTEM_DARK, u32::from(dark));
    changed
}

/// The fonts the older `font` setting named, by its values: `font = menlo` reads as
/// `font-family = Menlo`.
pub const LEGACY_FONTS: [(&str, &str); 3] = [("jetbrains-mono", FAMILY), ("menlo", "Menlo"), ("sf-mono", "SF Mono")];

/// The family the older `font` setting's `key` named.
pub fn legacy_font(key: &str) -> Option<&'static str> {
    LEGACY_FONTS.iter().find(|(k, _)| *k == key).map(|(_, f)| *f)
}

/// The grid's family list for `family`: the font, the bundled JetBrains Mono for a font that is
/// missing or lacks a glyph, then the bundled Nerd Font symbols for the icons prompts and file
/// managers draw from the Private Use Area. Each list is kept for the life of the app, as
/// Rune's named families are `'static`; the app only ever builds a handful.
pub fn families_for(family: &str) -> &'static str {
    static LISTS: std::sync::Mutex<Vec<&'static str>> = std::sync::Mutex::new(Vec::new());
    let list = match family {
        FAMILY => format!("{FAMILY}, {SYMBOLS}"),
        // SF Mono is not public under one name on every macOS.
        "SF Mono" => format!("SF Mono, SFMono-Regular, Menlo, {FAMILY}, {SYMBOLS}"),
        other => format!("{}, {FAMILY}, {SYMBOLS}", other.replace(',', " ")),
    };
    let mut lists = LISTS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(found) = lists.iter().find(|l| **l == list) {
        return found;
    }
    let leaked: &'static str = Box::leak(list.into_boxed_str());
    lists.push(leaked);
    leaked
}

/// The bundled Nerd Font symbols.
const SYMBOLS: &str = "Symbols Nerd Font Mono";

/// The bundled font, registered with the app.
pub const FAMILY: &str = "JetBrains Mono";

/// The font size the settings start at, in points.
pub const DEFAULT_SIZE: f32 = 13.0;
/// The smallest and largest font sizes the settings allow.
pub const MIN_SIZE: f32 = 9.0;
pub const MAX_SIZE: f32 = 24.0;

/// The grid's family list, as [`families_for`] builds it.
pub fn families() -> &'static str {
    #[cfg(not(test))]
    return FAMILIES.read().map_or(DEFAULT_FAMILIES, |f| *f);
    #[cfg(test)]
    return TEST_FAMILIES.with(std::cell::Cell::get);
}

const DEFAULT_FAMILIES: &str = "JetBrains Mono, Symbols Nerd Font Mono";

#[cfg(not(test))]
static FAMILIES: std::sync::RwLock<&'static str> = std::sync::RwLock::new(DEFAULT_FAMILIES);

#[cfg(test)]
thread_local! {
    static TEST_FAMILIES: std::cell::Cell<&'static str> = const { std::cell::Cell::new(DEFAULT_FAMILIES) };
}

/// The font size in points, as the settings show it.
pub fn size() -> f32 {
    f32::from_bits(get(SIZE))
}

/// Sets the grid's font family and size; tabs must restyle their rows to show it.
pub fn set_font(family: &str, size: f32) {
    let list = families_for(family);
    #[cfg(not(test))]
    if let Ok(mut f) = FAMILIES.write() {
        *f = list;
    }
    #[cfg(test)]
    TEST_FAMILIES.with(|f| f.set(list));
    set_size(size);
}

/// Sets the grid's font size, keeping its family.
pub fn set_size(size: f32) {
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

/// The chrome's own colors for its controls, whatever the terminal's theme: the slate blue of the
/// app icon's first band, so a switch, a ring or a primary button looks the same under Ayu's
/// orange as under Graphite. The theme's [`Palette::accent`] stays with the terminal and its
/// previews.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Chrome {
    /// Rings round a chosen card, checks and focus rings: 3:1 or more on every surface, 4.5:1
    /// where it is text.
    pub brand: Rgb,
    /// A switch that is on, a primary button, a slider's fill and the chosen segment: white
    /// text and the white knob read on it at 4.5:1.
    pub track: Rgb,
    /// A switch's knob and the text on `track`.
    pub knob: Rgb,
}

/// The icon's blue (`#91aab9`) in dark mode.
pub const CHROME_DARK: Chrome = Chrome {
    brand: hex(0x91aab9),
    track: hex(0x5a778b),
    knob: hex(0xffffff),
};

/// The same blue darkened for light mode.
pub const CHROME_LIGHT: Chrome = Chrome {
    brand: hex(0x4a6578),
    track: hex(0x4a6578),
    knob: hex(0xffffff),
};

/// The chrome's control colors in the current mode.
pub fn chrome() -> &'static Chrome {
    if p().light { &CHROME_LIGHT } else { &CHROME_DARK }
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
mod contrast;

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
            assert_eq!(Theme::parse(t.key()), Some((t, None)));
            assert_eq!(Theme::parse(&t.variant_key(true)), Some((t, Some(true))));
            assert_eq!(Theme::parse(&t.variant_key(false)), Some((t, None)));
        }
        for a in Appearance::ALL {
            assert_eq!(Appearance::from_key(a.key()), Some(a));
        }
        assert_eq!(Theme::parse("graphite-light"), Some((Theme::Graphite, Some(true))));
        assert_eq!(Theme::parse("ayu-dark"), Some((Theme::Ayu, Some(false))));
        assert_eq!(Theme::parse("rose-pine-dawn"), Some((Theme::RosePine, Some(true))));
        assert_eq!(Theme::parse("neon"), None);
        assert_eq!(legacy_font("menlo"), Some("Menlo"));
        assert_eq!(legacy_font("comic-sans"), None);
    }

    #[test]
    fn a_family_list_falls_back_to_the_bundled_fonts_and_is_built_once() {
        assert_eq!(families_for(FAMILY), "JetBrains Mono, Symbols Nerd Font Mono");
        let list = families_for("Iosevka Term");
        assert_eq!(list, "Iosevka Term, JetBrains Mono, Symbols Nerd Font Mono");
        assert!(std::ptr::eq(list, families_for("Iosevka Term")));
        set_font("Menlo", 14.0);
        assert!(families().starts_with("Menlo, "));
        assert_eq!(size(), 14.0);
    }
}
