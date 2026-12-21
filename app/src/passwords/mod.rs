//! Saved passwords: each a label and an optional host, with its secret in the macOS Keychain.
//! Only the labels and hosts are written to disk (`~/.config/lena/passwords`); a secret is
//! read from the Keychain when it is pasted, pasted as the focused program expects a paste
//! (bracketed when it asked), and wiped from memory right after. Nothing shows, logs or
//! snapshots a secret.

pub mod keychain;

use std::path::{Path, PathBuf};
use std::rc::Rc;

use keychain::{Backend, Keychain};
use rune::{SecretInput, SecretString, TextEdit};

use crate::State;
use crate::panes::Pane;
use crate::tab::PaneAt;

/// A saved password, without its secret.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub label: String,
    /// The host it is for, which ranks it first while the focused pane is on that host.
    pub host: Option<String>,
}

/// The settings form that adds a password.
#[derive(Default)]
pub struct Draft {
    pub label: TextEdit,
    pub host: TextEdit,
    pub secret: SecretInput,
    pub error: Option<String>,
}

/// The saved passwords and where their secrets are.
pub struct Vault {
    pub entries: Vec<Entry>,
    pub draft: Draft,
    backend: Rc<dyn Backend>,
    /// The labels file; `None` in scenes and tests, which write nothing.
    path: Option<PathBuf>,
}

impl Default for Vault {
    fn default() -> Self {
        Vault {
            entries: Vec::new(),
            draft: Draft::default(),
            backend: Rc::new(Keychain),
            path: None,
        }
    }
}

impl Vault {
    /// The saved labels, with their secrets in the login Keychain.
    pub fn load() -> Self {
        let path = crate::settings::path().and_then(|p| p.parent().map(|d| d.join("passwords")));
        Vault {
            entries: path.as_deref().map(read).unwrap_or_default(),
            path,
            ..Vault::default()
        }
    }

    /// A vault over `backend`, writing nothing to disk.
    #[cfg(test)]
    pub fn with_backend(backend: Rc<dyn Backend>) -> Self {
        Vault {
            backend,
            ..Vault::default()
        }
    }

    /// Saves `secret` under `label`, replacing an entry with that label.
    pub fn add(&mut self, label: &str, host: Option<&str>, secret: &SecretString) -> Result<(), String> {
        let label = label.trim();
        if label.is_empty() {
            return Err(crate::t!("passwords.error.no-label").into());
        }
        if label.contains(char::is_control) || host.is_some_and(|h| h.contains(char::is_control)) {
            return Err(crate::t!("passwords.error.tabs").into());
        }
        if secret.is_empty() {
            return Err(crate::t!("passwords.error.empty").into());
        }
        self.backend
            .store(label, secret)
            .map_err(|e| crate::t!("passwords.error.refused", error = e))?;
        let entry = Entry {
            label: label.to_string(),
            host: host.map(str::trim).filter(|h| !h.is_empty()).map(str::to_string),
        };
        match self.entries.iter().position(|e| e.label == label) {
            Some(i) => self.entries[i] = entry,
            None => self.entries.push(entry),
        }
        self.write();
        Ok(())
    }

    /// Saves the form's password; the secret leaves the form either way, wiped.
    pub fn save_draft(&mut self) -> bool {
        let secret = self.draft.secret.take_secret();
        let (label, host) = (self.draft.label.text.clone(), self.draft.host.text.clone());
        let host = Some(host.as_str()).filter(|h| !h.trim().is_empty());
        match self.add(&label, host, &secret) {
            Ok(()) => {
                self.draft = Draft::default();
                true
            }
            Err(why) => {
                self.draft.error = Some(why);
                false
            }
        }
    }

    /// Forgets the password labelled `label`, in the Keychain too.
    pub fn remove(&mut self, label: &str) -> Result<(), String> {
        let result = self.backend.remove(label);
        // An entry already gone from the Keychain is still removed from the list.
        self.entries.retain(|e| e.label != label);
        self.write();
        result
    }

    /// Calls `f` with the secret labelled `label`, wiping it afterwards.
    pub fn with_secret<R>(&self, label: &str, f: impl FnOnce(&str) -> R) -> Result<R, String> {
        let secret = self.backend.load(label)?;
        Ok(secret.expose_secret(f))
    }

    /// The entries, those for `host` first.
    pub fn ordered(&self, host: Option<&str>) -> Vec<&Entry> {
        let mut out: Vec<&Entry> = self.entries.iter().collect();
        out.sort_by_key(|e| host.is_none() || e.host.as_deref() != host);
        out
    }

    fn write(&self) {
        let Some(path) = &self.path else { return };
        let text: String = self
            .entries
            .iter()
            .map(|e| format!("{}\t{}\n", e.label, e.host.as_deref().unwrap_or("")))
            .collect();
        let result = path
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|_| std::fs::write(path, text));
        if let Err(e) = result {
            eprintln!("lena: cannot write {}: {e}", path.display());
        }
    }
}

/// The entries in a labels file: `label<TAB>host` per line.
fn read(path: &Path) -> Vec<Entry> {
    std::fs::read_to_string(path).map(|t| parse(&t)).unwrap_or_default()
}

fn parse(text: &str) -> Vec<Entry> {
    text.lines()
        .filter_map(|line| {
            let (label, host) = line.split_once('\t').unwrap_or((line, ""));
            let label = label.trim();
            (!label.is_empty()).then(|| Entry {
                label: label.to_string(),
                host: Some(host.trim()).filter(|h| !h.is_empty()).map(str::to_string),
            })
        })
        .collect()
}

/// Whether `line`, the text before the cursor, asks for a password: it ends in a colon after
/// "password" or "passphrase", as `sudo`, `ssh` and `git` ask.
pub fn at_prompt(line: &str) -> bool {
    let line = line.trim_end().to_lowercase();
    line.ends_with(':') && (line.contains("password") || line.contains("passphrase"))
}

/// The text before the cursor on its line in `pane`.
pub fn cursor_line(pane: &Pane) -> String {
    let (x, y) = pane.cursor;
    pane.lines
        .get(usize::from(y))
        .map(|l| {
            l.iter()
                .take(usize::from(x))
                .filter(|c| **c != crate::selection::SPACER)
                .collect()
        })
        .unwrap_or_default()
}

/// Whether to offer a saved password: the focused pane shows a password prompt and some are
/// saved.
pub fn offer(s: &State) -> bool {
    let pane = s.tabs[s.active].focused();
    !s.vault.entries.is_empty()
        && matches!(s.overlay, crate::app::Overlay::None)
        && pane.term.is_some()
        && at_prompt(&cursor_line(pane))
}

/// Focuses the pane at `to` and pastes the secret labelled `label` into it. When that pane is
/// gone, pastes nothing and says so.
pub fn paste(s: &mut State, label: &str, to: PaneAt) {
    if s.pane_at(to).is_none() {
        s.say(crate::t!("passwords.pane-gone"));
        return;
    }
    if let Some(i) = s.tab_at(to.0) {
        s.focus_pane(i, to.1);
    }
    let pane = s.tabs[s.active].focused_mut();
    let Some(term) = &pane.term else { return };
    pane.selection = None;
    // The copy handed to the terminal thread is the one that reaches the program.
    if let Err(e) = s.vault.with_secret(label, |secret| term.paste(secret.to_owned())) {
        eprintln!("lena: cannot read the password \"{label}\" from the Keychain: {e}");
    }
}

/// Saved passwords for scenes, with no secrets behind them.
#[cfg(any(test, feature = "tooling"))]
pub fn sample() -> Vault {
    let entry = |label: &str, host: Option<&str>| Entry {
        label: label.into(),
        host: host.map(Into::into),
    };
    Vault {
        entries: vec![
            entry("sudo", None),
            entry("deploy on web-1", Some("web-1")),
            entry("NAS admin", Some("nas")),
        ],
        ..Vault::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use keychain::Mock;

    fn vault() -> (Rc<Mock>, Vault) {
        let mock = Rc::new(Mock::default());
        (mock.clone(), Vault::with_backend(mock))
    }

    /// A window of two tabs whose second one opened the password picker, and what each pane is
    /// sent.
    fn asking() -> (State, PaneAt, Vec<std::sync::mpsc::Receiver<crate::vt::ToVt>>) {
        let mut s = crate::init();
        let (_, mut v) = vault();
        v.add("db", None, &SecretString::from("hunter2")).unwrap();
        s.vault = v;
        s.open_tab();
        let sent = s
            .tabs
            .iter_mut()
            .map(|t| {
                let (term, sent) = crate::vt::Handle::recorded();
                t.focused_mut().term = Some(term);
                sent
            })
            .collect();
        let at = s.focused_at();
        (s, at, sent)
    }

    fn pasted(sent: &std::sync::mpsc::Receiver<crate::vt::ToVt>) -> bool {
        sent.try_iter().any(|m| matches!(m, crate::vt::ToVt::Paste(_)))
    }

    #[test]
    fn a_password_goes_only_to_the_pane_it_was_picked_for() {
        let (mut s, at, sent) = asking();
        s.active = 0;
        paste(&mut s, "db", at);
        assert!(!pasted(&sent[0]) && pasted(&sent[1]));
        assert_eq!(s.active, 1, "the pane that got it shows");

        let (mut s, at, sent) = asking();
        s.close(1);
        paste(&mut s, "db", at);
        assert!(!pasted(&sent[0]), "the pane is gone, so no other gets it");
        assert!(s.notice.is_some());
    }

    #[test]
    fn a_saved_secret_goes_to_the_keychain_and_only_its_label_to_disk() {
        let (mock, mut v) = vault();
        let dir = std::env::temp_dir().join(format!("terminal-passwords-{}", std::process::id()));
        v.path = Some(dir.join("passwords"));
        v.add("db", Some("db-prod"), &SecretString::from("hunter2")).unwrap();
        assert_eq!(mock.secrets.borrow().get("db").map(String::as_str), Some("hunter2"));
        let on_disk = std::fs::read_to_string(dir.join("passwords")).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(on_disk, "db\tdb-prod\n");
        assert!(!on_disk.contains("hunter2"));
        assert_eq!(parse(&on_disk), v.entries);
        assert_eq!(v.with_secret("db", str::len), Ok(7));
    }

    #[test]
    fn saving_a_label_again_replaces_it_and_removing_forgets_it() {
        let (mock, mut v) = vault();
        v.add("db", None, &SecretString::from("one")).unwrap();
        v.add("db", Some("box"), &SecretString::from("two")).unwrap();
        assert_eq!(v.entries.len(), 1);
        assert_eq!(v.with_secret("db", str::to_string).unwrap(), "two");
        v.remove("db").unwrap();
        assert!(v.entries.is_empty());
        assert!(mock.secrets.borrow().is_empty());
        assert!(v.with_secret("db", |_| ()).is_err());
    }

    #[test]
    fn the_form_refuses_what_it_cannot_save_and_wipes_the_secret_either_way() {
        let (mock, mut v) = vault();
        v.draft.secret = SecretInput::new("s3cret");
        assert!(!v.save_draft(), "no label");
        assert!(v.draft.secret.is_empty(), "the secret leaves the form");
        v.draft.label = TextEdit::new("sudo");
        assert!(!v.save_draft(), "no secret");
        v.draft.secret = SecretInput::new("s3cret");
        mock.locked.set(true);
        assert!(!v.save_draft());
        assert!(v.draft.error.as_deref().unwrap().contains("Keychain"));
        assert!(v.entries.is_empty(), "nothing is listed that the Keychain refused");
        mock.locked.set(false);
        v.draft.secret = SecretInput::new("s3cret");
        assert!(v.save_draft());
        assert_eq!(v.entries[0].label, "sudo");
        assert!(v.draft.label.text.is_empty());
    }

    #[test]
    fn a_locked_keychain_still_lets_an_entry_go() {
        let (mock, mut v) = vault();
        v.add("x", None, &SecretString::from("y")).unwrap();
        mock.locked.set(true);
        assert!(v.remove("x").is_err());
        assert!(v.entries.is_empty());
    }

    #[test]
    fn entries_for_the_current_host_come_first() {
        let v = sample();
        let labels = |host| v.ordered(host).iter().map(|e| e.label.as_str()).collect::<Vec<_>>();
        assert_eq!(labels(Some("nas")), ["NAS admin", "sudo", "deploy on web-1"]);
        assert_eq!(labels(None), ["sudo", "deploy on web-1", "NAS admin"]);
    }

    #[test]
    fn password_prompts_are_recognised() {
        for line in [
            "[sudo] password for me: ",
            "Password:",
            "deploy@10.0.4.12's password: ",
            "Enter passphrase for key '/Users/me/.ssh/id_ed25519': ",
            "Password for 'https://me@github.com': ",
        ] {
            assert!(at_prompt(line), "{line}");
        }
        for line in ["$ echo password", "password: changed", "~ $ ", "Username:"] {
            assert!(!at_prompt(line), "{line}");
        }
    }
}
