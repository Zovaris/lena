//! The terminal's macOS app: one Rune window showing a shell on a PTY.
//!
//! `cargo run` opens the window. With `--features tooling`, `cargo run --features tooling --
//! --snap out.png --scene basics --realtime --settle` renders a scene headless; see `cargo xtask
//! snapshot`.

mod keys;
mod theme;
mod vt;

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use rune::text::Span;
use rune::{
    Align, App, AppSpec, Color, Cx, El, GridRow, Ime, ImePurpose, KeyEvent, OptionAsAlt, Side, TextStyle, Tx, Waker,
    grid,
};

use theme::{BG, CELL_H, CELL_W, FAMILY, FG, FONT_SIZE, Rgb};
use vt::{Handle, PlainRow};

/// Window size in points.
const SIZE: (f32, f32) = (960.0, 600.0);

/// How long the PTY must stay quiet before a headless capture counts the screen as settled.
const QUIET: Duration = Duration::from_millis(400);

static FONTS: &[&[u8]] = &[
    include_bytes!("../fonts/JetBrainsMono-Regular.ttf"),
    include_bytes!("../fonts/JetBrainsMono-Bold.ttf"),
];

/// A scene's name and how it sets up the state.
type Scene = (&'static str, fn(&mut State));

/// Commands the snapshot scenes run instead of the login shell.
const SCENES: &[Scene] = &[
    ("basics", |s| s.argv = sh(BASICS)),
    ("vim", |s| {
        s.argv = sh("exec vim -u NONE -n -c 'syntax on' scripts/reference/fixture.txt")
    }),
    ("btop", |s| s.argv = sh("exec btop")),
    ("lazygit", |s| s.argv = sh(LAZYGIT)),
    ("zellij", |s| s.argv = sh(ZELLIJ)),
    ("keyboard", |s| s.argv = sh(KEYBOARD)),
];

/// Echoes typed input; its script types Spanish accents through the input method and leaves a
/// composition open.
const KEYBOARD: &str = "printf 'teclado: '; exec cat";

/// lazygit on a small repository with fixed history and a fresh config, as the reference.
const LAZYGIT: &str = r#"work=$(mktemp -d); repo="$work/repo"; git init -q -b main "$repo"
for n in 1 2 3; do
  echo "line $n" >>"$repo/notes.txt"; git -C "$repo" add notes.txt
  GIT_AUTHOR_DATE="2026-01-0${n}T12:00:00Z" GIT_COMMITTER_DATE="2026-01-0${n}T12:00:00Z" \
    git -C "$repo" -c user.name=reference -c user.email=reference@example.com commit -q -m "docs: add line $n"
done
echo draft >"$repo/draft.txt"; mkdir -p "$work/lazygit"
printf 'startuppopupversion: 5\nlastversion: %s\n' "$(lazygit --version | sed -n 's/.*, version=\([^,]*\),.*/\1/p')" >"$work/lazygit/state.yml"
: >"$work/lazygit/config.yml"; cd "$repo" && exec lazygit --use-config-dir "$work/lazygit""#;

/// Zellij with a plain prompt; the session quits when the terminal closes.
const ZELLIJ: &str = "cd /tmp && PS1='$ ' exec zellij options --default-shell /bin/sh --show-startup-tips false \
    --show-release-notes false --on-force-close quit";

/// Colors, attributes, wide glyphs and box drawing, then `cat` to echo scripted input.
const BASICS: &str = r#"printf '\033[1mbold\033[0m \033[31mred\033[0m \033[32mgreen\033[0m \033[38;5;214m256-color\033[0m \033[38;2;97;175;239mtruecolor\033[0m \033[7minverse\033[0m\r\n'
for i in $(seq 0 15); do printf "\033[48;5;${i}m  "; done; printf '\033[0m\r\n'
printf '┌──────┐ ▁▂▃▄▅▆▇█ λ → 漢字 ✓\r\n└──────┘\r\n'
exec cat"#;

fn sh(script: &str) -> Vec<String> {
    vec!["/bin/sh".into(), "-c".into(), script.into()]
}

struct State {
    /// Command to run; the login shell when empty.
    argv: Vec<String>,
    term: Option<Handle>,
    cols: u16,
    rows: Vec<Rc<GridRow>>,
    /// Grid size last asked of the terminal thread.
    requested: Cell<(u16, u16)>,
    /// Cursor column and row, where the input method composes.
    cursor: (u16, u16),
    /// What the input method is composing, drawn at the cursor until it commits.
    preedit: String,
}

fn grid_size((w, h): (f32, f32)) -> (u16, u16) {
    (((w / CELL_W) as u16).max(2), ((h / CELL_H) as u16).max(1))
}

fn init() -> State {
    let (cols, rows) = grid_size(SIZE);
    State {
        argv: Vec::new(),
        term: None,
        cols,
        rows: (0..rows).map(|_| Rc::new(empty_row())).collect(),
        requested: Cell::new((cols, rows)),
        cursor: (0, 0),
        preedit: String::new(),
    }
}

fn setup(s: &mut State, wake: Waker) {
    let (cols, rows) = s.requested.get();
    match vt::spawn(&s.argv, cols, rows, wake) {
        Ok(term) => s.term = Some(term),
        Err(e) => eprintln!("terminal: cannot start the shell: {e}"),
    }
}

fn poll(s: &mut State, _: f64, tx: &mut Tx) -> bool {
    let Some(term) = &s.term else { return false };
    let mut changed = false;
    while let Some(batch) = term.try_recv() {
        s.cols = batch.cols;
        if let Some(cursor) = batch.cursor {
            s.cursor = cursor;
        }
        s.rows.resize_with(usize::from(batch.rows), || Rc::new(empty_row()));
        for row in batch.changed {
            if let Some(slot) = s.rows.get_mut(usize::from(row.y)) {
                *slot = Rc::new(grid_row(row));
            }
        }
        changed = true;
    }
    if term.exited.load(std::sync::atomic::Ordering::Acquire) {
        tx.quit();
    }
    changed
}

fn on_key(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    match (&s.term, keys::input(ev, tx.key_base())) {
        (Some(term), Some(input)) => {
            term.key(input);
            true
        }
        _ => false,
    }
}

/// Dead keys and other compositions: the preedit is drawn at the cursor, the commit is typed.
fn on_ime(s: &mut State, ev: &Ime, _: &mut Tx) -> bool {
    match ev {
        Ime::Preedit(text, ..) => s.preedit.clone_from(text),
        Ime::Commit(text) => {
            s.preedit.clear();
            if let Some(term) = &s.term {
                term.text(text.clone());
            }
        }
        Ime::Disabled => s.preedit.clear(),
        _ => return false,
    }
    true
}

/// The input method's caret on the cursor cell, with the composition so far. Left Option is Meta
/// there; right Option keeps the layout's characters and dead keys.
fn caret(s: &State) -> El {
    let (x, y) = (f32::from(s.cursor.0) * CELL_W, f32::from(s.cursor.1) * CELL_H);
    let cols = s.preedit.chars().count() as f32;
    let mut caret = rune::col()
        .key("ime-caret")
        .anchored_rect([x, y, 0.0, CELL_H], Side::Right, Align::Start, 0.0)
        .size((cols * CELL_W).max(1.0), CELL_H)
        .ime_cursor()
        .ime_option_as_alt_mode(OptionAsAlt::Left)
        .ime_purpose(ImePurpose::Terminal);
    if !s.preedit.is_empty() {
        let underline = rune::el().size(cols * CELL_W, 1.0).fill(color(FG));
        caret = caret
            .fill(color(BG))
            .child(rune::text(s.preedit.as_str()).font(style()).color(color(FG)))
            .child(underline);
    }
    caret
}

fn view(s: &State, cx: &mut Cx<State>) -> El {
    let size = grid_size(cx.window_size());
    if size != s.requested.get()
        && let Some(term) = &s.term
    {
        term.resize(size.0, size.1);
        s.requested.set(size);
    }
    let (w, h) = (f32::from(s.cols) * CELL_W, s.rows.len() as f32 * CELL_H);
    let screen = grid(s.cols, CELL_W, CELL_H, s.rows.clone()).key("grid").size(w, h);
    rune::el()
        .key("root")
        .w_full()
        .h_full()
        .fill(color(BG))
        .child(screen)
        .child(caret(s))
}

fn style() -> TextStyle {
    TextStyle::new(FONT_SIZE, 400.0).family(rune::Family::Mono).lh(CELL_H)
}

fn color(c: Rgb) -> Color {
    Color::srgb_u8(c[0], c[1], c[2])
}

fn empty_row() -> GridRow {
    GridRow::new(String::new(), Vec::new(), style())
}

fn grid_row(p: PlainRow) -> GridRow {
    let spans = p
        .spans
        .into_iter()
        .map(|(a, b, c, bold)| {
            let mut s = Span::new(a, b);
            s.color = Some(color(c));
            if bold { s.bold() } else { s }
        })
        .collect();
    let mut row = GridRow::new(p.text, spans, style()).byte_order(true);
    for (a, b, c) in p.fills {
        row = row.fill(a, b, color(c));
    }
    for (x, text, c) in p.pinned {
        row = row.cell(x, 2, text, style(), color(c));
    }
    row
}

fn main() {
    let spec = AppSpec {
        fonts: FONTS,
        families: (FAMILY, FAMILY),
        scenes: SCENES,
        setup: Some(setup),
        poll: Some(poll),
        on_key: Some(on_key),
        ..AppSpec::new(env!("CARGO_PKG_NAME"), SIZE, init, view)
    };
    App::new(spec)
        .on_ime(on_ime)
        .settle_ready(Duration::from_secs(5), |s: &State| {
            s.term.as_ref().is_none_or(|t| t.is_quiet(QUIET))
        })
        .run();
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Env, Runtime};

    #[test]
    fn the_grid_fits_the_window() {
        let env = Env {
            system_dark: true,
            scale: 2.0,
        };
        let mut rt = Runtime::new(init(), view, SIZE, env);
        rt.frame(0.0);
        let (rect, _) = rt.presented("grid").expect("grid is presented");
        let (cols, rows) = grid_size(SIZE);
        assert!((rect[2] - f32::from(cols) * CELL_W).abs() < 0.01);
        assert_eq!(rect[3], f32::from(rows) * CELL_H);
        assert!(rect[2] <= SIZE.0 && rect[3] <= SIZE.1);
    }
}
