//! Quick select, ⌘⇧Space: the URLs, git hashes, paths, IP addresses and references on the screen
//! light up with a letter each; pressing a letter copies that text, and with Shift also pastes
//! it. Any other key leaves. The nearest the bottom get the first letters.

use rune::{Align, El, Side, text};

use crate::links;
use crate::panes::Pane;
use crate::panes::rows::Lit;
use crate::selection::SPACER;
use crate::theme::{cell_h, cell_w, color, p};

/// The letters handed out, easiest to reach first.
const ALPHABET: &str = "asdfqwerzxcvjklmiuopghtybn";

/// A match on screen: row, columns `start..end`, its text and its letter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hit {
    pub y: u16,
    pub start: u16,
    pub end: u16,
    pub text: String,
    pub label: char,
}

/// What the matches on one row are: columns `start..end`.
fn spans(line: &[char]) -> Vec<(usize, usize)> {
    // Issue ids are worth copying whether or not they link anywhere.
    let mut out: Vec<(usize, usize)> = links::detect_with(line, Some(links::ID))
        .into_iter()
        .map(|l| (usize::from(l.start), usize::from(l.end)))
        .collect();
    let stop = |c: char| c.is_whitespace() || c == SPACER || "\"'`()[]{}<>│,;|".contains(c);
    let mut x = 0;
    while x < line.len() {
        if stop(line[x]) {
            x += 1;
            continue;
        }
        let start = x;
        while x < line.len() && !stop(line[x]) {
            x += 1;
        }
        let mut end = x;
        while end > start && matches!(line[end - 1], '.' | ':' | '!' | '?') {
            end -= 1;
        }
        let taken = out.iter().any(|&(a, b)| start < b && end > a);
        let token: String = line[start..end].iter().collect();
        if !taken && end > start && (ip(&token) || hash(&token) || path(&token)) {
            out.push((start, end));
        }
    }
    out
}

/// An IPv4 address, with a port or not.
pub fn ip(token: &str) -> bool {
    let (addr, port) = token.split_once(':').unwrap_or((token, "0"));
    let octets: Vec<&str> = addr.split('.').collect();
    octets.len() == 4
        && octets.iter().all(|o| {
            (1..=3).contains(&o.len())
                && o.bytes().all(|b| b.is_ascii_digit())
                && o.parse::<u16>().is_ok_and(|n| n <= 255)
        })
        && !port.is_empty()
        && port.len() <= 5
        && port.bytes().all(|b| b.is_ascii_digit())
}

/// A git hash: 7 to 40 lowercase hex digits, not all of them decimal.
pub fn hash(token: &str) -> bool {
    (7..=40).contains(&token.len())
        && token.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        && token.bytes().any(|b| b.is_ascii_alphabetic())
}

/// A path: something with a slash in it made of the characters file names use, more than a
/// lone slash.
pub fn path(token: &str) -> bool {
    token.contains('/')
        && token.chars().any(|c| c.is_alphanumeric())
        && token.chars().all(|c| c.is_alphanumeric() || "/._-~+@%=:#".contains(c))
        && !token.contains("//")
}

/// The matches on screen with their letters: the bottom row first, and the same text keeps the
/// same letter. Matches past the alphabet's letters are left out.
pub fn find(lines: &[Vec<char>]) -> Vec<Hit> {
    let mut hits: Vec<Hit> = Vec::new();
    let mut letters = ALPHABET.chars();
    for (y, line) in lines.iter().enumerate().rev() {
        for (start, end) in spans(line) {
            let text: String = line[start..end].iter().filter(|&&c| c != SPACER).collect();
            let label = match hits.iter().find(|h| h.text == text) {
                Some(h) => h.label,
                None => match letters.next() {
                    Some(c) => c,
                    None => continue,
                },
            };
            hits.push(Hit {
                y: y as u16,
                start: start as u16,
                end: end as u16,
                text,
                label,
            });
        }
    }
    hits
}

/// Starts quick select on `pane`; false when nothing on screen matches.
pub fn open(pane: &mut Pane) -> bool {
    let hits = find(&pane.lines);
    if hits.is_empty() {
        return false;
    }
    pane.selection = None;
    pane.quick = Some(hits);
    true
}

/// The text a typed letter picks, and whether to paste it too (the letter in uppercase).
pub fn pick(hits: &[Hit], typed: &str) -> Option<(String, bool)> {
    let mut chars = typed.chars();
    let (Some(c), None) = (chars.next(), chars.next()) else {
        return None;
    };
    let paste = c.is_uppercase();
    let c = c.to_ascii_lowercase();
    hits.iter().find(|h| h.label == c).map(|h| (h.text.clone(), paste))
}

/// The highlight over a match: its text stays readable on the fill.
pub fn fill(h: &Hit) -> Lit {
    Lit {
        from: h.start,
        to: h.end,
        fill: p().found,
        min: 4.5,
        tint: false,
    }
}

/// Where a match's letter goes so that none of the match is hidden.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Spot {
    /// In the blank cell before the match.
    Before,
    /// In the blank cell after it, when the cell after that is blank too, so that it is not
    /// the next match's cell before.
    After,
    /// No blank cell beside it: a small chip over the top of the edge before it.
    Corner,
}

fn spot(line: &[char], h: &Hit) -> Spot {
    let blank = |x: usize| line.get(x).is_none_or(|c| c.is_whitespace());
    if h.start > 0 && blank(usize::from(h.start) - 1) {
        Spot::Before
    } else if usize::from(h.end) < line.len() && blank(usize::from(h.end)) && blank(usize::from(h.end) + 1) {
        Spot::After
    } else {
        Spot::Corner
    }
}

/// The letters beside each match of the focused pane, its grid at `origin`.
pub fn view(pane: &Pane, origin: (f32, f32)) -> Vec<El> {
    let Some(hits) = &pane.quick else { return Vec::new() };
    hits.iter()
        .enumerate()
        .map(|(i, h)| {
            let line = pane.lines.get(usize::from(h.y)).map_or(&[][..], |l| &l[..]);
            let y = origin.1 + f32::from(h.y) * cell_h();
            let mut font = crate::tab::style();
            font.weight = 700.0;
            let (x, w, hgt) = match spot(line, h) {
                Spot::Before => (f32::from(h.start - 1) * cell_w(), cell_w(), cell_h()),
                Spot::After => (f32::from(h.end) * cell_w(), cell_w(), cell_h()),
                Spot::Corner => {
                    font.size *= 0.7;
                    let w = cell_w() * 0.8;
                    ((f32::from(h.start) * cell_w() - w / 2.0).max(0.0), w, cell_h() * 0.6)
                }
            };
            rune::el()
                .key(format!("quick-{i}"))
                .anchored_rect([origin.0 + x, y, 0.0, 0.0], Side::Right, Align::Start, 0.0)
                .size(w, hgt)
                .radius(2.0)
                .center()
                .fill(color(p().warn))
                .child(text(h.label.to_string()).font(font).color(color(p().bg)))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(line: &str) -> Vec<String> {
        find(&[line.chars().collect()]).into_iter().map(|h| h.text).collect()
    }

    #[test]
    fn urls_hashes_paths_and_addresses_are_found() {
        assert_eq!(
            texts("commit 3e7262e on https://example.com/a?b=1 at ~/Codes/app/src/main.rs:12."),
            ["https://example.com/a?b=1", "3e7262e", "~/Codes/app/src/main.rs:12"]
        );
        assert_eq!(
            texts("ping 10.0.4.1 or 192.168.1.20:8080"),
            ["10.0.4.1", "192.168.1.20:8080"]
        );
        assert_eq!(texts("(./target/debug) ../up"), ["./target/debug", "../up"]);
        assert_eq!(
            texts("see ABC-123 and Zovaris/terminal#4"),
            ["ABC-123", "Zovaris/terminal#4"]
        );
    }

    #[test]
    fn near_misses_are_left_alone() {
        assert!(
            texts("1234567 deadbee 999.1.1.1 1.2.3 / // a b").len() == 1,
            "{:?}",
            texts("1234567 deadbee 999.1.1.1 1.2.3 / // a b")
        );
        assert!(!hash("DEADBEEF1"));
        assert!(!hash("abc12"));
        assert!(hash("deadbee"));
        assert!(!ip("256.1.1.1"));
        assert!(!ip("1.2.3.4:"));
        assert!(ip("127.0.0.1:3000"));
        assert!(!path("/"));
        assert!(!path("a b/c"));
    }

    #[test]
    fn the_bottom_row_gets_the_first_letter_and_repeats_share_one() {
        let lines: Vec<Vec<char>> = ["old 3e7262e", "new 4be1d59 and 3e7262e"]
            .iter()
            .map(|l| l.chars().collect())
            .collect();
        let hits = find(&lines);
        let labels: Vec<(String, char)> = hits.iter().map(|h| (h.text.clone(), h.label)).collect();
        assert_eq!(
            labels,
            [
                ("4be1d59".into(), 'a'),
                ("3e7262e".into(), 's'),
                ("3e7262e".into(), 's')
            ]
        );
        assert_eq!(pick(&hits, "s"), Some(("3e7262e".into(), false)));
        assert_eq!(pick(&hits, "A"), Some(("4be1d59".into(), true)));
        assert_eq!(pick(&hits, "z"), None);
    }

    #[test]
    fn a_letter_never_covers_its_match() {
        let line: Vec<char> = "app/src  (10.0.0.1) x/y".chars().collect();
        let hits = find(std::slice::from_ref(&line));
        let at = |t: &str| spot(&line, hits.iter().find(|h| h.text == t).unwrap());
        assert_eq!(at("app/src"), Spot::After, "column 0 has no cell before it");
        assert_eq!(at("10.0.0.1"), Spot::Corner, "parentheses on both sides");
        assert_eq!(at("x/y"), Spot::Before);
        let line: Vec<char> = "see 3e7262e".chars().collect();
        assert_eq!(spot(&line, &find(std::slice::from_ref(&line))[0]), Spot::Before);
    }
}
