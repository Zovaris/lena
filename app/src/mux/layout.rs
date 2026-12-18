//! The window's tabs and splits, saved when the app quits with its shells detached and read
//! back at launch to attach to them again.
//!
//! The file is plain text, one record per line:
//!
//! ```text
//! terminal-layout 1
//! active 0
//! tab -                      (or `tab <drawer>,<focused before it>`)
//! layout 1 2 0 - R 0.5 L0 L1 (see `Layout::encode`)
//! pane 0 7 shell /Users/me/Codes -
//! pane 1 8 tool:lazygit /Users/me/Codes /bin/zsh -lc ...
//! ```
//!
//! Tab groups, when there are any, follow `active` in order as `group <collapsed> <name>
//! <origin>`, and a tab's `layout` line is followed by `member <position>` of its group.
//!
//! Words are percent-escaped, so folders and commands with spaces survive.

use std::path::{Path, PathBuf};

use crate::groups::{Groups, Origin, SavedGroup};
use crate::panes::{Layout, Pane, PaneId, PaneKind, Tool};
use crate::tab::Tab;

const HEADER: &str = "terminal-layout 1";

#[derive(Debug, Clone, PartialEq)]
pub struct SavedPane {
    pub id: PaneId,
    pub session: Option<u64>,
    pub kind: PaneKind,
    pub cwd: Option<PathBuf>,
    pub argv: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SavedTab {
    pub layout: Layout,
    pub drawer: Option<(PaneId, PaneId)>,
    pub panes: Vec<SavedPane>,
    /// The tab's group, as a position in [`Saved::groups`].
    pub group: Option<usize>,
}

/// A window's tabs, the active one, and each pane's session.
#[derive(Debug, Clone, PartialEq)]
pub struct Saved {
    pub active: usize,
    pub tabs: Vec<SavedTab>,
    /// The tab groups, in order.
    pub groups: Vec<SavedGroup>,
}

/// `s` with every byte outside a safe set as `%xx`, and `-` for the empty string, so it is one
/// word.
fn esc(s: &str) -> String {
    if s.is_empty() {
        return "%".into();
    }
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"._/~:+,@=".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02x}"));
        }
    }
    out
}

fn unesc(s: &str) -> Option<String> {
    if s == "%" {
        return Some(String::new());
    }
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = std::str::from_utf8(bytes.get(i + 1..i + 3)?).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn opt(word: &str) -> Option<&str> {
    (word != "-").then_some(word)
}

impl Saved {
    /// What `tabs` show now.
    pub fn of(tabs: &[Tab], active: usize) -> Self {
        Saved {
            active,
            tabs: tabs
                .iter()
                .map(|tab| SavedTab {
                    layout: tab.layout.clone(),
                    drawer: tab.drawer(),
                    panes: tab
                        .panes
                        .iter()
                        .map(|p| SavedPane {
                            id: p.id,
                            session: p.term.as_ref().and_then(|t| t.session).or(p.session),
                            kind: p.kind,
                            cwd: p.cwd().map(Path::to_path_buf),
                            argv: p.argv.clone(),
                        })
                        .collect(),
                    group: None,
                })
                .collect(),
            groups: Vec::new(),
        }
    }

    /// The layout with `groups` and which of them each of `tabs` is in.
    pub fn with_groups(mut self, groups: &Groups, tabs: &[Tab]) -> Self {
        let (saved, members) = groups.saved(tabs);
        self.groups = saved;
        for (tab, member) in self.tabs.iter_mut().zip(members) {
            tab.group = member;
        }
        self
    }

    /// Each tab's group, as a position in [`Self::groups`].
    pub fn members(&self) -> Vec<Option<usize>> {
        self.tabs.iter().map(|t| t.group).collect()
    }

    pub fn encode(&self) -> String {
        let mut out = format!("{HEADER}\nactive {}\n", self.active);
        for g in &self.groups {
            let origin = g.origin.as_ref().map_or("-".into(), |o| esc(&o.encode()));
            out.push_str(&format!("group {} {} {origin}\n", u8::from(g.collapsed), esc(&g.name)));
        }
        for tab in &self.tabs {
            match tab.drawer {
                Some((a, b)) => out.push_str(&format!("tab {a},{b}\n")),
                None => out.push_str("tab -\n"),
            }
            out.push_str(&format!("layout {}\n", tab.layout.encode()));
            if let Some(g) = tab.group {
                out.push_str(&format!("member {g}\n"));
            }
            for p in &tab.panes {
                let kind = match p.kind {
                    PaneKind::Shell => "shell".to_string(),
                    PaneKind::Tool(t) => format!("tool:{}", esc(t.name())),
                };
                let cwd = p.cwd.as_ref().map_or("-".into(), |c| esc(&c.to_string_lossy()));
                let session = p.session.map_or("-".into(), |s| s.to_string());
                let mut line = format!("pane {} {session} {kind} {cwd}", p.id);
                if p.argv.is_empty() {
                    line.push_str(" -");
                }
                for a in &p.argv {
                    line.push(' ');
                    line.push_str(&esc(a));
                }
                out.push_str(&line);
                out.push('\n');
            }
        }
        out
    }

    /// A layout [`Self::encode`] wrote; `None` when the text is not one, or a tab's panes do not
    /// match its tree.
    pub fn decode(text: &str) -> Option<Saved> {
        let mut lines = text.lines();
        if lines.next()? != HEADER {
            return None;
        }
        let active = lines.next()?.strip_prefix("active ")?.parse().ok()?;
        let mut tabs: Vec<SavedTab> = Vec::new();
        let mut groups: Vec<SavedGroup> = Vec::new();
        let mut pending: Option<Option<(PaneId, PaneId)>> = None;
        for line in lines {
            let (word, rest) = line.split_once(' ')?;
            match word {
                "tab" => {
                    pending = Some(match rest {
                        "-" => None,
                        pair => {
                            let (a, b) = pair.split_once(',')?;
                            Some((a.parse().ok()?, b.parse().ok()?))
                        }
                    });
                }
                "layout" => tabs.push(SavedTab {
                    layout: Layout::decode(rest)?,
                    drawer: pending.take()?,
                    panes: Vec::new(),
                    group: None,
                }),
                "group" => {
                    let mut w = rest.split(' ');
                    let collapsed = w.next()? == "1";
                    let name = unesc(w.next()?)?;
                    let origin = match opt(w.next()?) {
                        Some(o) => Some(Origin::decode(&unesc(o)?)?),
                        None => None,
                    };
                    groups.push(SavedGroup {
                        name,
                        origin,
                        collapsed,
                    });
                }
                "member" => tabs.last_mut()?.group = Some(rest.parse().ok()?),
                "pane" => {
                    let mut w = rest.split(' ');
                    let id = w.next()?.parse().ok()?;
                    let session = match opt(w.next()?) {
                        Some(s) => Some(s.parse().ok()?),
                        None => None,
                    };
                    let kind = match w.next()? {
                        "shell" => PaneKind::Shell,
                        k => PaneKind::Tool(Tool::from_name(&unesc(k.strip_prefix("tool:")?)?)?),
                    };
                    let cwd = match opt(w.next()?) {
                        Some(c) => Some(PathBuf::from(unesc(c)?)),
                        None => None,
                    };
                    let argv = w.filter(|a| *a != "-").map(unesc).collect::<Option<Vec<_>>>()?;
                    tabs.last_mut()?.panes.push(SavedPane {
                        id,
                        session,
                        kind,
                        cwd,
                        argv,
                    });
                }
                _ => return None,
            }
        }
        for tab in &tabs {
            let mut ids: Vec<PaneId> = tab.panes.iter().map(|p| p.id).collect();
            let mut tree = tab.layout.all();
            ids.sort_unstable();
            tree.sort_unstable();
            if ids != tree {
                return None;
            }
        }
        (!tabs.is_empty() && active < tabs.len()).then_some(Saved { active, tabs, groups })
    }

    /// The tabs, their panes not started yet: each attaches to its session when it starts.
    pub fn into_tabs(self, size: (u16, u16), scrollback: usize) -> Vec<Tab> {
        self.tabs
            .into_iter()
            .map(|t| {
                let panes = t
                    .panes
                    .into_iter()
                    .map(|p| {
                        let mut pane = Pane::new(p.id, p.kind, p.argv, p.cwd, size);
                        pane.session = p.session;
                        pane.scrollback = scrollback;
                        pane
                    })
                    .collect();
                Tab::restored(panes, t.layout, t.drawer)
            })
            .collect()
    }
}

/// Where the layout is saved: `~/Library/Application Support/lena/layout`.
pub fn path() -> Option<PathBuf> {
    Some(crate::paths::home()?.join("Library/Application Support/lena/layout"))
}

/// Where the layout was saved before the app was renamed to Lena; read when there is none at
/// [`path`].
pub fn legacy_path() -> Option<PathBuf> {
    Some(crate::paths::home()?.join("Library/Application Support/terminal/layout"))
}

/// Writes `saved` to `path`, through a temporary file so a crash cannot leave half of it.
pub fn save(path: &Path, saved: &Saved) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, saved.encode())?;
    std::fs::rename(tmp, path)
}

/// The layout saved at `path`, removing the file so it is restored once.
pub fn take(path: &Path) -> Option<Saved> {
    let text = std::fs::read_to_string(path).ok()?;
    let _ = std::fs::remove_file(path);
    Saved::decode(&text)
}

#[cfg(test)]
mod tests;
