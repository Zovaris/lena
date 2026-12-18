//! WCAG contrast checks over every palette: text must reach 4.5:1 (AA) on what it is drawn on.

use super::*;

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

fn ratio(a: Rgb, b: Rgb) -> f64 {
    let (x, y) = (luminance(a), luminance(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

/// `a` with `t` of `b` over it, as a fill at alpha `t` draws.
fn over(a: Rgb, b: Rgb, t: f64) -> Rgb {
    std::array::from_fn(|i| (f64::from(a[i]) + (f64::from(b[i]) - f64::from(a[i])) * t).round() as u8)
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
