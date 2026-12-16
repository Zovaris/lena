//! The terminal's macOS app: one Rune window showing a shell on a PTY.
//!
//! `cargo run` opens the window. With `--features tooling`, `cargo run --features tooling --
//! --snap out.png --scene basics --realtime --settle` renders a scene headless; see `cargo xtask
//! snapshot`.

mod keys;
mod selection;
mod theme;
mod vt;

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use ghostty_vt::key::Mods as VMods;
use ghostty_vt::mouse::Action;
use rune::text::Span;
use rune::{
    Align, App, AppSpec, Color, Cx, Drag, El, GridRow, Ime, ImePurpose, Key, KeyEvent, OptionAsAlt, Phase, Side,
    TextStyle, Tx, Waker, grid,
};

use selection::{HIGHLIGHT, Point, Selection, Unit};
use theme::{BG, CELL_H, CELL_W, FAMILY, FG, FONT_SIZE, Rgb};
use vt::{Handle, MouseInput, PlainRow};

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
    ("selection", |s| {
        s.argv = sh(BASICS);
        s.selection = Some(Selection {
            anchor: (5, 0),
            head: (40, 2),
            unit: Unit::Cell,
        });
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
    /// The rows as the terminal sent them, redrawn with the highlight while selected.
    plain: Vec<PlainRow>,
    /// Each row's characters, one per column, for selecting words and copying.
    lines: Vec<Vec<char>>,
    selection: Option<Selection>,
    /// Whether the press being dragged is reported to the app instead of selecting.
    reporting: bool,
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
        plain: Vec::new(),
        lines: Vec::new(),
        selection: None,
        reporting: false,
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
        let rows = usize::from(batch.rows);
        s.rows.resize_with(rows, || Rc::new(empty_row()));
        s.plain.resize_with(rows, PlainRow::default);
        s.lines.resize_with(rows, Vec::new);
        for row in batch.changed {
            let y = usize::from(row.y);
            if y >= rows {
                continue;
            }
            let line = chars(&row);
            if s.lines[y].iter().any(|c| !c.is_whitespace())
                && line != s.lines[y]
                && let Some(sel) = s.selection
                && sel.columns(&s.lines, row.y, s.cols).is_some()
            {
                s.selection = None;
            }
            s.rows[y] = Rc::new(grid_row(&row, None));
            s.lines[y] = line;
            s.plain[y] = row;
        }
        changed = true;
    }
    if term.exited.load(std::sync::atomic::Ordering::Acquire) {
        tx.quit();
    }
    changed
}

fn on_key(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if let Key::Command(c) = &ev.key
        && !ev.mods.ctrl
    {
        match c {
            'c' => {
                let Some(sel) = s.selection else { return false };
                tx.copy(sel.text(&s.lines));
                return true;
            }
            'v' => {
                tx.read_clipboard(|s: &mut State, content, _| {
                    if let Some(term) = &s.term
                        && !content.text().is_empty()
                    {
                        s.selection = None;
                        term.paste(content.text().to_owned());
                    }
                });
                return true;
            }
            _ => {}
        }
    }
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

/// The cell under a point in the grid's own points, clamped to the screen.
fn cell_at(s: &State, x: f32, y: f32) -> Point {
    let col = (x / CELL_W).max(0.0) as u16;
    let row = (y / CELL_H).max(0.0) as u16;
    let last_row = (s.rows.len() as u16).saturating_sub(1);
    (col.min(s.cols.saturating_sub(1)), row.min(last_row))
}

/// A press and drag on the grid: reported to the app when it asked for mouse reports and Shift
/// is up, otherwise a selection by cells, words (double click) or lines (triple click).
fn on_drag(s: &mut State, d: &Drag) {
    let at = cell_at(s, d.x, d.y);
    let mods = d.press_mods();
    if d.phase == Phase::Down {
        s.reporting = !mods.shift && s.term.as_ref().is_some_and(Handle::mouse_tracking);
        s.selection = (!s.reporting).then(|| Selection::new(at, Unit::from_clicks(d.clicks)));
    }
    if s.reporting {
        let action = match d.phase {
            Phase::Down => Action::Press,
            Phase::Move => Action::Motion,
            _ => Action::Release,
        };
        let mut vmods = VMods::empty();
        vmods.set(VMods::CTRL, mods.ctrl);
        vmods.set(VMods::ALT, mods.alt);
        if let Some(term) = &s.term {
            term.mouse(MouseInput {
                action,
                x: d.x,
                y: d.y,
                mods: vmods,
            });
        }
        return;
    }
    let Some(sel) = &mut s.selection else { return };
    sel.head = at;
    if d.phase != Phase::Down && d.phase != Phase::Move && sel.is_empty() {
        s.selection = None;
    }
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
    let rows = match s.selection {
        None => s.rows.clone(),
        Some(sel) => (0..s.rows.len())
            .map(|y| {
                let cols = sel.columns(&s.lines, y as u16, s.cols);
                match (cols, s.plain.get(y)) {
                    (Some(cols), Some(plain)) => Rc::new(grid_row(plain, Some(cols))),
                    (Some(cols), None) => Rc::new(empty_row().fill(cols.0, cols.1, color(HIGHLIGHT))),
                    (None, _) => s.rows[y].clone(),
                }
            })
            .collect(),
    };
    let screen = grid(s.cols, CELL_W, CELL_H, rows)
        .key("grid")
        .size(w, h)
        .on_drag(|s: &mut State, d: &mut Drag, _: &mut Tx| on_drag(s, d));
    rune::el()
        .key("root")
        .w_full()
        .h_full()
        .fill(color(BG))
        .child(screen)
        .child(caret(s))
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

/// Each column's character, the first of a pinned cell's text in its column.
fn chars(p: &PlainRow) -> Vec<char> {
    let mut line: Vec<char> = p.text.chars().collect();
    for (x, text, _) in &p.pinned {
        if let (Some(slot), Some(c)) = (line.get_mut(usize::from(*x)), text.chars().next()) {
            *slot = c;
        }
    }
    line
}

/// The row to draw for `p`, with the columns in `selected` highlighted.
fn grid_row(p: &PlainRow, selected: Option<(u16, u16)>) -> GridRow {
    let spans = p
        .spans
        .iter()
        .map(|&(a, b, c, bold)| {
            let mut s = Span::new(a, b);
            s.color = Some(color(c));
            if bold { s.bold() } else { s }
        })
        .collect();
    let mut row = GridRow::new(p.text.clone(), spans, style()).byte_order(true);
    for &(a, b, c) in &p.fills {
        row = row.fill(a, b, color(c));
    }
    if let Some((a, b)) = selected {
        row = row.fill(a, b, color(HIGHLIGHT));
    }
    for (x, text, c) in &p.pinned {
        row = row.cell(*x, 2, text.clone(), style(), color(*c));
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

    fn at(col: f32, row: f32) -> (f32, f32) {
        ((col + 0.5) * CELL_W, (row + 0.5) * CELL_H)
    }

    #[test]
    fn dragging_over_the_grid_selects_and_a_click_clears() {
        let env = Env {
            system_dark: true,
            scale: 2.0,
        };
        let mut rt = Runtime::new(init(), view, SIZE, env);
        rt.frame(0.0);
        let (x, y) = at(2.0, 1.0);
        rt.pointer_down(x, y);
        rt.frame(0.016);
        for (i, col) in [3.0, 5.0, 6.0].into_iter().enumerate() {
            let (x, y) = at(col, 3.0);
            rt.pointer_move(x, y);
            rt.frame(0.032 + 0.016 * i as f64);
        }
        let (x, y) = at(6.0, 3.0);
        rt.pointer_up(x, y);
        rt.frame(0.1);
        let sel = rt.state.selection.expect("the drag selected");
        assert_eq!((sel.anchor, sel.head, sel.unit), ((2, 1), (6, 3), Unit::Cell));

        let (x, y) = at(9.0, 9.0);
        rt.pointer_down(x, y);
        rt.frame(2.0);
        rt.pointer_up(x, y);
        rt.frame(2.016);
        assert_eq!(rt.state.selection, None, "a click without a drag clears the selection");
    }
}
