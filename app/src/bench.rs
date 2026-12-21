//! A headless frame-time benchmark: `cargo xtask bench` (or `cargo run --release -- --bench`)
//! streams dense emoji and CJK lines through a 200×60 grid, the terminal sending every row again
//! each frame as it does while output scrolls, and prints p50 / p99 / max frame cost against the
//! 120 Hz budget. Frame cost is building the rows plus Rune's update and paint (the instances it
//! hands the GPU) on the UI thread; the terminal's parsing runs on its own thread and is left
//! out. With the `tooling` feature, as xtask runs it, it also scrolls a git diff of several
//! thousand lines, of short lines and of long ones, in a wide pane and in a narrow one.

use std::rc::Rc;
use std::time::{Duration, Instant};

use rune::text::TextSystem;
use rune::{Cx, El, Env, GridRow, Runtime, grid};

use crate::tab::Shaped;
use crate::theme::{cell_h, cell_w, p};
use crate::vt::{Cell, plain_row};

const COLS: u16 = 200;
const ROWS: u16 = 60;
const WARMUP: usize = 60;
const FRAMES: usize = 600;
/// One frame at 120 Hz.
const BUDGET: Duration = Duration::from_micros(8_333);

/// Wide graphemes the screen is filled with: emoji (with modifiers, flags and ZWJ sequences),
/// CJK ideographs, kana and hangul.
const WIDE: &[&str] = &[
    "😀",
    "🚀",
    "👍🏽",
    "🇺🇸",
    "👨‍👩‍👧",
    "❤️",
    "🎉",
    "🔥",
    "✅",
    "🐛",
    "📦",
    "🦀",
    "日",
    "本",
    "語",
    "中",
    "文",
    "字",
    "漢",
    "測",
    "試",
    "東",
    "京",
    "の",
    "テ",
    "ス",
    "ト",
    "한",
    "국",
    "어",
    "가",
    "나",
];

struct Bench {
    rows: Vec<Rc<GridRow>>,
}

fn view(s: &Bench, _: &mut Cx<Bench>) -> El {
    grid(COLS, cell_w(), cell_h(), s.rows.clone())
        .key("grid")
        .size(f32::from(COLS) * cell_w(), f32::from(ROWS) * cell_h())
}

/// Which wide graphemes the stream draws.
#[derive(Clone, Copy)]
enum Mix {
    /// The few dozen in [`WIDE`], as a log or a chat repeats them: shaped once, then cached.
    Repeated,
    /// Any CJK ideograph or pictograph, so most graphemes are new to the caches.
    Varied,
}

impl Mix {
    fn name(self) -> &'static str {
        match self {
            Mix::Repeated => "repeated",
            Mix::Varied => "varied",
        }
    }

    fn grapheme(self, k: usize) -> String {
        match self {
            Mix::Repeated => WIDE[k % WIDE.len()].into(),
            Mix::Varied if k.is_multiple_of(4) => {
                char::from_u32(0x1F300 + (k % 0x250) as u32).map_or("?".into(), String::from)
            }
            Mix::Varied => char::from_u32(0x4E00 + (k % 0x5200) as u32).map_or("?".into(), String::from),
        }
    }
}

/// Row `n` of the stream: wide graphemes with a narrow letter now and then, in a few colors.
fn cells(mix: Mix, n: usize) -> Vec<Cell> {
    let mut out = Vec::with_capacity(usize::from(COLS));
    let mut k = n.wrapping_mul(7);
    while out.len() < usize::from(COLS) {
        k = k.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        let fg = if k.is_multiple_of(5) {
            p().ansi[1 + (k >> 8) % 6]
        } else {
            p().fg
        };
        let cell = |text: String, wide| Cell {
            text,
            fg,
            bg: p().bg,
            bold: false,
            italic: false,
            underline: None,
            wide,
        };
        if k.is_multiple_of(11) || out.len() + 1 == usize::from(COLS) {
            out.push(cell("x".into(), false));
        } else {
            out.push(cell(mix.grapheme(k >> 4), true));
            out.push(cell(String::new(), false));
        }
    }
    out
}

/// The screen at `frame` with the stream scrolling `scroll` lines a frame.
fn rows(shaped: &mut Shaped, mix: Mix, scroll: usize, frame: usize) -> Vec<Rc<GridRow>> {
    (0..ROWS)
        .map(|y| shaped.row(&plain_row(y, &cells(mix, frame * scroll + usize::from(y)))))
        .collect()
}

fn percentile(sorted: &[Duration], p: f64) -> Duration {
    let i = ((sorted.len() as f64 - 1.0) * p).round() as usize;
    sorted[i]
}

pub fn run() {
    for mix in [Mix::Repeated, Mix::Varied] {
        // A line a frame, a burst of output, and a whole new screen each frame.
        for scroll in [1, 8, usize::from(ROWS)] {
            measure(mix, scroll);
        }
    }
    #[cfg(feature = "tooling")]
    for (name, long) in [("short lines", false), ("long lines", true)] {
        for (at, size, split) in [
            ("unified", (1600.0, 900.0), false),
            ("side by side", (1600.0, 900.0), true),
            ("narrow", (360.0, 900.0), false),
        ] {
            measure_diff(&format!("{name}, {at}"), long, size, split);
        }
    }
}

/// Lines of the diff the git view scrolls through.
#[cfg(feature = "tooling")]
const DIFF_LINES: usize = 6_000;

/// Scrolls the git view's diff three rows a frame, in the whole window.
#[cfg(feature = "tooling")]
fn measure_diff(name: &str, long: bool, size: (f32, f32), split: bool) {
    use crate::gitview::{self, Focus, git::parse_diff};
    let mut state = crate::app::init();
    state.sidebar = false;
    state.open_tool(crate::panes::Tool::GitView, crate::panes::Split::Right);
    let tab = &mut state.tabs[state.active];
    tab.layout.zoomed = true;
    let mut git = gitview::sample();
    let file = git.status.files[git.sel].clone();
    git.set_diff(file, parse_diff(&gitview::long_diff(DIFF_LINES, long)));
    git.split = split;
    git.focus = Focus::Diff;
    tab.focused_mut().git = Some(Box::new(git));
    let env = Env {
        system_dark: true,
        scale: 2.0,
    };
    let mut rt = Runtime::with_text(state, crate::app::view, size, env, fonts());
    rt.frame(0.0);
    let mut times = Vec::with_capacity(FRAMES);
    for f in 1..=WARMUP + FRAMES {
        let start = Instant::now();
        rt.update(|s, _| {
            let active = s.active;
            if let Some(git) = s.tabs[active].focused_mut().git.as_mut() {
                git.scroll(3);
            }
        });
        rt.invalidate();
        rt.frame(f as f64 / 120.0);
        std::hint::black_box(rt.instances().len());
        if f > WARMUP {
            times.push(start.elapsed());
        }
    }
    report(&format!("diff of {DIFF_LINES} {name}"), times);
}

/// A text system with the bundled fonts.
fn fonts() -> TextSystem {
    let mut text = TextSystem::default();
    for font in crate::FONTS {
        text.add_font_bytes(font.to_vec());
    }
    text.set_families(crate::theme::FAMILY, crate::theme::FAMILY);
    text
}

fn measure(mix: Mix, scroll: usize) {
    let size = (f32::from(COLS) * cell_w(), f32::from(ROWS) * cell_h());
    let env = Env {
        system_dark: true,
        scale: 2.0,
    };
    let mut shaped = Shaped::default();
    let mut rt = Runtime::with_text(
        Bench {
            rows: rows(&mut shaped, mix, scroll, 0),
        },
        view,
        size,
        env,
        fonts(),
    );
    rt.frame(0.0);
    let mut times = Vec::with_capacity(FRAMES);
    for f in 1..=WARMUP + FRAMES {
        let start = Instant::now();
        rt.state.rows = rows(&mut shaped, mix, scroll, f);
        shaped.trim();
        rt.invalidate();
        rt.frame(f as f64 / 120.0);
        std::hint::black_box(rt.instances().len());
        if f > WARMUP {
            times.push(start.elapsed());
        }
    }
    report(
        &format!("{:<8} {scroll:>2} lines/frame, {COLS}x{ROWS}", mix.name()),
        times,
    );
}

/// Prints the percentiles of `times` against the budget.
fn report(name: &str, mut times: Vec<Duration>) {
    times.sort_unstable();
    let ms = |d: Duration| d.as_secs_f64() * 1000.0;
    let (p50, p99, max) = (
        percentile(&times, 0.5),
        percentile(&times, 0.99),
        times[times.len() - 1],
    );
    println!(
        "{name}, {FRAMES} frames: p50 {:.2} ms, p99 {:.2} ms, max {:.2} ms (budget {:.2} ms): {}",
        ms(p50),
        ms(p99),
        ms(max),
        ms(BUDGET),
        if p99 <= BUDGET { "within budget" } else { "over budget" }
    );
}
