//! The git state of each shell's work tree, and the work trees watched for changes.

use super::*;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Git {
    pub branch: String,
    /// Whether the work tree has uncommitted changes.
    pub dirty: bool,
    /// Tracked files with changes, staged or not.
    pub changed: u32,
    /// Files git does not track yet.
    pub untracked: u32,
    /// The work tree's top folder.
    pub root: PathBuf,
    /// The repository's name: its main work tree's folder, shared by its linked worktrees.
    pub repo: String,
    /// The linked worktree's name, when the folder is in one rather than the main work tree.
    pub worktree: Option<String>,
    /// Commits ahead of and behind the upstream branch; `None` without an upstream.
    pub ahead_behind: Option<(u32, u32)>,
    /// The branch's pull request, as `gh` last reported it.
    pub pr: Option<crate::pr::Pr>,
}

/// The work trees watched with FSEvents, and those with a change not read yet.
#[derive(Default)]
pub(super) struct Trees {
    /// `None` once the system refused a watcher: every work tree is then read on a timer.
    pub(super) watcher: Option<Option<notify::RecommendedWatcher>>,
    pub(super) watched: BTreeSet<PathBuf>,
    pub(super) changes: std::sync::Arc<std::sync::Mutex<Changes>>,
}

/// The work trees with a change in `.git`, and with a change to their files, since the last
/// sample; with the trees watched, to tell which one a path is in.
#[derive(Default)]
pub(super) struct Changes {
    pub(super) trees: Vec<PathBuf>,
    pub(super) git_dirs: BTreeSet<PathBuf>,
    pub(super) edited: BTreeSet<PathBuf>,
}

impl Changes {
    pub(super) fn note(&mut self, path: &Path) {
        // The deepest tree holding the path: a nested repository's own.
        let Some(root) = self
            .trees
            .iter()
            .filter(|t| path.starts_with(t))
            .max_by_key(|t| t.as_os_str().len())
        else {
            return;
        };
        let set = if path.strip_prefix(root).is_ok_and(|rest| rest.starts_with(".git")) {
            &mut self.git_dirs
        } else {
            &mut self.edited
        };
        if !set.contains(root) {
            set.insert(root.clone());
        }
    }
}

impl Trees {
    pub(super) fn changes(&self) -> std::sync::MutexGuard<'_, Changes> {
        self.changes.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub(super) fn watches(&self, root: &Path) -> bool {
        self.watched.contains(root)
    }

    /// The trees whose `.git` changed and those whose files changed, since the last take.
    pub(super) fn take(&self) -> (BTreeSet<PathBuf>, BTreeSet<PathBuf>) {
        let mut changes = self.changes();
        (
            std::mem::take(&mut changes.git_dirs),
            std::mem::take(&mut changes.edited),
        )
    }

    /// Puts back edits that weren't read yet.
    pub(super) fn touch(&self, roots: Vec<PathBuf>) {
        self.changes().edited.extend(roots);
    }

    /// Watches exactly these work trees from now on.
    pub(super) fn follow(&mut self, roots: BTreeSet<PathBuf>) {
        use notify::Watcher;
        if roots == self.watched {
            return;
        }
        let changes = self.changes.clone();
        let watcher = self.watcher.get_or_insert_with(|| {
            notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
                if let Ok(event) = event {
                    let mut changes = changes.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                    for path in &event.paths {
                        changes.note(path);
                    }
                }
            })
            .ok()
        });
        let Some(watcher) = watcher else { return };
        for gone in self.watched.difference(&roots) {
            let _ = watcher.unwatch(gone);
        }
        let mut watched = BTreeSet::new();
        for root in roots {
            if self.watched.contains(&root) || watcher.watch(&root, notify::RecursiveMode::Recursive).is_ok() {
                watched.insert(root);
            }
        }
        self.changes().trees = watched.iter().cloned().collect();
        self.watched = watched;
    }
}

/// The folder's git state, from `git status` and `git rev-parse`. Neither writes to the
/// repository (`--no-optional-locks` keeps `status` from refreshing the index), so reading it
/// does not count as a change to its watched work tree.
pub(super) fn git_state(cwd: &Path) -> Option<Git> {
    let dir = cwd.to_str()?;
    let status = run(
        "git",
        &["--no-optional-locks", "-C", dir, "status", "--porcelain=v2", "--branch"],
    )?;
    let dirs = run(
        "git",
        &[
            "-C",
            dir,
            "rev-parse",
            "--path-format=absolute",
            "--show-toplevel",
            "--git-dir",
            "--git-common-dir",
        ],
    )?;
    git(&status, &dirs)
}

/// `git status --porcelain=v2 --branch` output as the branch (or short commit when detached)
/// and what changed, with `git rev-parse --show-toplevel --git-dir --git-common-dir` output
/// (absolute paths) for where the work tree is and whether it is a linked worktree.
pub(super) fn git(status: &str, dirs: &str) -> Option<Git> {
    let mut head = None;
    let mut oid = None;
    let (mut changed, mut untracked) = (0, 0);
    let mut ahead_behind = None;
    for line in status.lines() {
        if let Some(h) = line.strip_prefix("# branch.head ") {
            head = Some(h.to_string());
        } else if let Some(o) = line.strip_prefix("# branch.oid ") {
            oid = Some(o.chars().take(7).collect::<String>());
        } else if let Some(ab) = line.strip_prefix("# branch.ab ") {
            ahead_behind = ahead_behind_of(ab);
        } else if line.starts_with("? ") {
            untracked += 1;
        } else if !line.starts_with('#') && !line.starts_with("! ") && !line.is_empty() {
            changed += 1;
        }
    }
    let branch = match head?.as_str() {
        "(detached)" => oid?,
        h => h.to_string(),
    };
    let mut dirs = dirs.lines().map(Path::new);
    let (root, git_dir, common) = (dirs.next()?, dirs.next()?, dirs.next()?);
    let name = |p: &Path| p.file_name().map(|n| n.to_string_lossy().into_owned());
    let linked = git_dir != common;
    let repo = if linked {
        common.parent().and_then(name)
    } else {
        name(root)
    }
    .unwrap_or_else(|| "/".into());
    Some(Git {
        branch,
        dirty: changed + untracked > 0,
        changed,
        untracked,
        root: root.to_path_buf(),
        repo,
        worktree: if linked { name(git_dir) } else { None },
        ahead_behind,
        pr: None,
    })
}

/// `+2 -1` from `# branch.ab` as (2, 1).
pub(super) fn ahead_behind_of(ab: &str) -> Option<(u32, u32)> {
    let mut parts = ab.split_whitespace();
    let ahead = parts.next()?.strip_prefix('+')?.parse().ok()?;
    let behind = parts.next()?.strip_prefix('-')?.parse().ok()?;
    Some((ahead, behind))
}
