//! The monospaced font families installed on the Mac, for the font picker. Listed through
//! CoreText on a thread of their own the first time the picker shows, then kept for the life of
//! the app; and the check, also off the UI thread, that the family the config names is there.

use std::sync::mpsc::{Receiver, channel};

use rune::{TextEdit, Waker};

use crate::theme::FAMILY;

/// The bundled Nerd Font symbols, monospaced but only icons: never offered.
const SYMBOLS: &str = "Symbols Nerd Font Mono";

/// The installed monospaced families and the picker's search.
#[derive(Default)]
pub struct Fonts {
    list: List,
    /// What the picker's search field holds.
    pub query: TextEdit,
    /// The answer to whether the configured family is installed, while it is pending.
    check: Option<(String, Receiver<bool>)>,
}

#[derive(Default)]
enum List {
    /// Not asked for yet.
    #[default]
    Idle,
    Loading(Receiver<Vec<String>>),
    Ready(Vec<String>),
}

impl Fonts {
    /// A catalog that already holds `families`, as scenes and tests draw it.
    pub fn fixed(families: &[&str]) -> Self {
        Fonts {
            list: List::Ready(families.iter().map(|f| (*f).to_string()).collect()),
            ..Fonts::default()
        }
    }

    /// Starts listing the installed families, once; `wake` redraws when they are in.
    pub fn want(&mut self, wake: &Waker) {
        if !matches!(self.list, List::Idle) {
            return;
        }
        let (tx, rx) = channel();
        let wake = wake.clone();
        let spawned = std::thread::Builder::new().name("fonts".into()).spawn(move || {
            let installed = rune::text::installed_families();
            let _ = tx.send(monospaced(installed.iter().map(|f| (f.name(), f.monospace()))));
            wake();
        });
        match spawned {
            Ok(_) => self.list = List::Loading(rx),
            Err(e) => {
                eprintln!("lena: cannot list the fonts: {e}");
                self.list = List::Ready(vec![FAMILY.to_string()]);
            }
        }
    }

    /// Checks on another thread that `family` is installed; [`Fonts::poll`] reports it if not.
    pub fn check(&mut self, family: &str, wake: &Waker) {
        if family == FAMILY {
            return;
        }
        let (tx, rx) = channel();
        let (name, wake) = (family.to_string(), wake.clone());
        let spawned = std::thread::Builder::new().name("font-check".into()).spawn(move || {
            let _ = tx.send(rune::text::family_maps(&name, 'M').is_some());
            wake();
        });
        if spawned.is_ok() {
            self.check = Some((family.to_string(), rx));
        }
    }

    /// Takes the list once it is in: true when there is something new to draw. The second value
    /// is the configured family when the check found it missing.
    pub fn poll(&mut self) -> (bool, Option<String>) {
        let mut changed = false;
        if let List::Loading(rx) = &self.list
            && let Ok(list) = rx.try_recv()
        {
            self.list = List::Ready(list);
            changed = true;
        }
        let mut missing = None;
        if let Some((family, rx)) = &self.check
            && let Ok(found) = rx.try_recv()
        {
            missing = (!found).then(|| family.clone());
            self.check = None;
        }
        (changed, missing)
    }

    /// Whether the list is still being made.
    pub fn loading(&self) -> bool {
        !matches!(self.list, List::Ready(_))
    }

    /// The families to offer: those matching the search, with `current` (even when it is not
    /// installed) and the bundled font while the list is not in yet.
    pub fn offered(&self, current: &str) -> Vec<String> {
        let mut all: Vec<String> = match &self.list {
            List::Ready(list) => list.clone(),
            _ => vec![FAMILY.to_string()],
        };
        if !all.iter().any(|f| f == current) {
            all.insert(
                usize::from(all.first().is_some_and(|f| f == FAMILY)),
                current.to_string(),
            );
        }
        matching(&all, &self.query.text)
    }

    /// The first family the search finds; none while nothing is typed or when nothing matches.
    pub fn found(&self, current: &str) -> Option<String> {
        if self.query.text.trim().is_empty() {
            return None;
        }
        self.offered(current).into_iter().next()
    }
}

/// The monospaced families among `installed` (name, monospaced), the bundled font first.
pub fn monospaced<'a>(installed: impl IntoIterator<Item = (&'a str, bool)>) -> Vec<String> {
    let mut out = vec![FAMILY.to_string()];
    for (name, mono) in installed {
        if mono && name != SYMBOLS && !name.starts_with('.') && !out.iter().any(|f| f == name) {
            out.push(name.to_string());
        }
    }
    out
}

/// The families whose names contain `query`, ignoring case and spaces at its ends.
pub fn matching(families: &[String], query: &str) -> Vec<String> {
    let q = query.trim().to_lowercase();
    families
        .iter()
        .filter(|f| q.is_empty() || f.to_lowercase().contains(&q))
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_monospaced_families_are_offered_the_bundled_one_first() {
        let installed = [
            ("Helvetica", false),
            ("Menlo", true),
            (SYMBOLS, true),
            ("JetBrains Mono", true),
            (".Hidden Mono", true),
            ("Monaco", true),
        ];
        assert_eq!(monospaced(installed), ["JetBrains Mono", "Menlo", "Monaco"]);
    }

    #[test]
    fn the_search_ignores_case() {
        let list: Vec<String> = ["JetBrains Mono", "Menlo", "Monaco"].map(String::from).into();
        assert_eq!(matching(&list, " mon"), ["JetBrains Mono", "Monaco"]);
        assert_eq!(matching(&list, ""), list);
    }

    #[test]
    fn a_family_that_is_not_installed_still_shows_as_chosen() {
        let fonts = Fonts::fixed(&["JetBrains Mono", "Menlo"]);
        assert_eq!(fonts.offered("Gone Mono"), ["JetBrains Mono", "Gone Mono", "Menlo"]);
        assert!(!fonts.loading());
        assert!(Fonts::default().loading());
        assert_eq!(Fonts::default().offered("Menlo"), ["JetBrains Mono", "Menlo"]);
    }
}
