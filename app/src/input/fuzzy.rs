//! Fuzzy matching for the pickers: the query's characters must appear in the candidate in
//! order, ignoring case. Matches that run together, start words or start the candidate rank
//! higher; gaps and long candidates rank lower.

/// How well `query` matches `candidate`, higher is better, or `None` when it does not. An empty
/// query matches everything equally.
pub fn score(query: &str, candidate: &str) -> Option<i32> {
    let query: Vec<char> = query
        .chars()
        .filter(|c| !c.is_whitespace())
        .flat_map(char::to_lowercase)
        .collect();
    if query.is_empty() {
        return Some(0);
    }
    let chars: Vec<char> = candidate.chars().collect();
    let lower: Vec<char> = chars.iter().map(|c| c.to_lowercase().next().unwrap_or(*c)).collect();
    // best[i][j]: the best score with query[..=i] matched and query[i] on candidate[j].
    let n = chars.len();
    let mut best: Vec<Option<i32>> = vec![None; n];
    for (i, &q) in query.iter().enumerate() {
        let mut next = vec![None; n];
        // The best score of the previous row at any column before j, minus the gap to j.
        let mut carry: Option<(i32, usize)> = None;
        for j in 0..n {
            if i > 0
                && j > 0
                && let Some(prev) = best[j - 1]
                && carry.is_none_or(|(s, at)| prev > s - gap(at, j - 1))
            {
                carry = Some((prev, j - 1));
            }
            if lower[j] != q {
                continue;
            }
            let bonus = 16 + boundary(&chars, j);
            next[j] = if i == 0 {
                Some(bonus - j.min(12) as i32)
            } else {
                let run = (j > 0).then(|| best[j - 1]).flatten().map(|s| s + bonus + 12);
                let jump = carry.map(|(s, at)| s + bonus - gap(at, j));
                run.max(jump)
            };
        }
        best = next;
    }
    best.into_iter()
        .flatten()
        .max()
        .map(|s| s - (n as i32 - query.len() as i32).max(0) / 4)
}

/// The cost of skipping from a match at `from` to one at `to`.
fn gap(from: usize, to: usize) -> i32 {
    (to - from - 1).min(20) as i32 + 2
}

/// The bonus for a match at `j`: the candidate's start, a word's start after a separator, or an
/// uppercase letter after a lowercase one.
fn boundary(chars: &[char], j: usize) -> i32 {
    if j == 0 {
        return 20;
    }
    let (prev, c) = (chars[j - 1], chars[j]);
    if !prev.is_alphanumeric() {
        14
    } else if prev.is_lowercase() && c.is_uppercase() {
        12
    } else {
        0
    }
}

/// `items` that match `query`, best first; ties keep their order.
pub fn filter<'a, T>(query: &str, items: &'a [T], text: impl Fn(&T) -> &str) -> Vec<&'a T> {
    let mut scored: Vec<(i32, usize, &T)> = items
        .iter()
        .enumerate()
        .filter_map(|(i, item)| score(query, text(item)).map(|s| (s, i, item)))
        .collect();
    scored.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    scored.into_iter().map(|(_, _, item)| item).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn characters_must_appear_in_order() {
        assert!(score("trm", "terminal").is_some());
        assert!(score("TERM", "terminal").is_some());
        assert!(score("mrt", "terminal").is_none());
        assert!(score("terminals", "terminal").is_none());
        assert_eq!(score("", "anything"), Some(0));
        assert!(score("new tab", "New tab").is_some());
    }

    #[test]
    fn runs_and_word_starts_rank_higher() {
        let rank = |q: &str, items: &[&'static str]| filter(q, items, |s| s).into_iter().copied().collect::<Vec<_>>();
        assert_eq!(rank("term", &["determined", "terminal"]), ["terminal", "determined"]);
        assert_eq!(rank("sp", &["display", "split pane"]), ["split pane", "display"]);
        assert_eq!(rank("cm", &["cinema", "copy mode"]), ["copy mode", "cinema"]);
        assert_eq!(rank("dot", &["dotfiles-old", "dotfiles"]), ["dotfiles", "dotfiles-old"]);
    }

    #[test]
    fn a_later_better_placed_match_wins_over_the_first_one() {
        // The 'p' of "palette" starts a word; the first 'p' in "open" does not.
        let a = score("pal", "open palette").unwrap();
        let b = score("pal", "open plain label").unwrap();
        assert!(a > b, "{a} <= {b}");
    }

    #[test]
    fn ties_keep_their_order() {
        let items = ["b", "a", "c"];
        assert_eq!(filter("", &items, |s| s), [&"b", &"a", &"c"]);
    }
}
