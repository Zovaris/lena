//! The pieces the git view's layouts share: text in the UI and diff fonts, icons, line numbers,
//! a diff line with its changed words marked, and a hunk's header with what Space does there.

use crate::chrome::tokens::{font, radius};
use rune::{AlignContent, El, Icon, el, icon, row, text};

use super::git::{Kind, Line};
use crate::chrome::controls::hint;
use crate::chrome::{list, mono, ui};
use crate::theme::{Rgb, color, p};

/// The diff's font size and line height: the terminal's, as the design asks.
pub const CODE: f32 = crate::chrome::tokens::font::LABEL;
pub const LINE: f32 = 19.0;
/// Width of one character of the diff's monospace text.
pub const CHAR_W: f32 = CODE * 0.6;
/// Characters of a diff line drawn at most; the line is clipped at the pane's edge anyway.
pub const MAX_CHARS: usize = 400;

pub fn green() -> Rgb {
    p().green
}

pub fn red() -> Rgb {
    p().ansi[1]
}

pub fn label(s: impl Into<String>, size: f32, ink: Rgb) -> El {
    text(s.into()).font(ui(size, 400.0)).color(color(ink)).max_lines(1)
}

pub fn strong(s: impl Into<String>, size: f32, ink: Rgb) -> El {
    text(s.into()).font(ui(size, 600.0)).color(color(ink)).max_lines(1)
}

pub fn code(s: impl Into<String>, ink: Rgb) -> El {
    text(s.into()).font(mono(CODE, 400.0)).color(color(ink)).max_lines(1)
}

pub fn small_code(s: impl Into<String>, ink: Rgb) -> El {
    text(s.into())
        .font(mono(font::CAPTION, 400.0))
        .color(color(ink))
        .max_lines(1)
}

pub fn glyph(g: &'static Icon, size: f32, ink: Rgb) -> El {
    icon(g, size).color(color(ink)).icon_stroke_scale(0.875)
}

/// `+6 −2` in green and red, either left out when zero.
pub fn counts(added: u32, removed: u32) -> El {
    counts_on(false, added, removed)
}

/// [`counts`] on a list's row, `selected` or not.
pub fn counts_on(selected: bool, added: u32, removed: u32) -> El {
    let ink = |c| list::status_ink(selected, c);
    row()
        .gap(5.0)
        .center_y()
        .children((added > 0).then(|| small_code(format!("+{added}"), ink(green()))))
        .children((removed > 0).then(|| small_code(format!("−{removed}"), ink(red()))))
}

/// The color of a status letter.
pub fn letter_ink(letter: char) -> Rgb {
    match letter {
        'A' => green(),
        'D' => red(),
        _ => p().faint,
    }
}

/// A status letter as shown: untracked files are `U`, as in Changes.
pub fn shown_letter(letter: char) -> char {
    if letter == '?' { 'U' } else { letter }
}

/// Where `want` is in sight in a list of `fit` rows starting at `top`: the new top.
pub fn keep_in_sight(top: usize, want: usize, fit: usize) -> usize {
    if want < top {
        want
    } else if want >= top + fit {
        want + 1 - fit
    } else {
        top
    }
}

/// Below this width a hunk's header leaves its ranges out beside what Space does there.
const HEADER_W: f32 = 480.0;

/// Line numbers' width for numbers up to `max`.
pub fn gutter(max: u32) -> f32 {
    let digits = max.max(1).ilog10() + 1;
    digits.max(3) as f32 * CHAR_W + 14.0
}

/// Text as drawn: tabs as four spaces, cut at [`MAX_CHARS`].
pub fn shown(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if out.len() >= MAX_CHARS {
            out.push('…');
            break;
        }
        if c == '\t' {
            out.push_str("    ");
        } else {
            out.push(c);
        }
    }
    out
}

/// A line's text, its changed words on a stronger tint.
pub fn content(line: &Line, ink: Rgb, mark: Option<Rgb>) -> El {
    let mut r = row().h(LINE).center_y();
    match (line.changed, mark) {
        (Some((a, b)), Some(mark)) if b <= line.text.len() => {
            let t = &line.text;
            if a > 0 {
                r = r.child(code(shown(&t[..a]), ink));
            }
            r = r.child(
                code(shown(&t[a..b]), ink)
                    .fill(color(mark).alpha(0.30))
                    .radius(radius::SM),
            );
            if b < t.len() {
                r = r.child(code(shown(&t[b..]), ink));
            }
        }
        _ => r = r.child(code(shown(&line.text), ink)),
    }
    r
}

pub fn number(n: Option<u32>, w: f32) -> El {
    row()
        .w(w)
        .h(LINE)
        .pr(8.0)
        .center_y()
        .child(el().grow(1.0))
        .children(n.map(|n| code(n.to_string(), p().faint)))
}

/// Tint, sign and ink of a line.
pub fn look(kind: Kind) -> (Option<Rgb>, &'static str, Rgb) {
    match kind {
        Kind::Added => (Some(green()), "+", p().fg),
        Kind::Removed => (Some(red()), "-", p().fg),
        _ => (None, " ", p().dim),
    }
}

/// The line's tint, and the cursor or range over it: a selected line keeps its tint, a bit
/// stronger, with a bar at its start.
pub fn paint(el: El, tint: Option<Rgb>, lit: bool, focused: bool) -> El {
    match (lit, focused, tint) {
        (true, true, Some(t)) => el
            .fill(color(t).alpha(0.22))
            .border_sides([0.0, 0.0, 0.0, 2.0], color(p().focus)),
        (true, true, None) => el
            .fill(color(p().raised))
            .border_sides([0.0, 0.0, 0.0, 2.0], color(p().focus)),
        (true, false, _) => el.fill(color(p().hover)),
        (_, _, Some(t)) => el.fill(color(t).alpha(0.12)),
        _ => el,
    }
}

/// A unified diff line: both numbers, the sign, the text.
pub fn diff_line(base: El, line: &Line, gw: f32, lit: bool, focused: bool) -> El {
    let (tint, sign, ink) = look(line.kind);
    let out = base
        .child(number(line.old, gw))
        .child(number(line.new, gw))
        .child(code(sign, tint.unwrap_or(p().faint)).w(CHAR_W * 2.0))
        .child(content(line, ink, tint));
    paint(out, tint, lit, focused)
}

/// What a hunk's header offers at its end while the cursor is in it: the range and "stage
/// lines" while lines are picked, else "stage hunk" (or "unstage") and "discard".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Offer {
    None,
    Hunk { staged: bool, discard: bool },
    Lines { n: usize, staged: bool },
}

/// A hunk's header in a diff `w` wide: the `@@` line in the diff font, and what Space does here.
/// With no room for both, what Space does stays.
pub fn hunk_header(base: El, header: &str, lit: bool, offer: Offer, w: f32) -> El {
    let fill = if lit { p().raised } else { p().hover };
    let (ranges, context) = split_header(header);
    let roomy = w >= HEADER_W;
    let mut r = base
        .fill(color(fill))
        .px(12.0)
        .gap(18.0)
        .center_y()
        .children((roomy || !matches!(offer, Offer::Lines { .. })).then(|| code(ranges, p().faint)))
        .children((roomy || offer == Offer::None).then(|| code(shown(context), p().dim).shrink_by(1000.0)))
        .child(el().grow(1.0));
    // As many whole keys as fit: the rest wrap to a line that is clipped.
    let keys = |keys: Vec<El>| {
        row()
            .h(LINE)
            .gap(10.0)
            .shrink()
            .min_w(0.0)
            .flex_wrap()
            .align_content(AlignContent::Start)
            .clip_rounded(0.0)
            .children(keys.into_iter().map(|k| row().h(LINE).center_y().child(k)))
    };
    match offer {
        Offer::None => {}
        Offer::Hunk { staged, discard } => {
            let mut offers = vec![hint(
                "space",
                if staged {
                    crate::t!("git.hunk.unstage-hunk")
                } else {
                    crate::t!("git.hunk.stage-hunk")
                },
            )];
            offers.extend(discard.then(|| hint("x", crate::t!("git.hunk.discard"))));
            r = r.child(keys(offers));
        }
        Offer::Lines { n, staged } => {
            r = r.child(keys(vec![
                strong(crate::tn!("git.hunk.lines-selected", n), font::CAPTION, p().fg),
                hint(
                    "space",
                    if staged {
                        crate::t!("git.hunk.unstage-lines")
                    } else {
                        crate::t!("git.hunk.stage-lines")
                    },
                ),
                hint("esc", crate::t!("git.hunk.clear")),
            ]));
        }
    }
    r
}

/// `@@ -1,4 +1,4 @@ fn main` as its ranges and the context git found.
pub fn split_header(header: &str) -> (String, &str) {
    match header.get(2..).and_then(|rest| rest.find("@@")) {
        Some(end) => {
            let cut = end + 4;
            (
                header[..cut.min(header.len())].to_string(),
                header[cut.min(header.len())..].trim_start(),
            )
        }
        None => (header.to_string(), ""),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hunk_header_splits_its_ranges_from_its_context() {
        assert_eq!(
            split_header("@@ -1,4 +1,4 @@ fn main"),
            ("@@ -1,4 +1,4 @@".to_string(), "fn main")
        );
        assert_eq!(split_header("@@ -1 +1 @@"), ("@@ -1 +1 @@".to_string(), ""));
    }

    #[test]
    fn tabs_expand_and_long_lines_are_cut() {
        assert_eq!(shown("\tx"), "    x");
        let long = "x".repeat(10_000);
        assert!(shown(&long).chars().count() <= MAX_CHARS + 1);
    }

    #[test]
    fn line_numbers_get_room_for_their_digits() {
        assert!(gutter(99_999) > gutter(10));
        assert_eq!(gutter(1), gutter(999));
    }

    #[test]
    fn the_list_keeps_the_selection_in_sight() {
        assert_eq!(keep_in_sight(0, 3, 10), 0);
        assert_eq!(keep_in_sight(0, 12, 10), 3);
        assert_eq!(keep_in_sight(5, 2, 10), 2);
    }
}
