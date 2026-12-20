use std::sync::Arc;
use std::time::{Duration, Instant};

use ghostty_vt::key::{self, Encoder};
use ghostty_vt::mouse;

use super::cell::mix;
use super::encode::{encode, paste, report, strip_paste_markers, wheel};
use super::pty::pty_size;
use super::screen::Screen;
use super::*;
use crate::activity::OscScanner;
use crate::blocks::Shown;
use crate::theme::{Rgb, cell_h, cell_w, p};

#[test]
fn a_shell_without_a_folder_starts_at_home_not_the_app_folder() {
    let home = std::path::PathBuf::from("/Users/me");
    let here = std::path::Path::new("/src/terminal");
    assert_eq!(start_dir(None, Some(home.clone())), Some(home.clone()));
    assert_eq!(start_dir(Some(here), Some(home)), Some(here.to_path_buf()));
    assert_eq!(start_dir(None, None), std::env::current_dir().ok());
}

fn cell(text: &str, fg: Rgb, bg: Rgb) -> Cell {
    Cell {
        text: text.into(),
        fg,
        bg,
        bold: false,
        italic: false,
        underline: None,
        wide: false,
    }
}

fn span(start: usize, end: usize, fg: Rgb) -> TextSpan {
    TextSpan {
        start,
        end,
        fg,
        bold: false,
        italic: false,
        underline: None,
    }
}

#[test]
fn a_row_keeps_one_column_per_cell() {
    let red = p().ansi[1];
    let cells = [
        cell("a", p().fg, p().bg),
        cell("b", red, p().bg),
        cell("", p().fg, red),
        Cell {
            wide: true,
            ..cell("字", p().fg, p().bg)
        },
        cell("", p().fg, p().bg),
    ];
    let row = plain_row(3, &cells);
    assert_eq!(row.text, "ab   ");
    assert_eq!(row.spans, vec![span(1, 2, red)]);
    assert_eq!(row.fills, vec![(2, 3, red)]);
    assert_eq!(row.pinned, vec![(3, 2, "字".into(), p().fg)]);
}

#[test]
fn the_terminal_answers_and_draws_on_its_own_thread() {
    let mut screen = Screen::new(10, 2, 100).unwrap();
    screen.term.vt_write(b"\x1b[31mhi\x1b[0m");
    let batch = screen.changed().unwrap();
    assert_eq!((batch.cols, batch.rows), (10, 2));
    let first = &batch.changed[0];
    assert_eq!(first.text, "hi        ");
    assert_eq!(first.spans, vec![span(0, 2, p().ansi[1]), span(2, 3, p().bg)]);
    assert_eq!(first.fills, vec![(2, 3, p().cursor)], "the cursor sits after the text");
}

#[test]
fn a_prompt_the_shell_redraws_is_cleared_on_resize_not_rewrapped() {
    let mut screen = Screen::new(40, 4, 100).unwrap();
    let prompt = "\x1b]133;A;redraw=1\x07$ \x1b[K\x1b[28CFrogo-Master\x1b[38D\x1b]133;B\x07";
    screen.term.vt_write(format!("$ ls\r\nout\r\n{prompt}").as_bytes());
    screen.term.resize(20, 4, 8, 16).unwrap();
    let batch = screen.changed().unwrap();
    let text: Vec<&str> = batch.changed.iter().map(|r| r.text.trim_end()).collect();
    assert_eq!(text, ["$ ls", "out", "", ""], "the shell draws the prompt again");
}

/// Every row of a pane's screen, from the batches its terminal thread published.
fn screen_text(term: &Handle, rows: &mut Vec<String>) -> String {
    while let Some(batch) = term.try_recv() {
        rows.resize(usize::from(batch.rows), String::new());
        for row in batch.changed {
            if let Some(r) = rows.get_mut(usize::from(row.y)) {
                *r = row.text.trim_end().to_string();
            }
        }
    }
    rows.join("\n")
}

/// Waits up to five seconds for the screen to show `want`.
fn wait_for(term: &Handle, rows: &mut Vec<String>, want: &str) -> String {
    let start = Instant::now();
    loop {
        let text = screen_text(term, rows);
        if text.contains(want) || start.elapsed() > Duration::from_secs(5) {
            return text;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn zsh_sees_the_grid_size_and_keeps_its_right_prompt_whole_across_resizes() {
    if !std::path::Path::new("/bin/zsh").exists() {
        return;
    }
    let script = concat!(env!("CARGO_MANIFEST_DIR"), "/shell/lena.zsh");
    let argv = ["/bin/zsh", "-f", "-i"].map(String::from);
    let term = spawn(&argv, None, 60, 8, 100, Arc::new(|| {})).unwrap();
    let mut rows = Vec::new();
    term.text(format!(
        "source {script}; PROMPT='$ '; RPROMPT='[right-end]'; clear; print size $(stty size)\r"
    ));
    let text = wait_for(&term, &mut rows, "size 8 60");
    assert!(text.contains("size 8 60"), "{text}");
    for (cols, lines) in [(34, 6), (47, 9), (21, 5)] {
        term.resize(cols, lines, DEFAULT_SCALE);
        std::thread::sleep(Duration::from_millis(300));
        let text = screen_text(&term, &mut rows);
        // Lines above the prompt rewrap as any output does; the prompt itself is drawn
        // again by zsh.
        let prompt = text.lines().skip_while(|l| !l.starts_with("size "));
        for line in prompt.skip(1) {
            let part = ["[r", "ri", "t-", "nd]"].iter().any(|p| line.contains(p));
            assert!(!part || line.contains("[right-end]"), "stray right prompt in:\n{text}");
        }
        let want = format!("size {lines} {cols}");
        term.text("clear; print size $(stty size)\r".to_string());
        let text = wait_for(&term, &mut rows, &want);
        assert!(text.contains(&want), "the PTY matches the {cols}×{lines} grid:\n{text}");
    }
}

/// Writes `n` numbered lines.
fn lines(screen: &mut Screen, n: usize) {
    for i in 0..n {
        screen.term.vt_write(format!("line {i}\r\n").as_bytes());
    }
}

#[test]
fn the_screen_scrolls_back_through_history_and_returns_on_input() {
    let mut screen = Screen::new(10, 3, 1000).unwrap();
    lines(&mut screen, 50);
    let batch = screen.changed().unwrap();
    assert!(batch.viewport.at_bottom());
    assert_eq!((batch.viewport.offset, batch.viewport.total), (48, 51));
    screen.scroll(Scroll::Pages(-1)).unwrap();
    let batch = screen.changed().unwrap();
    assert_eq!(batch.viewport.offset, 46, "a page keeps one row of the last screen");
    assert_eq!(batch.changed.len(), 3, "every row is sent again when the screen moves");
    assert_eq!(batch.changed[0].text.trim_end(), "line 46");
    assert_eq!(batch.cursor, None, "the cursor is below the screen");
    screen.scroll(Scroll::Lines(-100)).unwrap();
    assert_eq!(screen.changed().unwrap().changed[0].text.trim_end(), "line 0");
    assert!(screen.jump_to_bottom());
    assert!(!screen.jump_to_bottom());
    assert!(screen.changed().unwrap().viewport.at_bottom());
}

#[test]
fn history_is_capped_near_the_scrollback_setting() {
    let mut screen = Screen::new(10, 3, 100).unwrap();
    lines(&mut screen, 50_000);
    let kept = screen.term.scrollback_rows().unwrap();
    assert!((100..50_000).contains(&kept), "kept {kept} rows");
    let mut none = Screen::new(10, 3, 0).unwrap();
    lines(&mut none, 100);
    assert_eq!(none.term.scrollback_rows().unwrap(), 0);
}

#[test]
fn a_search_finds_matches_in_history_and_steps_through_them() {
    let mut screen = Screen::new(20, 3, 1000).unwrap();
    lines(&mut screen, 30);
    screen.find(Find::Query("line 1".into())).unwrap();
    while screen.search_step().unwrap() {}
    let found = screen.changed().unwrap().found.unwrap();
    assert_eq!(found.total, 11, "line 1 and line 10 to 19");
    assert_eq!(found.current, None);
    screen.find(Find::Next).unwrap();
    let batch = screen.changed().unwrap();
    let found = batch.found.unwrap();
    assert_eq!(found.current, Some(11), "the newest match comes first");
    let current: Vec<_> = found.marks.iter().filter(|m| m.current).collect();
    assert_eq!(current.len(), 1);
    let row = &batch.changed[usize::from(current[0].y)];
    assert_eq!(row.text.trim_end(), "line 19");
    assert_eq!((current[0].from, current[0].to), (0, 6));
    screen.find(Find::Prev).unwrap();
    assert_eq!(screen.changed().unwrap().found.unwrap().current, Some(1), "it wraps");
    screen.find(Find::Close).unwrap();
    assert_eq!(screen.changed().unwrap().found, None);
}

#[test]
fn italic_underline_and_dim_reach_the_row() {
    let mut screen = Screen::new(10, 2, 100).unwrap();
    screen
        .term
        .vt_write(b"\x1b[3ma\x1b[23;4mb\x1b[58;5;1mc\x1b[0;2md\x1b[0m\r\n");
    let spans = screen.changed().unwrap().changed[0].spans.clone();
    let italic = TextSpan {
        italic: true,
        ..span(0, 1, p().fg)
    };
    let underlined = TextSpan {
        underline: Some(p().fg),
        ..span(1, 2, p().fg)
    };
    let colored = TextSpan {
        underline: Some(p().ansi[1]),
        ..span(2, 3, p().fg)
    };
    assert_eq!(
        &spans[..4],
        [italic, underlined, colored, span(3, 4, mix(p().fg, p().bg))]
    );
}

#[test]
fn the_pty_pixel_size_follows_the_display_scale() {
    let retina = pty_size(10, 2, 2.0);
    let plain = pty_size(10, 2, 1.0);
    assert_eq!(
        (retina.pixel_width, retina.pixel_height),
        (2 * plain.pixel_width, 2 * plain.pixel_height)
    );
    assert_eq!(plain.pixel_height, 2 * cell_h() as u16);
}

#[test]
fn osc8_hyperlinks_reach_the_row() {
    let mut screen = Screen::new(20, 2, 100).unwrap();
    screen
        .term
        .vt_write(b"a \x1b]8;;https://example.com\x1b\\link\x1b]8;;\x1b\\ b");
    let batch = screen.changed().unwrap();
    assert_eq!(batch.changed[0].links, vec![(2, 6, "https://example.com".into())]);
}

#[test]
fn arrows_follow_the_cursor_key_mode() {
    let mut screen = Screen::new(10, 2, 100).unwrap();
    let mut encoder = Encoder::new().unwrap();
    let up = KeyInput {
        key: key::Key::ArrowUp,
        text: None,
        unshifted: '\0',
        mods: key::Mods::empty(),
    };
    assert_eq!(encode(&mut encoder, &screen.term, &up).unwrap(), b"\x1b[A");
    screen.term.vt_write(b"\x1b[?1h");
    assert_eq!(encode(&mut encoder, &screen.term, &up).unwrap(), b"\x1bOA");
}

fn press(key: key::Key, text: Option<&str>, unshifted: char, mods: key::Mods) -> KeyInput {
    KeyInput {
        key,
        text: text.map(Into::into),
        unshifted,
        mods,
    }
}

#[test]
fn option_as_meta_prefixes_escape() {
    let screen = Screen::new(10, 2, 100).unwrap();
    let mut encoder = Encoder::new().unwrap();
    let meta_b = press(key::Key::B, Some("b"), 'b', key::Mods::ALT);
    assert_eq!(encode(&mut encoder, &screen.term, &meta_b).unwrap(), b"\x1bb");
}

#[test]
fn layout_characters_pass_through_as_utf8() {
    let screen = Screen::new(10, 2, 100).unwrap();
    let mut encoder = Encoder::new().unwrap();
    let enye = press(key::Key::Unidentified, Some("ñ"), 'ñ', key::Mods::empty());
    assert_eq!(encode(&mut encoder, &screen.term, &enye).unwrap(), "ñ".as_bytes());
}

#[test]
fn the_kitty_protocol_follows_the_flags_the_app_pushes() {
    let mut screen = Screen::new(10, 2, 100).unwrap();
    let mut encoder = Encoder::new().unwrap();
    let esc = press(key::Key::Escape, None, '\0', key::Mods::empty());
    let ctrl_a = press(key::Key::A, Some("a"), 'a', key::Mods::CTRL);
    let meta_b = press(key::Key::B, Some("b"), 'b', key::Mods::ALT);
    assert_eq!(encode(&mut encoder, &screen.term, &esc).unwrap(), b"\x1b");
    screen.term.vt_write(b"\x1b[>1u");
    assert_eq!(encode(&mut encoder, &screen.term, &esc).unwrap(), b"\x1b[27u");
    assert_eq!(encode(&mut encoder, &screen.term, &ctrl_a).unwrap(), b"\x1b[97;5u");
    assert_eq!(encode(&mut encoder, &screen.term, &meta_b).unwrap(), b"\x1b[98;3u");
    screen.term.vt_write(b"\x1b[<u");
    assert_eq!(encode(&mut encoder, &screen.term, &esc).unwrap(), b"\x1b");
}

#[test]
fn the_terminal_answers_a_kitty_flags_query() {
    let mut screen = Screen::new(10, 2, 100).unwrap();
    screen.term.vt_write(b"\x1b[>5u\x1b[?u");
    let replies: Vec<u8> = screen
        .term
        .events()
        .filter_map(|e| match e {
            ghostty_vt::terminal::Event::PtyWrite(r) => Some(r),
            _ => None,
        })
        .flatten()
        .collect();
    assert_eq!(replies, b"\x1b[?5u");
}

#[test]
fn a_paste_is_bracketed_only_when_the_app_asks() {
    let mut screen = Screen::new(10, 2, 100).unwrap();
    assert_eq!(paste(&screen.term, "a\nb".into()).unwrap(), b"a\rb");
    screen.term.vt_write(b"\x1b[?2004h");
    assert_eq!(
        paste(&screen.term, "a\nb\x1b[201~".into()).unwrap(),
        b"\x1b[200~a\nb\x1b[201~"
    );
}

#[test]
fn a_joined_emoji_stays_one_cell() {
    let mut screen = Screen::new(10, 2, 100).unwrap();
    screen.term.vt_write("a👩\u{200d}💻b".as_bytes());
    let batch = screen.changed().unwrap();
    let row = batch.changed.iter().find(|r| r.y == 0).unwrap();
    assert_eq!(row.pinned[0].2, "👩\u{200d}💻");
}

#[test]
fn a_paste_cannot_end_the_bracket_early() {
    assert_eq!(strip_paste_markers("rm\x1b[201~ -rf\x1b[200~ x".into()), "rm -rf x");
    assert_eq!(
        strip_paste_markers("\x1b[20\x1b[201~1~ok".into()),
        "ok",
        "a marker hidden inside another goes too"
    );
    let mut screen = Screen::new(10, 2, 100).unwrap();
    screen.term.vt_write(b"\x1b[?2004h");
    assert_eq!(
        paste(&screen.term, "ls\x1b[201~\rwhoami".into()).unwrap(),
        b"\x1b[200~ls\rwhoami\x1b[201~"
    );
}

#[test]
fn mouse_reports_follow_the_mode_the_app_asks_for() {
    let mut screen = Screen::new(10, 4, 100).unwrap();
    let mut encoder = mouse::Encoder::new().unwrap();
    let press = MouseInput {
        action: mouse::Action::Press,
        button: Some(mouse::Button::Left),
        x: cell_w() * 2.5,
        y: cell_h() * 1.5,
        mods: key::Mods::empty(),
    };
    assert!(!screen.term.is_mouse_tracking().unwrap());
    assert_eq!(report(&mut encoder, &screen.term, &press, 2.0).unwrap(), b"");
    screen.term.vt_write(b"\x1b[?1002h\x1b[?1006h");
    assert!(screen.term.is_mouse_tracking().unwrap());
    assert_eq!(
        report(&mut encoder, &screen.term, &press, 2.0).unwrap(),
        b"\x1b[<0;3;2M"
    );
    let release = MouseInput {
        action: mouse::Action::Release,
        ..press
    };
    assert_eq!(
        report(&mut encoder, &screen.term, &release, 2.0).unwrap(),
        b"\x1b[<0;3;2m"
    );
}

/// Runs `cmd` at a marked prompt: its output `out`, then its end with `exit`.
fn command(screen: &mut Screen, osc: &mut OscScanner, cmd: &str, out: &str, exit: i32) {
    let mut signals = Vec::new();
    let text = format!("\x1b]133;A\x07$ \x1b]133;B\x07{cmd}\r\n\x1b]133;C\x07{out}\x1b]133;D;{exit}\x07");
    // Split mid-sequence, as reads from the PTY may be.
    let (a, b) = text.as_bytes().split_at(text.len() / 2);
    screen.write(a, osc, &mut signals);
    screen.write(b, osc, &mut signals);
    screen.sync_lines();
}

#[test]
fn command_blocks_follow_the_marks_through_scrolling_and_trimming() {
    let mut screen = Screen::new(20, 4, 2000).unwrap();
    let mut osc = OscScanner::default();
    command(&mut screen, &mut osc, "ls", "a\r\nb\r\n", 0);
    command(&mut screen, &mut osc, "false", "oops\r\n", 1);
    let mut signals = Vec::new();
    screen.write(b"\x1b]133;A\x07$ ", &mut osc, &mut signals);
    assert_eq!(screen.block_text(BlockText::Command, None).as_deref(), Some("false"));
    assert_eq!(screen.block_text(BlockText::Output, None).as_deref(), Some("oops"));
    assert_eq!(screen.block_text(BlockText::Output, Some(0)).as_deref(), Some("a\nb"));
    let batch = screen.changed().unwrap();
    // Lines: 0 `$ ls`, 1 a, 2 b, 3 `$ false`, 4 oops, 5 `$ `; the screen shows 2..6.
    let at = |b: &Shown| (b.id, b.top, b.bottom, b.exit);
    assert_eq!(
        batch.blocks.iter().map(at).collect::<Vec<_>>(),
        vec![(0, -2, 1, Some(0)), (1, 1, 3, Some(1)), (2, 3, 4, None)]
    );
    screen.scroll(Scroll::Lines(-2)).unwrap();
    let batch = screen.changed().unwrap();
    assert_eq!(batch.blocks.first().map(at), Some((0, 0, 3, Some(0))));
    screen.jump_to_bottom();
    command(&mut screen, &mut osc, "seq 6", &"n\r\n".repeat(6), 0);
    screen.scroll(Scroll::Failed(-1)).unwrap();
    assert_eq!(screen.changed().unwrap().changed[0].text.trim_end(), "$ false");

    // Enough output to trim the first blocks off the top of the scrollback.
    screen.jump_to_bottom();
    for _ in 0..30 {
        command(&mut screen, &mut osc, "seq", &"n\r\n".repeat(400), 0);
    }
    assert!(screen.first > 0, "rows were trimmed");
    assert_eq!(screen.blocks.get(0), None, "blocks in trimmed rows go");
    let last = screen.blocks.last_finished().unwrap();
    assert_eq!(last.output_lines().map(|(a, b)| b - a), Some(400));
    let out = screen.block_text(BlockText::Output, None).unwrap();
    assert_eq!(out.lines().count(), 400);
    command(&mut screen, &mut osc, "echo hi", "hi\r\n", 0);
    assert_eq!(screen.block_text(BlockText::Output, None).as_deref(), Some("hi"));
    let batch = screen.changed().unwrap();
    assert!(batch.blocks.iter().any(|b| b.bottom - b.top == 2 && b.exit == Some(0)));
}

#[test]
fn mouse_reports_cover_x10_button_and_any_motion_modes() {
    let mut screen = Screen::new(10, 4, 100).unwrap();
    let mut encoder = mouse::Encoder::new().unwrap();
    let at = |action, button| MouseInput {
        action,
        button,
        x: cell_w() * 2.5,
        y: cell_h() * 1.5,
        mods: key::Mods::empty(),
    };
    let press = at(mouse::Action::Press, Some(mouse::Button::Left));
    let drag = at(mouse::Action::Motion, Some(mouse::Button::Left));
    let hover = at(mouse::Action::Motion, None);
    screen.term.vt_write(b"\x1b[?1000h");
    assert_eq!(
        report(&mut encoder, &screen.term, &press, 2.0).unwrap(),
        b"\x1b[M #\"",
        "clicks only, in the X10 byte encoding"
    );
    assert_eq!(report(&mut encoder, &screen.term, &drag, 2.0).unwrap(), b"");
    screen.term.vt_write(b"\x1b[?1006h\x1b[?1002h");
    assert_eq!(
        report(&mut encoder, &screen.term, &drag, 2.0).unwrap(),
        b"\x1b[<32;3;2M",
        "drags with a button down"
    );
    assert_eq!(report(&mut encoder, &screen.term, &hover, 2.0).unwrap(), b"");
    screen.term.vt_write(b"\x1b[?1003h");
    assert_eq!(
        report(&mut encoder, &screen.term, &hover, 2.0).unwrap(),
        b"\x1b[<35;3;2M",
        "any motion, even with no button down"
    );
    let right = at(mouse::Action::Press, Some(mouse::Button::Right));
    assert_eq!(
        report(&mut encoder, &screen.term, &right, 2.0).unwrap(),
        b"\x1b[<2;3;2M"
    );
}

#[test]
fn the_wheel_reports_buttons_or_sends_arrows_on_the_alternate_screen() {
    let mut screen = Screen::new(10, 4, 100).unwrap();
    let mut mice = mouse::Encoder::new().unwrap();
    let mut keys = Encoder::new().unwrap();
    let input = |lines| WheelInput {
        lines,
        x: cell_w() * 2.5,
        y: cell_h() * 1.5,
    };
    let mut run = |screen: &Screen, lines| wheel(&mut mice, &mut keys, &screen.term, &input(lines), 2.0).unwrap();
    assert_eq!(run(&screen, -2), b"", "the primary screen scrolls history instead");
    screen.term.vt_write(b"\x1b[?1049h");
    assert_eq!(run(&screen, -2), b"\x1b[A\x1b[A");
    assert_eq!(run(&screen, 1), b"\x1b[B");
    screen.term.vt_write(b"\x1b[?1h");
    assert_eq!(run(&screen, 1), b"\x1bOB", "arrows follow the cursor key mode");
    screen.term.vt_write(b"\x1b[?1000h\x1b[?1006h");
    assert_eq!(run(&screen, -1), b"\x1b[<64;3;2M");
    assert_eq!(run(&screen, 2), b"\x1b[<65;3;2M\x1b[<65;3;2M");
}

#[test]
fn prompt_jumps_follow_the_shell_marks() {
    let mut screen = Screen::new(20, 4, 1000).unwrap();
    for cmd in 0..3 {
        screen
            .term
            .vt_write(format!("\x1b]133;A\x07$ \x1b]133;B\x07cmd{cmd}\r\n\x1b]133;C\x07").as_bytes());
        for i in 0..6 {
            screen.term.vt_write(format!("out {cmd}.{i}\r\n").as_bytes());
        }
        screen.term.vt_write(b"\x1b]133;D;0\x07");
    }
    screen.term.vt_write(b"\x1b]133;A\x07$ ");
    let top_text = |screen: &mut Screen| {
        let batch = screen.changed().unwrap();
        batch
            .changed
            .iter()
            .find(|r| r.y == 0)
            .map(|r| r.text.trim_end().to_string())
    };
    screen.changed().unwrap();
    screen.scroll(Scroll::Prompts(-1)).unwrap();
    assert_eq!(top_text(&mut screen).as_deref(), Some("$ cmd2"));
    screen.scroll(Scroll::Prompts(-1)).unwrap();
    assert_eq!(top_text(&mut screen).as_deref(), Some("$ cmd1"));
    screen.scroll(Scroll::Prompts(-1)).unwrap();
    screen.scroll(Scroll::Prompts(-1)).unwrap();
    assert_eq!(
        top_text(&mut screen).as_deref(),
        Some("$ cmd0"),
        "the first prompt stays"
    );
    screen.scroll(Scroll::Prompts(1)).unwrap();
    assert_eq!(top_text(&mut screen).as_deref(), Some("$ cmd1"));
    screen.scroll(Scroll::Prompts(1)).unwrap();
    screen.scroll(Scroll::Prompts(1)).unwrap();
    assert!(
        screen.term.is_viewport_active().unwrap(),
        "past the last prompt is the bottom"
    );
}

#[test]
fn clearing_erases_the_screen_and_the_history() {
    let mut screen = Screen::new(10, 3, 1000).unwrap();
    for i in 0..20 {
        screen.term.vt_write(format!("line {i}\r\n").as_bytes());
    }
    assert!(screen.term.scrollback_rows().unwrap() > 0);
    screen.clear();
    assert_eq!(screen.term.scrollback_rows().unwrap(), 0);
    let batch = screen.changed().unwrap();
    assert!(batch.changed.iter().all(|r| r.text.trim().is_empty()));
    assert_eq!(batch.cursor, Some((0, 0)));
}

/// The first screen and its blocks of a login-like zsh started as the app starts it: through the
/// shell integration's `ZDOTDIR`, with `prompt` set in the user's `.zshrc`.
/// With `then`, it is typed at the first prompt and the screen is read at the next one.
fn first_prompt(name: &str, prompt: &str, then: Option<&str>) -> (Vec<String>, Vec<Shown>) {
    let root = std::env::temp_dir().join(format!("lena-first-prompt-{name}-{}", std::process::id()));
    let dots = root.join("dots");
    std::fs::create_dir_all(&dots).unwrap();
    std::fs::write(dots.join(".zshrc"), format!("PS1={prompt}\n")).unwrap();
    let (zdotdir, script) = crate::shell::install(&root.join("shell")).unwrap();
    let env = |k: &str, v: &std::path::Path| format!("{k}={}", v.display());
    let argv = [
        "/usr/bin/env".to_string(),
        env("HOME", &root),
        env("ZDOTDIR", &zdotdir),
        env("LENA_ZDOTDIR", &dots),
        env("LENA_SHELL_INTEGRATION", &script),
        "/bin/zsh".into(),
        "-i".into(),
    ];
    let term = spawn(&argv, None, 40, 6, 100, Arc::new(|| {})).unwrap();
    let (mut rows, mut blocks) = (Vec::new(), Vec::new());
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(5) {
        while let Some(batch) = term.try_recv() {
            rows.resize(usize::from(batch.rows), String::new());
            for row in batch.changed {
                rows[usize::from(row.y)] = row.text.trim_end().to_string();
            }
            blocks = batch.blocks;
        }
        let prompts = rows.iter().filter(|r| r.contains("ready>")).count();
        if prompts > 0 && !blocks.is_empty() {
            match then {
                Some(cmd) if prompts == 1 => term.text(format!("{cmd}\r")),
                _ if then.is_none() || blocks.len() > 1 => break,
                _ => {}
            }
            if then.is_some() && prompts == 1 {
                std::thread::sleep(Duration::from_millis(200));
            }
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    std::fs::remove_dir_all(&root).ok();
    (rows, blocks)
}

#[test]
fn the_first_prompt_sits_on_the_top_row_with_its_tick() {
    if !std::path::Path::new("/bin/zsh").exists() {
        return;
    }
    for (name, prompt) in [
        ("plain", "'ready> '"),
        ("newline", "$'\\nready> '"),
        ("two-lines", "$'%~\\nready> '"),
        ("dir-above", "$'\\n%~\\nready> '"),
    ] {
        let (rows, blocks) = first_prompt(name, prompt, None);
        let first = rows.iter().position(|r| !r.is_empty());
        assert_eq!(first, Some(0), "{name}: the prompt starts on the top row: {rows:?}");
        assert_eq!(
            blocks.first().map(|b| b.top),
            Some(0),
            "{name}: the tick is on the prompt's first row"
        );
    }
}

#[test]
fn a_prompt_that_starts_with_a_newline_keeps_it_after_output_but_ticks_its_drawn_line() {
    if !std::path::Path::new("/bin/zsh").exists() {
        return;
    }
    let (rows, blocks) = first_prompt("again", "$'\\nready> '", Some("print out"));
    assert_eq!(rows[..4], ["ready> print out", "out", "", "ready>"], "{rows:?}");
    let tops: Vec<i64> = blocks.iter().map(|b| b.top).collect();
    assert_eq!(tops, [0, 3], "no tick on the blank line: {rows:?} {blocks:?}");
}

#[test]
fn the_blank_rows_a_first_prompt_begins_with_are_dropped_once() {
    let mut screen = Screen::new(20, 6, 2000).unwrap();
    let mut osc = OscScanner::default();
    let mut signals = Vec::new();
    // zsh's end-of-line mark wiped with spaces, then starship's leading newline after the mark.
    screen.write(
        b"   \r\x1b]133;A\x07\r\n\xce\xbb \x1b]133;B\x07",
        &mut osc,
        &mut signals,
    );
    assert_eq!(screen.term.cursor_y().unwrap(), 0, "the prompt moved to the top row");
    assert_eq!(screen.term.cursor_x().unwrap(), 2);
    let batch = screen.changed().unwrap();
    assert_eq!(batch.changed[0].text.trim_end(), "\u{3bb}");
    // A later prompt keeps the blank line that sets it apart from the output above.
    screen.write(
        b"ls\r\n\x1b]133;C\x07a\r\n\x1b]133;D;0\x07\x1b]133;A\x07\r\n\xce\xbb \x1b]133;B\x07",
        &mut osc,
        &mut signals,
    );
    assert_eq!(screen.term.cursor_y().unwrap(), 3);
}

#[test]
fn output_above_the_first_prompt_stays() {
    let mut screen = Screen::new(20, 6, 2000).unwrap();
    let mut osc = OscScanner::default();
    let mut signals = Vec::new();
    screen.write(b"motd\r\n\x1b]133;A\x07\r\n$ \x1b]133;B\x07", &mut osc, &mut signals);
    assert_eq!(screen.term.cursor_y().unwrap(), 2);
}

#[test]
fn a_window_drag_signals_the_shell_once_with_the_size_it_ends_at() {
    if !std::path::Path::new("/bin/zsh").exists() {
        return;
    }
    let argv = ["/bin/zsh", "-f", "-i"].map(String::from);
    let term = spawn(&argv, None, 60, 10, 100, Arc::new(|| {})).unwrap();
    let mut rows = Vec::new();
    term.text("winches=0; TRAPWINCH() { (( winches++ )) }; PROMPT='%% '; clear; print ready\r".to_string());
    assert!(wait_for(&term, &mut rows, "ready").contains("ready"));
    // A drag: one new width after another, narrower and wider, faster than the shell can
    // draw its prompt again.
    for i in 0..40u16 {
        term.resize(40 + (i * 7) % 30, 10, DEFAULT_SCALE);
    }
    term.resize(50, 9, DEFAULT_SCALE);
    std::thread::sleep(Duration::from_millis(300));
    term.text("clear; print winches $winches size $(stty size)\r".to_string());
    let text = wait_for(&term, &mut rows, "size 9 50");
    assert!(text.contains("winches 1 size 9 50"), "{text}");
    // Back to the same size: nothing to tell the shell.
    term.resize(40, 9, DEFAULT_SCALE);
    term.resize(50, 9, DEFAULT_SCALE);
    std::thread::sleep(Duration::from_millis(300));
    term.text("clear; print again$((0)) $winches\r".to_string());
    let text = wait_for(&term, &mut rows, "again0 ");
    assert!(text.contains("again0 1"), "{text}");
}

/// Writes what zsh sends as `chunks`, through the OSC 133 scanner as the thread does.
fn shell(screen: &mut Screen, chunks: &[&str]) {
    let (mut osc, mut signals) = (OscScanner::default(), Vec::new());
    for chunk in chunks {
        screen.write(chunk.as_bytes(), &mut osc, &mut signals);
    }
}

/// The screen's rows, trimmed, and the cursor.
fn rows_and_cursor(screen: &mut Screen) -> (Vec<String>, Option<(u16, u16)>) {
    screen.full = true;
    let batch = screen.changed().unwrap();
    (
        batch.changed.iter().map(|r| r.text.trim_end().to_string()).collect(),
        batch.cursor,
    )
}

/// A two-line prompt with a right prompt, as zsh draws it at `cols` columns, in the two
/// writes zsh makes.
fn prompt(cols: u16) -> [String; 2] {
    let (a, b) = ("\x1b]133;A;redraw=1\x07", "\x1b]133;B\x07");
    [
        format!("\r\r\x1b[A\x1b[A\x1b[0m\x1b[J\r\n{a}~/dir\r\n% {b}"),
        format!("\x1b[K\x1b[{}C[r]\x1b[{}D", cols - 6, cols - 3),
    ]
}

#[test]
fn zsh_redraws_a_two_line_prompt_in_place_after_a_resize() {
    let mut screen = Screen::new(60, 8, 100).unwrap();
    let [p, r] = prompt(60);
    shell(&mut screen, &["one\r\ntwo\r\n\r\n\r\n", &p, &r]);
    screen.term.resize(50, 8, 8, 16).unwrap();
    let [p, r] = prompt(50);
    shell(&mut screen, &[&p, &r]);
    let (rows, cursor) = rows_and_cursor(&mut screen);
    assert_eq!(&rows[..4], ["one", "two", "", "~/dir"]);
    assert!(rows[4].starts_with("% ") && rows[4].ends_with("[r]"), "{rows:?}");
    assert_eq!(cursor, Some((2, 4)), "the cursor stays on the prompt");
}

#[test]
fn a_resize_between_two_writes_of_a_prompt_moves_the_cursor_off_it() {
    // Why the thread holds resizes back until a drag settles: zsh writes its right prompt
    // with moves worked out for the old width. A resize that lands in between wraps it, and
    // the cursor ends a row below where zsh thinks it is, so the next redraw leaves a stale
    // line behind. One resize, after the shell has gone quiet, never splits a redraw.
    let mut screen = Screen::new(60, 8, 100).unwrap();
    let [p, r] = prompt(60);
    shell(&mut screen, &["one\r\n\r\n\r\n", &p]);
    screen.term.resize(50, 8, 8, 16).unwrap();
    shell(&mut screen, &[&r]);
    let (_, cursor) = rows_and_cursor(&mut screen);
    assert_ne!(cursor, Some((2, 3)), "the cursor left the prompt row");
}
