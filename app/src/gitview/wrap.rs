//! Long diff lines wrapped to the width they are drawn in, and scrolling through rows that are
//! then one line tall or many. A line is measured only when it is in sight or being scrolled
//! past, and one that has to wrap remembers where, so neither a long diff nor a huge line is
//! laid out again on every frame.

use std::cell::RefCell;
use std::ops::Range;

use unicode_width::UnicodeWidthChar;

use super::git::Line;
use super::look::{CHAR_W, CODE, TAB};

/// Fewest characters a wrapped line holds, however narrow the pane.
const MIN_CHARS: f32 = 8.0;
/// How far back from the edge a line may break after a space, as a share of its width; with no
/// space there it breaks between two characters.
const REACH: f32 = 0.4;

/// Where a line breaks at the width it was last drawn in: the byte each line but the first
/// starts at. It says nothing about the text, so two lines compare equal whatever it holds.
#[derive(Debug, Clone, Default)]
pub struct Breaks(RefCell<Option<(f32, Vec<usize>)>>);

impl PartialEq for Breaks {
    fn eq(&self, _: &Breaks) -> bool {
        true
    }
}

impl Eq for Breaks {}

impl Line {
    /// How many lines the text takes in `w` points.
    pub fn height_in(&self, w: f32) -> usize {
        self.breaks_in(w, |b| b.len() + 1)
    }

    /// The bytes of the text on its `k`th line in `w` points.
    pub fn part(&self, w: f32, k: usize) -> Range<usize> {
        self.breaks_in(w, |b| {
            let start = if k == 0 { 0 } else { b[k - 1] };
            start..b.get(k).copied().unwrap_or(self.text.len())
        })
    }

    fn breaks_in<T>(&self, w: f32, read: impl FnOnce(&[usize]) -> T) -> T {
        // Most lines fit, which their length alone tells.
        let plain = |t: &str| t.is_ascii() && !t.contains('\t');
        if self.text.len() as f32 * CHAR_W <= w && plain(&self.text) {
            return read(&[]);
        }
        let mut kept = self.breaks.0.borrow_mut();
        if kept.as_ref().is_none_or(|(at, _)| *at != w) {
            *kept = Some((w, breaks(&self.text, w)));
        }
        read(kept.as_ref().map_or(&[], |(_, b)| b))
    }
}

/// The points `c` takes as drawn. Characters the diff's font lacks come from one that need not
/// keep to its columns, so the wide ones count for a little more than they take.
fn advance(c: char) -> f32 {
    match c {
        '\t' => CHAR_W * TAB.len() as f32,
        ' '..='~' => CHAR_W,
        '\u{1F000}'.. => CODE * 1.3,
        _ => match c.width().unwrap_or(0) {
            0 => 0.0,
            1 => CHAR_W,
            _ => CODE * 1.05,
        },
    }
}

/// Where `text` breaks to fit `w` points: after the last space near the edge, else between two
/// characters, never inside an accented letter or a joined emoji.
fn breaks(text: &str, w: f32) -> Vec<usize> {
    let w = w.max(CHAR_W * MIN_CHARS);
    let mut out = Vec::new();
    let mut x = 0.0;
    // The byte after the last space on this line, and how far along it is.
    let mut space = (0, 0.0);
    let mut before = '\0';
    let mut flag = false;
    for (i, c) in text.char_indices() {
        let regional = ('\u{1F1E6}'..='\u{1F1FF}').contains(&c);
        // A skin tone, what follows a joiner and a flag's second letter draw in the same place
        // as what they follow.
        let joined = before == '\u{200D}' || ('\u{1F3FB}'..='\u{1F3FF}').contains(&c) || (regional && flag);
        flag = regional && !flag;
        before = c;
        let cw = if joined { 0.0 } else { advance(c) };
        if x + cw > w && cw > 0.0 {
            let (at, along) = if space.1 >= w * (1.0 - REACH) { space } else { (i, x) };
            out.push(at);
            x -= along;
            space = (0, 0.0);
        }
        x += cw;
        if c == ' ' {
            space = (i + 1, x);
        }
    }
    out
}

/// A place in rows of one or more lines each: a row, and the line of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub struct Top {
    pub row: usize,
    pub line: usize,
}

impl Top {
    pub fn row(row: usize) -> Top {
        Top { row, line: 0 }
    }
}

/// Rows of different heights to scroll through: `size` tells how many lines row `i` has and how
/// tall each is.
pub struct Rows<'a> {
    pub len: usize,
    pub size: Box<dyn Fn(usize) -> (usize, f32) + 'a>,
}

impl Rows<'_> {
    /// `at`, or the nearest place there is.
    pub fn clamp(&self, at: Top) -> Top {
        if at.row >= self.len {
            return Top::row(self.len.saturating_sub(1));
        }
        Top {
            line: at.line.min((self.size)(at.row).0 - 1),
            ..at
        }
    }

    /// The place `by` lines after `from`, or before it, stopping at the ends.
    pub fn step(&self, from: Top, by: isize) -> Top {
        if self.len == 0 {
            return Top::default();
        }
        let mut at = self.clamp(from);
        let mut left = by.unsigned_abs();
        while left > 0 {
            if by > 0 {
                let after = (self.size)(at.row).0 - 1 - at.line;
                if left <= after {
                    at.line += left;
                    break;
                }
                if at.row + 1 == self.len {
                    at.line += after;
                    break;
                }
                left -= after + 1;
                at = Top::row(at.row + 1);
            } else {
                if left <= at.line {
                    at.line -= left;
                    break;
                }
                if at.row == 0 {
                    at.line = 0;
                    break;
                }
                left -= at.line + 1;
                at.row -= 1;
                at.line = (self.size)(at.row).0 - 1;
            }
        }
        at
    }

    /// The first place from which everything to the end of row `end` fits in `h` points; the
    /// last line of `end` when not even that does.
    pub fn first_showing(&self, end: usize, h: f32) -> Top {
        if self.len == 0 {
            return Top::default();
        }
        let end = end.min(self.len - 1);
        let mut left = h;
        let mut at = Top {
            row: end,
            line: (self.size)(end).0 - 1,
        };
        for row in (0..=end).rev() {
            let (lines, each) = (self.size)(row);
            let fit = ((left / each).max(0.0) as usize).min(lines);
            if fit > 0 {
                at = Top { row, line: lines - fit };
            }
            if fit < lines {
                break;
            }
            left -= each * lines as f32;
        }
        at
    }

    /// The farthest the rows scroll in `h` points: their end at the bottom.
    pub fn last_top(&self, h: f32) -> Top {
        self.first_showing(self.len.saturating_sub(1), h)
    }

    /// Where to scroll from `top` so that row `cursor` is in sight in `h` points with `margin`
    /// points under it. A row taller than that shows from its start, or its end when coming from
    /// below, and stays where it was scrolled to.
    pub fn follow(&self, top: Top, cursor: usize, h: f32, margin: f32) -> Top {
        if self.len == 0 {
            return Top::default();
        }
        let cursor = cursor.min(self.len - 1);
        let (lines, each) = (self.size)(cursor);
        let spare = h - lines as f32 * each;
        let start = Top::row(cursor);
        if spare < 0.0 {
            return match top.row.cmp(&cursor) {
                std::cmp::Ordering::Less => start,
                _ => top.min(self.first_showing(cursor, h)),
            };
        }
        top.max(self.first_showing(cursor, h - margin.min(spare)))
            .min(start)
            .min(self.last_top(h))
    }

    /// Where moving the cursor by `by` rows off row `cursor`, drawn from `top` in `h` points,
    /// scrolls to instead of moving it, because the row is taller than the view and goes on in
    /// that direction.
    pub fn through(&self, top: Top, cursor: usize, h: f32, by: isize) -> Option<Top> {
        if top.row != cursor || cursor >= self.len {
            return None;
        }
        let (lines, each) = (self.size)(cursor);
        if lines as f32 * each <= h {
            return None;
        }
        let half = ((h / each / 2.0) as isize).max(1);
        let to = if by > 0 {
            self.step(top, half).min(self.first_showing(cursor, h))
        } else {
            self.step(top, -half).max(Top::row(cursor))
        };
        (to != top).then_some(to)
    }
}

/// The rows to draw in `h` points from `top`, each with the lines of it in sight; the last one
/// may be cut by the edge.
pub fn in_sight(rows: &Rows, top: Top, h: f32) -> Vec<(usize, Range<usize>)> {
    let mut out = Vec::new();
    let mut left = h;
    let mut from = top.line;
    for row in top.row..rows.len {
        if left <= 0.0 {
            break;
        }
        let (lines, each) = (rows.size)(row);
        let to = lines.min(from + (left / each).ceil() as usize);
        out.push((row, from..to));
        left -= (to - from) as f32 * each;
        from = 0;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gitview::git::parse_diff;

    fn line(text: &str) -> Line {
        parse_diff(&format!("@@ -1 +1 @@\n+{text}\n")).hunks[0].lines[0].clone()
    }

    fn parts(text: &str, chars: usize) -> Vec<String> {
        let (l, w) = (line(text), chars as f32 * CHAR_W + 0.1);
        (0..l.height_in(w)).map(|k| l.text[l.part(w, k)].to_string()).collect()
    }

    #[test]
    fn a_line_breaks_after_a_space_near_the_edge_or_anywhere() {
        assert_eq!(parts("let a = 1;", 20), ["let a = 1;"]);
        assert_eq!(
            parts("let answer = forty_two();", 14),
            ["let answer = ", "forty_two();"]
        );
        assert_eq!(parts("a abcdefghijklmnopqrst", 10), ["a abcdefgh", "ijklmnopqr", "st"]);
        assert_eq!(parts("", 10), [""]);
        assert_eq!(parts("\t\t\tabcd", 10), ["\t\t", "\tabcd"], "a tab takes four columns");
    }

    #[test]
    fn every_byte_is_on_one_line_and_clusters_stay_whole() {
        let text = "e\u{301}".repeat(30) + "漢字👍🏽👨‍👩‍👧🇺🇸🇪🇸 " + &"word ".repeat(40);
        for chars in [3, 8, 9, 17, 40] {
            let all = parts(&text, chars);
            assert_eq!(all.concat(), text);
            for p in &all {
                let first = p.chars().next().unwrap();
                assert!(
                    !matches!(first, '\u{301}' | '\u{200D}' | '\u{1F3FD}' | '👩' | '👧'),
                    "{p:?} starts inside a character"
                );
            }
        }
    }

    #[test]
    fn a_line_is_measured_again_when_the_width_changes() {
        let l = line(&"x".repeat(100));
        assert_eq!(l.height_in(CHAR_W * 50.5), 2);
        assert_eq!(l.height_in(CHAR_W * 25.5), 4);
        assert_eq!(l.height_in(CHAR_W * 100.5), 1);
    }

    /// Rows ten points a line, as many lines each as `lines` says.
    fn rows(lines: &'static [usize]) -> Rows<'static> {
        Rows {
            len: lines.len(),
            size: Box::new(move |i| (lines[i], 10.0)),
        }
    }

    fn at(row: usize, line: usize) -> Top {
        Top { row, line }
    }

    #[test]
    fn scrolling_goes_line_by_line_and_stops_at_the_ends() {
        let r = rows(&[1, 4, 1, 2]);
        assert_eq!(r.step(at(0, 0), 3), at(1, 2));
        assert_eq!(r.step(at(1, 2), 2), at(2, 0));
        assert_eq!(r.step(at(2, 0), -3), at(1, 1));
        assert_eq!(r.step(at(1, 1), -9), at(0, 0));
        assert_eq!(r.step(at(0, 0), 99), at(3, 1));
        assert_eq!(r.last_top(40.0), at(1, 3));
        assert_eq!(r.last_top(500.0), at(0, 0));
        assert_eq!(r.clamp(at(1, 9)), at(1, 3), "a wider pane wraps less");
        assert_eq!(rows(&[]).step(at(0, 0), 1), at(0, 0));
    }

    #[test]
    fn the_cursor_stays_in_sight_with_all_its_lines() {
        let r = rows(&[1, 1, 3, 1, 1, 1, 1, 1]);
        assert_eq!(r.follow(at(0, 0), 1, 40.0, 10.0), at(0, 0));
        assert_eq!(
            r.follow(at(0, 0), 2, 40.0, 10.0),
            at(2, 0),
            "three lines and room under them"
        );
        assert_eq!(r.follow(at(5, 0), 2, 40.0, 10.0), at(2, 0));
        assert_eq!(
            r.follow(at(0, 0), 7, 40.0, 10.0),
            at(4, 0),
            "no room to spare at the end"
        );
    }

    #[test]
    fn a_row_taller_than_the_view_scrolls_before_the_cursor_leaves_it() {
        let r = rows(&[1, 9, 1]);
        let start = r.follow(at(0, 0), 1, 40.0, 10.0);
        assert_eq!(start, at(1, 0));
        let mut top = start;
        let mut seen = vec![top.line];
        while let Some(to) = r.through(top, 1, 40.0, 1) {
            top = to;
            assert_eq!(r.follow(top, 1, 40.0, 10.0), top);
            seen.push(top.line);
        }
        assert_eq!(seen, [0, 2, 4, 5], "its last line reaches the bottom");
        assert_eq!(r.through(top, 1, 40.0, -1), Some(at(1, 3)));
        assert_eq!(r.follow(at(2, 0), 1, 40.0, 10.0), at(1, 5), "from below, its end");
    }
}
