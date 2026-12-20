//! The hosts an OpenSSH client config names: each `Host` line's concrete names with the
//! `HostName`, `User` and `Port` of their block. Patterns (`*`, `?`, `!`) and `Match` blocks are
//! skipped, `Include` is followed (globs in its last part, relative paths from `~/.ssh`), and the
//! first value given for a host wins, as `ssh` reads it. The terminal's own hosts file uses the
//! same format, so [`write`] produces what [`parse`] reads.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// One host as a config block describes it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Entry {
    /// What `Host` calls it, and what `ssh` is given.
    pub alias: String,
    pub hostname: Option<String>,
    pub user: Option<String>,
    pub port: Option<u16>,
}

/// How deep `Include` may nest, as OpenSSH limits it.
const MAX_DEPTH: usize = 16;

/// Where a config file first names a host: the file and its 1-based line.
pub type Origin = (PathBuf, usize);

/// The hosts in the config file at `path` and the files it includes, each with the file and
/// 1-based line of the `Host` line that first names it. `home` resolves `~` and relative includes
/// (from `home/.ssh`). A missing or unreadable file names none.
pub fn load(path: &Path, home: &Path) -> Vec<(Entry, Origin)> {
    let mut reader = Reader {
        home,
        seen: HashSet::new(),
        out: Vec::new(),
        origins: Vec::new(),
        file: PathBuf::new(),
    };
    reader.file(path, 0);
    reader.out.into_iter().zip(reader.origins).collect()
}

/// The hosts in config `text`, without following includes.
pub fn parse(text: &str) -> Vec<Entry> {
    let mut reader = Reader {
        home: Path::new("/"),
        seen: HashSet::new(),
        out: Vec::new(),
        origins: Vec::new(),
        file: PathBuf::new(),
    };
    reader.text(text, 0, false);
    reader.out
}

/// `entries` as config text [`parse`] reads back.
pub fn write(entries: &[Entry]) -> String {
    let mut out = String::from("# Hosts saved in Lena's settings. Lena rewrites this file.\n");
    for e in entries {
        out.push_str(&format!("\nHost {}\n", quote(&e.alias)));
        if let Some(h) = &e.hostname {
            out.push_str(&format!("  HostName {}\n", quote(h)));
        }
        if let Some(u) = &e.user {
            out.push_str(&format!("  User {}\n", quote(u)));
        }
        if let Some(p) = e.port {
            out.push_str(&format!("  Port {p}\n"));
        }
    }
    out
}

fn quote(s: &str) -> String {
    if s.contains(char::is_whitespace) {
        format!("\"{s}\"")
    } else {
        s.to_string()
    }
}

struct Reader<'a> {
    home: &'a Path,
    /// Files already read, so an include loop ends.
    seen: HashSet<PathBuf>,
    out: Vec<Entry>,
    /// Where each of `out` was first named.
    origins: Vec<Origin>,
    /// The file being read.
    file: PathBuf,
}

impl Reader<'_> {
    fn file(&mut self, path: &Path, depth: usize) {
        if depth > MAX_DEPTH || !self.seen.insert(path.to_path_buf()) {
            return;
        }
        if let Ok(text) = std::fs::read_to_string(path) {
            let outer = std::mem::replace(&mut self.file, path.to_path_buf());
            self.text(&text, depth, true);
            self.file = outer;
        }
    }

    fn text(&mut self, text: &str, depth: usize, includes: bool) {
        // The entries the current block sets values for.
        let mut current: Vec<usize> = Vec::new();
        for (n, line) in text.lines().enumerate() {
            let Some((keyword, args)) = split(line) else { continue };
            match keyword.to_ascii_lowercase().as_str() {
                "host" => {
                    current.clear();
                    for name in args.iter().filter(|a| concrete(a)) {
                        let i = match self.out.iter().position(|e| e.alias == *name) {
                            Some(i) => i,
                            None => {
                                self.out.push(Entry {
                                    alias: name.clone(),
                                    ..Entry::default()
                                });
                                self.origins.push((self.file.clone(), n + 1));
                                self.out.len() - 1
                            }
                        };
                        current.push(i);
                    }
                }
                "match" => current.clear(),
                "include" if includes => {
                    for arg in &args {
                        for path in self.expand(arg) {
                            self.file(&path, depth + 1);
                        }
                    }
                }
                "hostname" | "user" | "port" => {
                    let Some(value) = args.first() else { continue };
                    for &i in &current {
                        let e = &mut self.out[i];
                        match keyword.to_ascii_lowercase().as_str() {
                            "hostname" => {
                                e.hostname.get_or_insert_with(|| value.clone());
                            }
                            "user" => {
                                e.user.get_or_insert_with(|| value.clone());
                            }
                            _ => {
                                if e.port.is_none() {
                                    e.port = value.parse().ok();
                                }
                            }
                        }
                    }
                }
                _ => {}
            }
        }
    }

    /// The files an `Include` argument names: `~` expanded, relative to `~/.ssh`, and `*` or
    /// `?` in the last part matched against the folder, in name order.
    fn expand(&self, arg: &str) -> Vec<PathBuf> {
        let path = match arg.strip_prefix("~/") {
            Some(rest) => self.home.join(rest),
            None if Path::new(arg).is_absolute() => PathBuf::from(arg),
            None => self.home.join(".ssh").join(arg),
        };
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        if !name.contains(['*', '?']) {
            return vec![path];
        }
        let Some(dir) = path.parent() else { return Vec::new() };
        let Ok(entries) = std::fs::read_dir(dir) else {
            return Vec::new();
        };
        let mut out: Vec<PathBuf> = entries
            .flatten()
            .filter(|e| glob(&name, &e.file_name().to_string_lossy()))
            .map(|e| e.path())
            .filter(|p| p.is_file())
            .collect();
        out.sort();
        out
    }
}

/// A line's keyword and arguments, quotes removed; `None` for blank lines and comments.
fn split(line: &str) -> Option<(String, Vec<String>)> {
    let line = line.trim();
    if line.is_empty() || line.starts_with('#') {
        return None;
    }
    let at = line.find(|c: char| c.is_whitespace() || c == '=').unwrap_or(line.len());
    let keyword = line[..at].to_string();
    let rest = line[at..].trim_start().trim_start_matches('=').trim_start();
    let mut args = Vec::new();
    let mut word = String::new();
    let mut quoted = false;
    let mut any = false;
    for c in rest.chars() {
        match c {
            '"' => {
                quoted = !quoted;
                any = true;
            }
            '#' if !quoted && word.is_empty() && !any => break,
            c if c.is_whitespace() && !quoted => {
                if any || !word.is_empty() {
                    args.push(std::mem::take(&mut word));
                    any = false;
                }
            }
            c => word.push(c),
        }
    }
    if any || !word.is_empty() {
        args.push(word);
    }
    Some((keyword, args))
}

/// Whether a `Host` pattern names one host rather than matching many.
fn concrete(pattern: &str) -> bool {
    !pattern.is_empty() && !pattern.contains(['*', '?', '!', '%'])
}

/// Whether `name` matches `pattern`, where `*` is any run and `?` any one character.
fn glob(pattern: &str, name: &str) -> bool {
    fn go(p: &[char], n: &[char]) -> bool {
        match p.split_first() {
            None => n.is_empty(),
            Some(('*', rest)) => (0..=n.len()).any(|i| go(rest, &n[i..])),
            Some(('?', rest)) => !n.is_empty() && go(rest, &n[1..]),
            Some((c, rest)) => n.first() == Some(c) && go(rest, &n[1..]),
        }
    }
    let (p, n): (Vec<char>, Vec<char>) = (pattern.chars().collect(), name.chars().collect());
    // Hidden files only match a pattern that starts with a dot, as the shell does.
    (!name.starts_with('.') || pattern.starts_with('.')) && go(&p, &n)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(alias: &str, hostname: Option<&str>, user: Option<&str>, port: Option<u16>) -> Entry {
        Entry {
            alias: alias.into(),
            hostname: hostname.map(Into::into),
            user: user.map(Into::into),
            port,
        }
    }

    #[test]
    fn blocks_give_their_hosts_name_user_and_port() {
        let text = "# work\nHost web-1 web-2\n  HostName 10.0.4.12\n  User deploy\n  Port 2222\n\n\
                    Host mini\n\tHostname=mini.local\n\tuser me # trailing\nHost *\n  User root\n";
        assert_eq!(
            parse(text),
            [
                entry("web-1", Some("10.0.4.12"), Some("deploy"), Some(2222)),
                entry("web-2", Some("10.0.4.12"), Some("deploy"), Some(2222)),
                entry("mini", Some("mini.local"), Some("me"), None),
            ]
        );
    }

    #[test]
    fn patterns_and_match_blocks_are_skipped_and_the_first_value_wins() {
        let text = "Host *.internal !bastion db?\n  User x\nHost db\n  Port 5432\n  Port 22\n\
                    Match host db\n  User other\nHost db\n  User admin\nHost \"my box\"\n";
        assert_eq!(
            parse(text),
            [
                entry("db", None, Some("admin"), Some(5432)),
                entry("my box", None, None, None)
            ]
        );
    }

    #[test]
    fn includes_are_followed_with_globs_relative_to_ssh_and_loops_end() {
        let home = std::env::temp_dir().join(format!("terminal-sshconfig-{}", std::process::id()));
        let ssh = home.join(".ssh");
        std::fs::create_dir_all(ssh.join("config.d")).unwrap();
        std::fs::write(
            ssh.join("config"),
            "Include config.d/*\nInclude ~/.ssh/extra\nHost top\n  HostName top.example\n",
        )
        .unwrap();
        std::fs::write(ssh.join("config.d/b.conf"), "Host b\n  User bee\n").unwrap();
        std::fs::write(ssh.join("config.d/a.conf"), "Host a\n  Port 2200\n").unwrap();
        std::fs::write(ssh.join("config.d/.hidden"), "Host hidden\n").unwrap();
        std::fs::write(ssh.join("extra"), "Include ~/.ssh/config\nHost extra\n").unwrap();
        let located = load(&ssh.join("config"), &home);
        std::fs::remove_dir_all(&home).unwrap();
        let at: Vec<(String, usize)> = located
            .iter()
            .map(|(_, (f, n))| (f.strip_prefix(&ssh).unwrap().display().to_string(), *n))
            .collect();
        assert_eq!(
            at,
            [
                ("config.d/a.conf".into(), 1),
                ("config.d/b.conf".into(), 1),
                ("extra".into(), 2),
                ("config".into(), 3)
            ],
            "each host's file and line"
        );
        let hosts: Vec<Entry> = located.into_iter().map(|(e, _)| e).collect();
        let names: Vec<&str> = hosts.iter().map(|e| e.alias.as_str()).collect();
        assert_eq!(names, ["a", "b", "extra", "top"]);
        assert_eq!(hosts[0].port, Some(2200));
        assert_eq!(hosts[1].user.as_deref(), Some("bee"));
        assert_eq!(hosts[3].hostname.as_deref(), Some("top.example"));
    }

    #[test]
    fn a_missing_config_names_no_hosts() {
        assert!(load(Path::new("/nonexistent/ssh/config"), Path::new("/nonexistent")).is_empty());
    }

    #[test]
    fn written_entries_read_back() {
        let entries = [
            entry("web-1", Some("10.0.4.12"), Some("deploy"), Some(2222)),
            entry("nas", None, None, None),
        ];
        assert_eq!(parse(&write(&entries)), entries);
    }
}
