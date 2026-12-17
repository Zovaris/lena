//! Text selection over the visible grid: which cells a drag covers and the text they hold.

/// Stands in `lines` for the columns a wide character covers after its first: copied as
/// nothing, so a wide character copies without a space after it.
pub const SPACER: char = '\0';

/// A cell position: column, row.
pub type Point = (u16, u16);

/// What one press selects as the drag extends: cells, whole words or whole lines.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unit {
    Cell,
    Word,
    Line,
}

impl Unit {
    /// The unit for the `clicks`-th click of a run: one click for cells, two for words, three
    /// or more for lines.
    pub fn from_clicks(clicks: u32) -> Self {
        match clicks {
            0 | 1 => Self::Cell,
            2 => Self::Word,
            _ => Self::Line,
        }
    }
}

/// A selection from where the press landed to where the pointer is now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Selection {
    pub anchor: Point,
    pub head: Point,
    pub unit: Unit,
}

impl Selection {
    pub fn new(at: Point, unit: Unit) -> Self {
        Self {
            anchor: at,
            head: at,
            unit,
        }
    }

    /// The first and last selected cells, inclusive and in reading order, with words and lines
    /// widened to their edges in `lines`.
    pub fn bounds(&self, lines: &[Vec<char>]) -> (Point, Point) {
        let (a, b) = if (self.anchor.1, self.anchor.0) <= (self.head.1, self.head.0) {
            (self.anchor, self.head)
        } else {
            (self.head, self.anchor)
        };
        match self.unit {
            Unit::Cell => (a, b),
            Unit::Line => {
                let last = lines.get(usize::from(b.1)).map_or(0, |l| l.len().saturating_sub(1));
                ((0, a.1), (last as u16, b.1))
            }
            Unit::Word => {
                let line = |y: u16| lines.get(usize::from(y)).map_or(&[][..], Vec::as_slice);
                ((word(line(a.1), a.0).0, a.1), (word(line(b.1), b.0).1, b.1))
            }
        }
    }

    /// Moves the selection with its text when the screen's rows move `rows` up (negative:
    /// down) through the scrollback, so it stays on the same scrollback lines. An end that
    /// leaves a screen of `height` rows stops at its edge; false when the whole selection left.
    pub fn shift(&mut self, rows: i64, height: u16) -> bool {
        let last = i64::from(height) - 1;
        let moved = |p: Point| (p.0, i64::from(p.1) - rows);
        let (a, h) = (moved(self.anchor), moved(self.head));
        if (a.1 < 0 && h.1 < 0) || (a.1 > last && h.1 > last) || last < 0 {
            return false;
        }
        let clamp = |(x, y): (u16, i64)| match y {
            y if y < 0 => (0, 0),
            y if y > last => (u16::MAX, last as u16),
            y => (x, y as u16),
        };
        self.anchor = clamp(a);
        self.head = clamp(h);
        true
    }

    /// Whether the press has not covered more than the cell it started on.
    pub fn is_empty(&self) -> bool {
        self.unit == Unit::Cell && self.anchor == self.head
    }

    /// The selected columns of row `y`, half-open, or `None` when the row is outside it.
    pub fn columns(&self, lines: &[Vec<char>], y: u16, cols: u16) -> Option<(u16, u16)> {
        let ((x0, y0), (x1, y1)) = self.bounds(lines);
        if y < y0 || y > y1 {
            return None;
        }
        let start = if y == y0 { x0 } else { 0 };
        let end = if y == y1 { x1.saturating_add(1) } else { cols };
        Some((start.min(cols), end.min(cols)))
    }

    /// The selected text: each row's trailing blanks dropped and rows joined with newlines.
    #[cfg(test)]
    pub fn text(&self, lines: &[Vec<char>]) -> String {
        self.text_with(lines, |_, _| None)
    }

    /// [`Selection::text`], with the whole grapheme cluster `cluster(x, y)` gives for a cell
    /// (an emoji joined from several code points, a letter with combining marks) copied in
    /// place of the one character `lines` keeps for it.
    pub fn text_with<'a>(&self, lines: &[Vec<char>], cluster: impl Fn(u16, u16) -> Option<&'a str>) -> String {
        let ((_, y0), (_, y1)) = self.bounds(lines);
        let mut out = String::new();
        for y in y0..=y1 {
            let line = lines.get(usize::from(y)).map_or(&[][..], Vec::as_slice);
            let Some((start, end)) = self.columns(lines, y, line.len() as u16) else {
                continue;
            };
            let mut row = String::new();
            for (x, &c) in line.iter().enumerate().take(usize::from(end)).skip(usize::from(start)) {
                match cluster(x as u16, y) {
                    Some(g) => row.push_str(g),
                    None if c != SPACER => row.push(c),
                    None => {}
                }
            }
            if y > y0 {
                out.push('\n');
            }
            out.push_str(row.trim_end());
        }
        out
    }
}

/// The inclusive columns of the word around `x`: a run of word characters, a run of blanks, or
/// a single other character.
fn word(line: &[char], x: u16) -> (u16, u16) {
    let x = usize::from(x);
    let Some(&c) = line.get(x) else {
        return (x as u16, x as u16);
    };
    let class = |c: char| {
        if c.is_whitespace() {
            0
        } else if c == SPACER || c.is_alphanumeric() || "_-./~:@+%#=".contains(c) {
            1
        } else {
            2
        }
    };
    let kind = class(c);
    if kind == 2 {
        return (x as u16, x as u16);
    }
    let mut start = x;
    while start > 0 && class(line[start - 1]) == kind {
        start -= 1;
    }
    let mut end = x;
    while end + 1 < line.len() && class(line[end + 1]) == kind {
        end += 1;
    }
    (start as u16, end as u16)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(rows: &[&str]) -> Vec<Vec<char>> {
        rows.iter().map(|r| r.chars().collect()).collect()
    }

    #[test]
    fn a_drag_selects_cells_in_reading_order_either_way() {
        let l = lines(&["hello world ", "second line "]);
        let forward = Selection {
            anchor: (6, 0),
            head: (5, 1),
            unit: Unit::Cell,
        };
        let backward = Selection {
            anchor: (5, 1),
            head: (6, 0),
            unit: Unit::Cell,
        };
        assert_eq!(forward.text(&l), "world\nsecond");
        assert_eq!(backward.text(&l), "world\nsecond");
        assert_eq!(forward.columns(&l, 0, 12), Some((6, 12)));
        assert_eq!(forward.columns(&l, 1, 12), Some((0, 6)));
    }

    #[test]
    fn a_double_click_selects_a_word_and_a_triple_click_a_line() {
        let l = lines(&["$ cat ~/notes.txt | wc ", "next"]);
        assert_eq!(Selection::new((9, 0), Unit::from_clicks(2)).text(&l), "~/notes.txt");
        assert_eq!(Selection::new((18, 0), Unit::from_clicks(2)).text(&l), "|");
        assert_eq!(
            Selection::new((3, 0), Unit::from_clicks(3)).text(&l),
            "$ cat ~/notes.txt | wc"
        );
    }

    #[test]
    fn dragging_by_words_extends_to_whole_words() {
        let l = lines(&["one two three"]);
        let s = Selection {
            anchor: (5, 0),
            head: (9, 0),
            unit: Unit::Word,
        };
        assert_eq!(s.text(&l), "two three");
    }

    #[test]
    fn wide_characters_copy_without_a_space_after_them() {
        let l = vec![vec!['字', SPACER, 'a', '日', SPACER, '本', SPACER, ' ']];
        let all = Selection {
            anchor: (0, 0),
            head: (7, 0),
            unit: Unit::Cell,
        };
        assert_eq!(all.text(&l), "字a日本");
        assert_eq!(Selection::new((3, 0), Unit::Word).text(&l), "字a日本");
    }

    #[test]
    fn a_selection_moves_with_its_lines_and_stops_at_the_edge() {
        let mut s = Selection {
            anchor: (2, 3),
            head: (4, 5),
            unit: Unit::Cell,
        };
        assert!(s.shift(2, 10));
        assert_eq!((s.anchor, s.head), ((2, 1), (4, 3)));
        assert!(s.shift(-1, 10));
        assert_eq!((s.anchor, s.head), ((2, 2), (4, 4)));
        assert!(s.shift(3, 10), "half still on screen");
        assert_eq!((s.anchor, s.head), ((0, 0), (4, 1)));
        assert!(!s.shift(5, 10), "gone off the top");
    }

    #[test]
    fn a_joined_emoji_copies_whole() {
        let family = "👨\u{200d}👩\u{200d}👧";
        let l = vec![vec!['a', '👨', SPACER, 'b']];
        let all = Selection {
            anchor: (0, 0),
            head: (3, 0),
            unit: Unit::Cell,
        };
        assert_eq!(all.text(&l), "a👨b");
        let text = all.text_with(&l, |x, y| (x, y).eq(&(1, 0)).then_some(family));
        assert_eq!(text, format!("a{family}b"));
    }

    #[test]
    fn a_click_without_a_drag_selects_nothing() {
        assert!(Selection::new((3, 2), Unit::Cell).is_empty());
        assert!(!Selection::new((3, 2), Unit::Word).is_empty());
        assert_eq!(Selection::new((3, 0), Unit::Cell).columns(&[], 1, 10), None);
    }
}
