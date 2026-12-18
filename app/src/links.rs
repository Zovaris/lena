//! Links on the screen: OSC 8 hyperlinks the app wrote, URLs found in the text, and references
//! that stand for a URL: GitHub references such as `owner/repo#123`, and issue ids such as
//! `ABC-123` when the `issue-url` setting says where they open. Cmd+hover underlines one and
//! Cmd+click opens it with `open`.

use std::sync::RwLock;

use crate::vt::PlainRow;

/// Schemes that are found in the text and opened; any other link is ignored.
const SCHEMES: &[&str] = &["https://", "http://", "file://", "mailto:"];

/// A link on one row: columns `start..end` and where it goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    pub start: u16,
    pub end: u16,
    pub uri: String,
}

/// Whether `uri` uses a scheme the terminal opens.
pub fn allowed(uri: &str) -> bool {
    SCHEMES
        .iter()
        .any(|s| uri.get(..s.len()).is_some_and(|p| p.eq_ignore_ascii_case(s)) && uri.len() > s.len())
}

/// The placeholder for the issue id in an `issue-url`.
pub const ID: &str = "{id}";

/// Where an issue id such as `ABC-123` opens: the `issue-url` setting, with [`ID`] standing for
/// the id. Unset, issue ids are not links.
static ISSUE_URL: RwLock<Option<String>> = RwLock::new(None);

/// Sets where issue ids open; `None` stops linking them.
pub fn set_issue_url(url: Option<String>) {
    if let Ok(mut slot) = ISSUE_URL.write() {
        *slot = url;
    }
}

/// URLs and references in `line` (one character per column), as half-open column ranges in
/// order, with issue ids linked as the `issue-url` setting says. A reference inside a URL is
/// part of the URL.
pub fn detect(line: &[char]) -> Vec<Link> {
    let issues = ISSUE_URL.read().ok().and_then(|u| u.clone());
    detect_with(line, issues.as_deref())
}

/// [`detect`] with issue ids opening at `issues` (a URL with [`ID`] in it), or not found when
/// `None`.
pub fn detect_with(line: &[char], issues: Option<&str>) -> Vec<Link> {
    let mut out = urls(line);
    let free =
        |a: usize, b: usize, out: &[Link]| out.iter().all(|l| b <= usize::from(l.start) || a >= usize::from(l.end));
    for link in references(line, issues) {
        if free(usize::from(link.start), usize::from(link.end), &out) {
            out.push(link);
        }
    }
    out.sort_by_key(|l| l.start);
    out
}

/// A word character, as `\w` in a regular expression.
fn word_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// The end of the run of characters from `x` that pass `f`.
fn run(line: &[char], x: usize, f: impl Fn(char) -> bool) -> usize {
    line[x..].iter().position(|&c| !f(c)).map_or(line.len(), |n| x + n)
}

/// Issue ids (`\b[A-Z][A-Z0-9]{1,9}-\d+\b`), when `issues` says where they open, and GitHub
/// references (`\b[\w.-]+/[\w.-]+#\d+\b`) in `line`.
fn references(line: &[char], issues: Option<&str>) -> Vec<Link> {
    let mut out = Vec::new();
    let link = |start: usize, end: usize, uri: String| Link {
        start: start as u16,
        end: end as u16,
        uri,
    };
    for x in 0..line.len() {
        let boundary = x == 0 || !word_char(line[x - 1]);
        if let Some(issues) = issues
            && boundary
            && line[x].is_ascii_uppercase()
        {
            let key = run(line, x, |c| c.is_ascii_uppercase() || c.is_ascii_digit());
            let digits = if line.get(key) == Some(&'-') {
                run(line, key + 1, |c| c.is_ascii_digit())
            } else {
                key
            };
            if (2..=10).contains(&(key - x)) && digits > key + 1 && line.get(digits).is_none_or(|&c| !word_char(c)) {
                let id: String = line[x..digits].iter().collect();
                out.push(link(x, digits, issues.replace(ID, &id)));
            }
        }
        if line[x] == '#' {
            let end = run(line, x + 1, |c| c.is_ascii_digit());
            if end == x + 1 || line.get(end).is_some_and(|&c| word_char(c)) {
                continue;
            }
            let part = |c: char| word_char(c) || c == '.' || c == '-';
            let back = |to: usize| {
                let mut from = to;
                while from > 0 && part(line[from - 1]) {
                    from -= 1;
                }
                from
            };
            let repo = back(x);
            if repo == x || repo == 0 || line[repo - 1] != '/' {
                continue;
            }
            let mut owner = back(repo - 1);
            // The match starts at a word boundary: the first character that follows a non-word
            // one or starts the line.
            while owner < repo - 1 && owner > 0 && word_char(line[owner - 1]) == word_char(line[owner]) {
                owner += 1;
            }
            if owner == repo - 1 || !(owner == 0 || !word_char(line[owner - 1])) || !word_char(line[owner]) {
                continue;
            }
            let text = |a: usize, b: usize| line[a..b].iter().collect::<String>();
            let uri = format!(
                "https://github.com/{}/{}/issues/{}",
                text(owner, repo - 1),
                text(repo, x),
                text(x + 1, end)
            );
            out.push(link(owner, end, uri));
        }
    }
    out
}

/// URLs with a scheme the terminal opens in `line`.
fn urls(line: &[char]) -> Vec<Link> {
    let mut out = Vec::new();
    let mut x = 0;
    while x < line.len() {
        let starts_word = x == 0 || !line[x - 1].is_alphanumeric();
        let scheme = SCHEMES.iter().find(|s| {
            s.chars()
                .enumerate()
                .all(|(i, c)| line.get(x + i).is_some_and(|l| l.eq_ignore_ascii_case(&c)))
        });
        let Some(scheme) = scheme.filter(|_| starts_word) else {
            x += 1;
            continue;
        };
        let mut end = x + scheme.len();
        while end < line.len() && url_char(line[end]) {
            end += 1;
        }
        end = trim(&line[x..end]) + x;
        if end > x + scheme.len() {
            out.push(Link {
                start: x as u16,
                end: end as u16,
                uri: line[x..end].iter().collect(),
            });
        }
        x = end.max(x + 1);
    }
    out
}

fn url_char(c: char) -> bool {
    !c.is_whitespace() && !c.is_control() && !matches!(c, '<' | '>' | '"' | '\'' | '`' | '│')
}

/// The length of `url` without trailing punctuation and closing brackets it doesn't open.
fn trim(url: &[char]) -> usize {
    let mut end = url.len();
    while end > 0 {
        let c = url[end - 1];
        let unbalanced = |open, close| {
            c == close
                && url[..end].iter().filter(|&&d| d == open).count()
                    < url[..end].iter().filter(|&&d| d == close).count()
        };
        if matches!(c, '.' | ',' | ';' | ':' | '!' | '?')
            || unbalanced('(', ')')
            || unbalanced('[', ']')
            || unbalanced('{', '}')
        {
            end -= 1;
        } else {
            break;
        }
    }
    end
}

/// The link at column `x` of a row: an OSC 8 hyperlink first, else a URL in the text.
pub fn at(row: &PlainRow, line: &[char], x: u16) -> Option<Link> {
    if let Some((start, end, uri)) = row.links.iter().find(|(a, b, _)| (*a..*b).contains(&x)) {
        return allowed(uri).then(|| Link {
            start: *start,
            end: *end,
            uri: uri.clone(),
        });
    }
    detect(line).into_iter().find(|l| (l.start..l.end).contains(&x))
}

/// Opens `uri` with the default app for its scheme.
pub fn open(uri: &str) {
    if !allowed(uri) {
        return;
    }
    if let Err(e) = std::process::Command::new("/usr/bin/open").arg(uri).spawn() {
        eprintln!("lena: cannot open {uri}: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ISSUES: &str = "https://tracker.example/acme/issue/{id}";

    fn found(text: &str) -> Vec<String> {
        detect_with(&text.chars().collect::<Vec<_>>(), Some(ISSUES))
            .into_iter()
            .map(|l| l.uri)
            .collect()
    }

    #[test]
    fn urls_are_found_without_trailing_punctuation() {
        assert_eq!(found("see https://example.com/a?b=1."), ["https://example.com/a?b=1"]);
        assert_eq!(found("(http://x.org/wiki/A_(b)) ok"), ["http://x.org/wiki/A_(b)"]);
        assert_eq!(
            found("mail mailto:me@example.com, file:///tmp/a.txt"),
            ["mailto:me@example.com", "file:///tmp/a.txt"]
        );
        assert_eq!(found("<https://a.b/c>"), ["https://a.b/c"]);
    }

    #[test]
    fn other_schemes_and_bare_prefixes_are_ignored() {
        assert!(found("ftp://example.com ssh://host javascript:alert(1)").is_empty());
        assert!(found("https:// xhttps://a.b").is_empty());
        assert!(!allowed("javascript:alert(1)"));
        assert!(!allowed("-a"));
        assert!(allowed("HTTPS://example.com"));
    }

    #[test]
    fn issue_ids_open_in_the_tracker() {
        let issue = |id: &str| ISSUES.replace(ID, id);
        assert_eq!(found("fixes ABC-123."), [issue("ABC-123")]);
        assert_eq!(found("(FPE2-7) and AB-1"), [issue("FPE2-7"), issue("AB-1")]);
        assert_eq!(found("feat/ABC-12-login"), [issue("ABC-12")]);
        assert!(found("A-1 abc-12 ABC-12x xABC-12 ABCDEFGHIJK-1 ABC-").is_empty());
    }

    #[test]
    fn issue_ids_are_not_links_without_an_issue_url() {
        let line: Vec<char> = "fixes ABC-123 in o/r#2".chars().collect();
        let uris: Vec<String> = detect_with(&line, None).into_iter().map(|l| l.uri).collect();
        assert_eq!(uris, ["https://github.com/o/r/issues/2"]);
    }

    #[test]
    fn github_references_open_the_issue() {
        assert_eq!(
            found("see Zovaris/terminal#42, ok"),
            ["https://github.com/Zovaris/terminal/issues/42"]
        );
        assert_eq!(
            found("(rust-lang/rust.vim#7)"),
            ["https://github.com/rust-lang/rust.vim/issues/7"]
        );
        assert_eq!(found("a/b/c#1"), ["https://github.com/b/c/issues/1"]);
        assert!(found("owner/repo#12x repo#12 /repo#1 owner/#1").is_empty());
    }

    #[test]
    fn a_reference_inside_a_url_belongs_to_the_url() {
        assert_eq!(
            found("https://github.com/o/r/pull/1#ABC-1 then o/r#2"),
            [
                "https://github.com/o/r/pull/1#ABC-1".to_string(),
                "https://github.com/o/r/issues/2".to_string()
            ]
        );
    }

    #[test]
    fn columns_count_characters_not_bytes() {
        let line: Vec<char> = "ñ é https://a.b".chars().collect();
        let link = &detect(&line)[0];
        assert_eq!((link.start, link.end), (4, 15));
    }

    #[test]
    fn a_hyperlink_wins_over_the_text_under_it() {
        let row = PlainRow {
            text: "docs https://a.b".into(),
            links: vec![(0, 4, "https://docs.rs".into()), (5, 16, "javascript:x".into())],
            ..PlainRow::default()
        };
        let line: Vec<char> = row.text.chars().collect();
        assert_eq!(at(&row, &line, 2).map(|l| l.uri), Some("https://docs.rs".into()));
        assert_eq!(
            at(&row, &line, 7),
            None,
            "a hyperlink with another scheme is not opened"
        );
        assert_eq!(at(&row, &line, 4), None);
    }
}
