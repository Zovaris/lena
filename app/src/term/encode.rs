//! Encoding keys, pastes, mouse reports and wheel travel into the bytes the app on the PTY reads.

use ghostty_vt::Terminal;
use ghostty_vt::key::{self, Encoder};
use ghostty_vt::mouse;
use ghostty_vt::screen::Screen as Buffer;
use ghostty_vt::terminal::Mode;

use super::pty::cell_px;
use super::types::{KeyInput, MouseInput, WheelInput};

pub(super) fn encode(encoder: &mut Encoder, term: &Terminal, input: &KeyInput) -> ghostty_vt::error::Result<Vec<u8>> {
    let mut event = key::Event::new()?;
    event
        .set_action(key::Action::Press)
        .set_key(input.key)
        .set_mods(input.mods)
        .set_utf8(input.text.clone())
        .set_unshifted_codepoint(input.unshifted);
    let mut out = Vec::new();
    encoder
        .set_options_from_terminal(term)
        .set_macos_option_as_alt(key::OptionAsAlt::True)
        .encode_to_vec(&event, &mut out)?;
    if out.is_empty()
        && let Some(text) = &input.text
    {
        out.extend_from_slice(text.as_bytes());
    }
    Ok(out)
}

/// `text` as the app expects a paste: any bracketed-paste markers inside it removed so the
/// paste cannot end itself early, other control bytes blanked, and wrapped in bracketed-paste
/// markers when the app turned them on (?2004), otherwise with newlines sent as returns.
pub(super) fn paste(term: &Terminal, text: String) -> ghostty_vt::error::Result<Vec<u8>> {
    let bracketed = term.mode(Mode::BRACKETED_PASTE)?;
    let mut data = strip_paste_markers(text).into_bytes();
    let mut out = vec![0; data.len() + 16];
    let n = ghostty_vt::paste::encode(&mut data, bracketed, &mut out)?;
    out.truncate(n);
    Ok(out)
}

/// `text` without the bracketed-paste start and end markers, removed until none is left so
/// removing one cannot join the halves of another.
pub(super) fn strip_paste_markers(mut text: String) -> String {
    while let Some(at) = text.find("\x1b[201~").or_else(|| text.find("\x1b[200~")) {
        text.replace_range(at..at + 6, "");
    }
    text
}

/// The bytes that report `input` in the mouse mode and format the app asked for; empty when
/// it asked for none.
pub(super) fn report(
    encoder: &mut mouse::Encoder,
    term: &Terminal,
    input: &MouseInput,
    scale: f32,
) -> ghostty_vt::error::Result<Vec<u8>> {
    let (cols, rows) = (u32::from(term.cols()?), u32::from(term.rows()?));
    let (cell_w, cell_h) = cell_px(scale);
    let mut event = mouse::Event::new()?;
    event
        .set_action(input.action)
        .set_button(input.button)
        .set_mods(input.mods)
        .set_position(mouse::Position {
            x: input.x * scale,
            y: input.y * scale,
        });
    let mut out = Vec::new();
    encoder
        .set_options_from_terminal(term)
        .set_size(mouse::EncoderSize {
            screen_width: cols * cell_w,
            screen_height: rows * cell_h,
            cell_width: cell_w,
            cell_height: cell_h,
            padding_top: 0,
            padding_bottom: 0,
            padding_right: 0,
            padding_left: 0,
        })
        .set_any_button_pressed(input.action == mouse::Action::Motion && input.button.is_some())
        .encode_to_vec(&event, &mut out)?;
    Ok(out)
}

/// The bytes for wheel travel: wheel button reports (4 up, 5 down) when the app asked for
/// mouse reports, otherwise arrow keys on the alternate screen as xterm's alternate scroll
/// does, so pagers and editors without mouse support still scroll; nothing on the primary
/// screen.
pub(super) fn wheel(
    mice: &mut mouse::Encoder,
    keys: &mut Encoder,
    term: &Terminal,
    input: &WheelInput,
    scale: f32,
) -> ghostty_vt::error::Result<Vec<u8>> {
    let mut out = Vec::new();
    let up = input.lines < 0;
    if term.is_mouse_tracking()? {
        let press = MouseInput {
            action: mouse::Action::Press,
            button: Some(if up { mouse::Button::Four } else { mouse::Button::Five }),
            x: input.x,
            y: input.y,
            mods: key::Mods::empty(),
        };
        for _ in 0..input.lines.unsigned_abs() {
            out.extend(report(mice, term, &press, scale)?);
        }
    } else if term.active_screen()? == Buffer::Alternate {
        let arrow = KeyInput {
            key: if up { key::Key::ArrowUp } else { key::Key::ArrowDown },
            text: None,
            unshifted: '\0',
            mods: key::Mods::empty(),
        };
        for _ in 0..input.lines.unsigned_abs() {
            out.extend(encode(keys, term, &arrow)?);
        }
    }
    Ok(out)
}
