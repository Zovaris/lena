//! Rune's head elision with `max_lines(1)` cuts the first character of some strings that fit (see
//! DESIGN.md), so single-line text cut at its start uses `truncate_head` instead.

#[cfg(test)]
mod tests {
    #[test]
    fn no_text_is_cut_with_elide_head() {
        let mut stack = vec![std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/src"))];
        let needle = [".elide", "_head()"].concat();
        while let Some(dir) = stack.pop() {
            for entry in std::fs::read_dir(dir).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    stack.push(path);
                } else if path.extension().is_some_and(|e| e == "rs") {
                    let text = std::fs::read_to_string(&path).unwrap();
                    assert!(!text.contains(&needle), "{} uses elide_head", path.display());
                }
            }
        }
    }
}
