//! The recent projects the hub's Projects page lists: the folders (the top of a git work tree,
//! else the folder itself) the tabs have been in, newest first and capped at [`CAP`], kept in
//! `~/.config/lena/recent-projects` as `seconds<TAB>path` lines. Nothing scans the disk: a folder
//! is only listed once a pane has been in it. When `zoxide` is installed its folders follow,
//! asked once per launch off the UI thread the first time the page opens; without it the page
//! shows the recent ones alone.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};

use rune::Waker;

/// How many recent folders are kept.
pub const CAP: usize = 30;
/// How many of zoxide's folders are shown.
const ZOXIDE_CAP: usize = 50;
const FILE: &str = "recent-projects";

/// A folder and when a tab was last in it, in seconds since 1970.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recent {
    pub path: PathBuf,
    pub at: u64,
}

#[derive(Default)]
pub struct Projects {
    /// Newest first.
    pub recent: Vec<Recent>,
    /// What `zoxide query -l` listed, best first; empty without zoxide.
    pub zoxide: Vec<PathBuf>,
    asked: bool,
    answer: Option<Receiver<Vec<PathBuf>>>,
    /// The home folder, never listed as a project.
    home: Option<PathBuf>,
    /// Where the list is written; `None` in scenes and tests, which write nothing.
    dir: Option<PathBuf>,
    wake: Option<Waker>,
}

impl Projects {
    /// Reads the recent list.
    pub fn load(wake: Waker) -> Self {
        let dir = crate::settings::path().and_then(|p| p.parent().map(Path::to_path_buf));
        let recent = dir
            .as_ref()
            .and_then(|d| std::fs::read_to_string(d.join(FILE)).ok())
            .map(|t| parse(&t))
            .unwrap_or_default();
        Projects {
            recent,
            home: crate::tab::home(),
            dir,
            wake: Some(wake),
            ..Projects::default()
        }
    }

    /// Puts `path` first, dated `now`; true when the list changed. The home folder and `/` are
    /// not projects.
    pub fn remember(&mut self, path: &Path, now: u64) -> bool {
        if path.parent().is_none() || self.home.as_deref() == Some(path) {
            return false;
        }
        if let Some(first) = self.recent.first_mut()
            && first.path == path
        {
            // Already first: refresh the time without a write each time a pane moves inside it.
            first.at = now;
            return false;
        }
        self.recent.retain(|r| r.path != path);
        self.recent.insert(
            0,
            Recent {
                path: path.to_path_buf(),
                at: now,
            },
        );
        self.recent.truncate(CAP);
        self.save();
        true
    }

    /// Asks zoxide for its folders, once per launch and off the UI thread.
    pub fn ask_zoxide(&mut self) {
        if self.asked {
            return;
        }
        self.asked = true;
        let Some(wake) = self.wake.clone() else { return };
        let (tx, rx) = channel();
        self.answer = Some(rx);
        std::thread::spawn(move || {
            let _ = tx.send(zoxide());
            wake();
        });
    }

    /// Takes zoxide's answer when it came; true when it did.
    pub fn poll(&mut self) -> bool {
        let Some(rx) = &self.answer else { return false };
        let Ok(list) = rx.try_recv() else { return false };
        self.answer = None;
        self.zoxide = list;
        true
    }

    fn save(&self) {
        let Some(dir) = &self.dir else { return };
        let result = std::fs::create_dir_all(dir).and_then(|_| std::fs::write(dir.join(FILE), format(&self.recent)));
        if let Err(e) = result {
            eprintln!("lena: cannot write {}: {e}", dir.join(FILE).display());
        }
    }
}

/// The folder a pane in `cwd` counts as: the top of its git work tree, else `cwd`.
pub fn root_of(cwd: &Path, git: Option<&crate::probe::Git>) -> PathBuf {
    git.map_or_else(|| cwd.to_path_buf(), |g| g.root.clone())
}

/// `zoxide query -l`, best first; empty when zoxide is missing or fails.
fn zoxide() -> Vec<PathBuf> {
    let Ok(out) = std::process::Command::new("zoxide")
        .args(["query", "-l"])
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
    else {
        return Vec::new();
    };
    if !out.status.success() {
        return Vec::new();
    }
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .take(ZOXIDE_CAP)
        .map(PathBuf::from)
        .collect()
}

/// The entries of a recent-projects file; a line that does not parse is skipped, and a folder
/// listed twice keeps its first line.
pub fn parse(text: &str) -> Vec<Recent> {
    let mut out: Vec<Recent> = Vec::new();
    for line in text.lines() {
        let Some((at, path)) = line.split_once('\t') else {
            continue;
        };
        let (Ok(at), path) = (at.trim().parse(), PathBuf::from(path)) else {
            continue;
        };
        if path.as_os_str().is_empty() || out.iter().any(|r| r.path == path) {
            continue;
        }
        out.push(Recent { path, at });
    }
    out.truncate(CAP);
    out
}

/// The file's text for `list`.
pub fn format(list: &[Recent]) -> String {
    list.iter()
        .map(|r| format!("{}\t{}\n", r.at, r.path.display()))
        .collect()
}

/// A few folders for the scenes, under the real home folder so they show as `~` on every
/// machine.
#[cfg(any(test, feature = "tooling"))]
pub fn sample(now: u64) -> Projects {
    let home = crate::tab::home().unwrap_or_else(|| PathBuf::from("/Users/me"));
    let at = |p: &str, ago: u64| Recent {
        path: home.join(p),
        at: now - ago,
    };
    Projects {
        recent: vec![
            at("Codes/terminal", 60),
            at("Codes/terminal-fix", 600),
            at("Codes/site", 86_400),
            at("dotfiles", 3 * 86_400),
            at("Codes/rune", 8 * 86_400),
            at("Documents/notes", 9 * 86_400),
        ],
        home: Some(home),
        asked: true,
        ..Projects::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn empty() -> Projects {
        Projects {
            home: Some("/Users/me".into()),
            ..Projects::default()
        }
    }

    #[test]
    fn remembering_moves_a_folder_first_and_caps_the_list() {
        let mut p = empty();
        assert!(p.remember(Path::new("/a"), 1));
        assert!(p.remember(Path::new("/b"), 2));
        assert!(!p.remember(Path::new("/b"), 3), "already first");
        assert_eq!(p.recent[0].at, 3, "its time still moves");
        assert!(p.remember(Path::new("/a"), 4));
        let order: Vec<_> = p.recent.iter().map(|r| r.path.clone()).collect();
        assert_eq!(order, [PathBuf::from("/a"), PathBuf::from("/b")]);
        for i in 0..40 {
            p.remember(Path::new(&format!("/d{i}")), 10 + i);
        }
        assert_eq!(p.recent.len(), CAP);
        assert_eq!(p.recent[0].path, PathBuf::from("/d39"));
    }

    #[test]
    fn home_and_root_are_not_projects() {
        let mut p = empty();
        assert!(!p.remember(Path::new("/Users/me"), 1));
        assert!(!p.remember(Path::new("/"), 1));
        assert!(p.recent.is_empty());
    }

    #[test]
    fn the_file_round_trips_and_skips_bad_lines() {
        let list = vec![
            Recent {
                path: "/x/a b".into(),
                at: 5,
            },
            Recent {
                path: "/y".into(),
                at: 3,
            },
        ];
        assert_eq!(parse(&format(&list)), list);
        let read = parse("nonsense\n7\t/x/a b\nzz\t/q\n1\t/x/a b\n2\t\n");
        assert_eq!(
            read,
            vec![Recent {
                path: "/x/a b".into(),
                at: 7
            }]
        );
    }

    #[test]
    fn a_folder_in_a_repo_counts_as_its_top() {
        assert_eq!(root_of(Path::new("/r/src"), None), PathBuf::from("/r/src"));
    }

    #[test]
    fn zoxide_is_asked_once_and_never_without_a_waker() {
        let mut p = empty();
        p.ask_zoxide();
        p.ask_zoxide();
        assert!(p.answer.is_none(), "scenes and tests start no process");
        assert!(!p.poll());
    }
}
