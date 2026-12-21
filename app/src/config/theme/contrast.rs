//! WCAG contrast checks over every palette: text must reach 4.5:1 (AA) on what it is drawn on.

use super::*;

fn ratio(a: Rgb, b: Rgb) -> f64 {
    contrast(a, b)
}

fn over(a: Rgb, b: Rgb, t: f64) -> Rgb {
    blend(a, b, t)
}

fn variants() -> impl Iterator<Item = (String, &'static Palette)> {
    Theme::ALL
        .into_iter()
        .flat_map(|t| [false, true].map(|light| (t.variant_key(light), t.palette(light))))
}

fn check(failures: &mut Vec<String>, name: &str, what: &str, fg: Rgb, bg: Rgb, min: f64) {
    let r = ratio(fg, bg);
    if r < min {
        failures.push(format!("{name}: {what} {r:.2} < {min}"));
    }
}

#[test]
fn the_variants_are_marked_light_or_dark() {
    for t in Theme::ALL {
        assert!(!t.palette(false).light && t.palette(true).light, "{t:?}");
    }
}

#[test]
fn chrome_text_reads_on_every_surface() {
    let mut failures = Vec::new();
    for (name, p) in variants() {
        for (what, ink) in [("fg", p.fg), ("dim", p.dim), ("faint", p.faint)] {
            for (on, bg) in [("bg", p.bg), ("bar", p.bar), ("hover", p.hover)] {
                check(&mut failures, &name, &format!("{what} on {on}"), ink, bg, 4.5);
            }
        }
        check(&mut failures, &name, "fg on raised", p.fg, p.raised, 4.5);
        check(&mut failures, &name, "fg on selection", p.fg, p.selection, 4.5);
        check(&mut failures, &name, "fg on found", p.fg, p.found, 4.5);
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

/// The light variants are new and held to the full bar: status colors, ANSI text and diff lines.
#[test]
fn light_variants_meet_aa() {
    let mut failures = Vec::new();
    for t in Theme::ALL {
        let p = t.palette(true);
        let name = t.variant_key(true);
        check(&mut failures, &name, "dim on raised", p.dim, p.raised, 4.5);
        check(&mut failures, &name, "attn on attn-bg", p.warn, p.attn_bg, 4.5);
        let status = [
            ("ssh", p.ssh),
            ("green", p.green),
            ("cyan", p.cyan),
            ("attn", p.warn),
            ("accent", p.accent),
        ];
        for (what, ink) in status {
            for (on, bg) in [("bg", p.bg), ("bar", p.bar), ("hover", p.hover)] {
                check(&mut failures, &name, &format!("{what} on {on}"), ink, bg, 4.5);
            }
        }
        // A diff line is tinted with its own color, at most 22% when lit.
        for (what, ink) in [("addition", p.green), ("deletion", p.ssh)] {
            check(&mut failures, &name, what, ink, over(p.bg, ink, 0.22), 4.5);
        }
        // White (7 and 15) is a background color on a light terminal; the rest are text.
        for (i, &c) in p.ansi.iter().enumerate().filter(|(i, _)| *i != 7 && *i != 15) {
            check(&mut failures, &name, &format!("ansi {i}"), c, p.bg, 4.5);
            check(
                &mut failures,
                &name,
                &format!("ansi {i} on selection"),
                c,
                p.selection,
                3.0,
            );
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

/// The chrome's blue is the theme's for no theme: it must read on every palette's surfaces.
#[test]
fn chrome_controls_read_on_every_theme() {
    let mut failures = Vec::new();
    for (name, p) in variants() {
        let c = if p.light { &CHROME_LIGHT } else { &CHROME_DARK };
        for (on, bg) in [("bg", p.bg), ("bar", p.bar), ("hover", p.hover)] {
            check(&mut failures, &name, &format!("brand on {on}"), c.brand, bg, 3.0);
            check(&mut failures, &name, &format!("track on {on}"), c.track, bg, 3.0);
        }
        check(&mut failures, &name, "brand text on bg", c.brand, p.bg, 4.5);
        check(&mut failures, &name, "knob on track", c.knob, c.track, 4.5);
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

/// The floors every variant keeps: body text 7:1, secondary text and every ANSI text color
/// 4.5:1, and the cues that carry meaning without text (the cursor, the focus outline) 3:1.
/// Fills that text sits on (`raised`, `selection`) can't reach 3:1 against their neighbours
/// and still hold text at 4.5:1, so they only have to stay visibly apart.
#[test]
fn every_variant_meets_the_contrast_floors() {
    let mut failures = Vec::new();
    for (name, p) in variants() {
        for (on, bg) in [("bg", p.bg), ("bar", p.bar)] {
            check(&mut failures, &name, &format!("fg on {on}"), p.fg, bg, 7.0);
        }
        check(&mut failures, &name, "dim on raised", p.dim, p.raised, 4.5);
        check(&mut failures, &name, "accent on bg", p.accent, p.bg, 4.5);
        check(&mut failures, &name, "cursor on bg", p.cursor, p.bg, 3.0);
        check(&mut failures, &name, "focus on bg", p.focus, p.bg, 3.0);
        check(&mut failures, &name, "selection on bg", p.selection, p.bg, 1.25);
        check(&mut failures, &name, "raised on bar", p.raised, p.bar, 1.15);
        // A selected row stands apart from the bar it sits on and holds body text; its blue
        // mark reads on it as a cue of its own. On paper the same ratio is a far heavier grey
        // than on a dark window, so there the mark carries the cue and the fill only groups the
        // row.
        let apart = if p.light { 1.3 } else { 1.5 };
        check(&mut failures, &name, "picked on bar", p.picked, p.bar, apart);
        check(&mut failures, &name, "fg on picked", p.fg, p.picked, 4.5);
        for (what, ink) in [("green", p.green), ("red", p.ansi[1]), ("attn", p.warn)] {
            let ink = readable_in(p, ink, p.picked, 4.5);
            check(&mut failures, &name, &format!("{what} on picked"), ink, p.picked, 4.5);
        }
        // A control's boundary is a cue on every surface it is drawn on (WCAG 1.4.11).
        for (on, bg) in [("bg", p.bg), ("bar", p.bar), ("hover", p.hover)] {
            check(&mut failures, &name, &format!("edge on {on}"), p.edge, bg, 3.0);
        }
        let c = if p.light { &CHROME_LIGHT } else { &CHROME_DARK };
        check(&mut failures, &name, "brand on raised", c.brand, p.raised, 3.0);
        check(&mut failures, &name, "brand on picked", c.brand, p.picked, 3.0);
        // 0 is the background's own color on a dark terminal, 7 and 15 on a light one.
        let skip: &[usize] = if p.light { &[0, 7, 15] } else { &[0] };
        for (i, &c) in p.ansi.iter().enumerate().filter(|(i, _)| !skip.contains(i)) {
            check(&mut failures, &name, &format!("ansi {i}"), c, p.bg, 4.5);
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

/// Text over the current search match reads at 4.5:1 in the palette's text or background
/// color, whichever the grid picks, and stands apart from the other matches.
#[test]
fn the_current_match_reads() {
    let mut failures = Vec::new();
    for (name, p) in variants() {
        for (what, fill) in [("found", p.found), ("found current", p.found_current)] {
            let ink = readable_in(p, p.fg, fill, 4.5);
            check(&mut failures, &name, &format!("text on {what}"), ink, fill, 4.5);
        }
        check(
            &mut failures,
            &name,
            "found current on found",
            p.found_current,
            p.found,
            1.25,
        );
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

/// A selected cell with a background of its own, an inverse one included, keeps that
/// background under the selection and its text reads at 3:1 on the mix.
#[test]
fn selected_cells_keep_their_background_and_read() {
    let mut failures = Vec::new();
    for (name, p) in variants() {
        let cells = p.ansi.iter().copied().chain([p.fg, p.bg]);
        for (i, cell) in cells.enumerate() {
            for (what, text) in [("default", p.fg), ("inverse", p.bg)] {
                let (fill, ink) = tint_in(p, cell, p.selection, text, 3.0);
                if fill == cell && cell != p.bg {
                    failures.push(format!("{name}: selection lost on cell {i}"));
                }
                check(
                    &mut failures,
                    &name,
                    &format!("{what} text on cell {i} selected"),
                    ink,
                    fill,
                    3.0,
                );
            }
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}
