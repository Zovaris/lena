use super::*;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

fn locales() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("locales")
}

fn catalog(id: &str) -> Map<String, Value> {
    let path = locales().join("app").join(format!("{id}.json"));
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    match serde_json::from_str(&text) {
        Ok(Value::Object(map)) => map,
        _ => panic!("{} is not a JSON object", path.display()),
    }
}

/// Every locale the app ships, from `locales.json`.
fn ids() -> Vec<String> {
    let text = std::fs::read_to_string(locales().join("locales.json")).expect("locales.json");
    let v: Value = serde_json::from_str(&text).expect("locales.json is JSON");
    v["locales"]
        .as_array()
        .expect("locales")
        .iter()
        .map(|l| l["id"].as_str().expect("id").to_string())
        .collect()
}

/// The `{{name}}` placeholders of a message.
fn args(message: &str) -> BTreeSet<&str> {
    message
        .split("{{")
        .skip(1)
        .filter_map(|rest| rest.split_once("}}").map(|(name, _)| name))
        .collect()
}

#[test]
fn every_locale_has_every_key_with_the_same_placeholders() {
    let en = catalog("en");
    let mut problems = Vec::new();
    for id in ids().iter().filter(|id| *id != "en") {
        let other = catalog(id);
        for (key, message) in &en {
            match other.get(key).and_then(Value::as_str) {
                None => problems.push(format!("{id}: missing `{key}`")),
                Some(translated) => {
                    // A plural's `.one` form may spell its count out instead of using `{{count}}`.
                    let mut want = args(message.as_str().unwrap_or_default());
                    let mut got = args(translated);
                    if key.ends_with(".one") {
                        want.remove("count");
                        got.remove("count");
                    }
                    if want != got {
                        problems.push(format!("{id}: `{key}` takes {want:?}, not {got:?}"));
                    }
                }
            }
        }
        for key in other.keys().filter(|k| !en.contains_key(*k)) {
            problems.push(format!("{id}: `{key}` is not in en"));
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn messages_are_trimmed_and_not_empty() {
    for id in ids() {
        for (key, message) in catalog(&id) {
            let m = message
                .as_str()
                .unwrap_or_else(|| panic!("{id}: `{key}` is not a string"));
            assert!(!m.is_empty() && m.trim() == m, "{id}: `{key}` is empty or padded");
        }
    }
}

#[test]
fn spanish_shows_when_picked_and_english_is_the_fallback() {
    let key = Key::named(KEYS, "settings.language.system");
    let es = I18N.find_locale("es").expect("es");
    assert_eq!(I18N.text_in(0, key), "System");
    assert_eq!(I18N.text_in(es, key), "Sistema");
    assert_eq!(Language::from_key("es"), Some(Language::Es));
    assert_eq!(Language::from_key("fr"), None);
}

/// Calls that put their first argument on screen (`label(` covers `.label(` too); words in a
/// literal there are untranslated text. A line that means it (a key cap's name, a Docker label) ends with
/// `// i18n: verbatim`.
const SHOWN: &[&str] = &[
    "text(\"",
    "hint(\"",
    "group(\"",
    "label(\"",
    ".placeholder(\"",
    "tooltip(\"",
];

/// The folders whose code draws the chrome.
const DRAWN: &[&str] = &["chrome", "picker", "gitview", "docker", "sysmon"];

#[test]
fn the_chrome_shows_no_literal_text() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut found = Vec::new();
    let mut dirs: Vec<PathBuf> = DRAWN.iter().map(|d| root.join(d)).collect();
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(&dir).expect("source folder").flatten() {
            let path = entry.path();
            if path.is_dir() {
                dirs.push(path);
                continue;
            }
            if path.extension().is_none_or(|e| e != "rs")
                || path.file_name().is_some_and(|n| n == "tests.rs" || n == "samples.rs")
            {
                continue;
            }
            let source = std::fs::read_to_string(&path).expect("source file");
            // Tests at the bottom of a file may name what they look for.
            let code = source.split("#[cfg(test)]\nmod tests").next().unwrap_or_default();
            for (n, line) in code.lines().enumerate() {
                if line.trim_start().starts_with("//") || line.ends_with("// i18n: verbatim") {
                    continue;
                }
                for call in SHOWN {
                    for (at, _) in line.match_indices(call) {
                        // Words to read: capitalized, or more than one; `context-ssh` is a key.
                        let literal = line[at + call.len()..].split('"').next().unwrap_or_default();
                        if literal.starts_with(char::is_uppercase) || literal.contains(' ') {
                            found.push(format!("{}:{}: {}", path.display(), n + 1, line.trim()));
                        }
                    }
                }
            }
        }
    }
    assert!(found.is_empty(), "UI text should come from t!():\n{}", found.join("\n"));
}
