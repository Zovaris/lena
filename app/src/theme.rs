//! Graphite: the terminal's colors and font metrics.

/// An sRGB color as the VT thread hands it to the UI.
pub type Rgb = [u8; 3];

pub const BG: Rgb = [0x27, 0x2c, 0x30];
pub const FG: Rgb = [0xd2, 0xd6, 0xd8];
pub const CURSOR: Rgb = [0xd2, 0xd6, 0xd8];

/// ANSI colors 0–15.
pub const ANSI: [Rgb; 16] = [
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
];

pub const FAMILY: &str = "JetBrains Mono";
/// The grid's families: JetBrains Mono, then the bundled Nerd Font symbols for the icons
/// prompts and file managers draw from the Private Use Area.
pub const MONO_FAMILIES: &str = "JetBrains Mono, Symbols Nerd Font Mono";
/// A cell is 8 points wide, a whole number of pixels at 1×, 1.5× and 2×, so every glyph lands on
/// the same pixel phase and rasterises as sharply in each column. JetBrains Mono advances 0.6 em.
pub const CELL_W: f32 = 8.0;
pub const FONT_SIZE: f32 = CELL_W / 0.6;
pub const CELL_H: f32 = 16.0;

/// Background of the top and bottom bars.
pub const BAR: Rgb = [0x1f, 0x23, 0x27];
/// A hovered tab or button.
pub const HOVER: Rgb = [0x2c, 0x32, 0x36];
/// Hairlines between the bars and the terminal.
pub const LINE: Rgb = [0x36, 0x3c, 0x42];
/// Secondary text: inactive tabs, status values.
pub const DIM: Rgb = [0x8a, 0x92, 0x97];
/// Labels and hints.
pub const FAINT: Rgb = [0x5c, 0x63, 0x70];
/// SSH marks.
pub const SSH: Rgb = [0xe0, 0x6c, 0x75];
/// Output not yet seen.
pub const CYAN: Rgb = [0x56, 0xb6, 0xc2];
/// Warnings, such as a low battery, and an agent waiting.
pub const WARN: Rgb = [0xe5, 0xc0, 0x7b];
/// Default window background while the active tab is on SSH.
pub const SSH_TINT: Rgb = [0x3a, 0x30, 0x34];

pub fn color(c: Rgb) -> rune::Color {
    rune::Color::srgb_u8(c[0], c[1], c[2])
}
