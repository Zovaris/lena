//! Fixed views for the snapshot scenes and the tests: a branch ahead of and behind its
//! upstream with a pull request, files in every list with their counts, a diff with a changed
//! word, recent commits, the pull request lists, and each empty or missing state.

use std::path::PathBuf;

use super::gh::{Check, Detail, Gh, Item, Lists, Review, Run};
use super::git::{self, Section};
use super::worker::News;
use super::{Commit, Focus, Health, Layout, Mode, View};
use crate::pr::{Checks, Pr, State};

/// The clock the samples count ages from.
const NOW: i64 = 1_766_000_000;

/// The Changes view in its list layout, the cursor on the diff's first change.
pub fn sample() -> View {
    let mut status = git::parse_status(
        "# branch.oid 4be1d59aa1\0# branch.head feat/git-view\0# branch.upstream origin/feat/git-view\0\
         # branch.ab +1 -2\0\
         1 M. N... 100644 100644 100644 a b app/src/panes.rs\0\
         1 A. N... 000000 100644 100644 a b app/src/gitview/mod.rs\0\
         1 .M N... 100644 100644 100644 a b app/src/main.rs\0\
         1 .M N... 100644 100644 100644 a b DESIGN.md\0\
         1 .D N... 100644 100644 000000 a b scripts/old.sh\0\
         ? snapshots/git-view.png\0",
    );
    for (section, path, a, r) in [
        (Section::Staged, "app/src/panes.rs", 12, 3),
        (Section::Staged, "app/src/gitview/mod.rs", 118, 0),
        (Section::Unstaged, "app/src/main.rs", 5, 2),
        (Section::Unstaged, "DESIGN.md", 2, 1),
        (Section::Unstaged, "scripts/old.sh", 0, 4),
    ] {
        status.counts.insert((section, path.to_string()), (a, r));
    }
    let mut v = View::new();
    v.now = Some(NOW);
    v.gh = Gh::Ready;
    v.set_status(
        status,
        "feat(app): open tool panels at the repository root".into(),
        None,
    );
    for (path, diff) in [("DESIGN.md", DESIGN_DIFF), ("scripts/old.sh", OLD_DIFF)] {
        if let Some(f) = v.status.files.iter().find(|f| f.path == path).cloned() {
            v.take(News::Diff(f, git::parse_diff(diff)));
        }
    }
    v.pr = Some(Pr {
        number: 131,
        state: State::Open,
        checks: Checks::Pending,
    });
    v.own = Some(Box::new(detail()));
    v.set_log(log());
    v.sel = v
        .status
        .files
        .iter()
        .position(|f| f.path == "app/src/main.rs")
        .unwrap_or(0);
    let file = v.status.files[v.sel].clone();
    v.set_diff(file, git::parse_diff(SAMPLE_DIFF));
    v.rebuild_stream();
    v.focus = Focus::Diff;
    v
}

fn log() -> Vec<git::Commit> {
    let c = |hash: &str, subject: &str, ago: i64| git::Commit {
        hash: hash.into(),
        subject: subject.into(),
        author: "draugar".into(),
        time: NOW - ago,
    };
    vec![
        c("a41c9e2", "feat(app): open tool panels at the repository root", 720),
        c("7d02b1f", "chore(release): 0.9.0", 3 * 3600),
        c("c93e0aa", "feat(app): group tabs by repository", 86_400),
        c("51b7d40", "test(app): cover the status bar parts", 2 * 86_400),
        c("0e6f2c1", "fix(vt): keep the cursor on wide characters", 3 * 86_400),
    ]
}

fn detail() -> Detail {
    let check = |name: &str, run, secs| Check {
        name: name.into(),
        run,
        secs: Some(secs),
    };
    Detail {
        number: 131,
        title: "Open tool panels at the repository root".into(),
        state: Some(State::Open),
        head: "feat/git-view".into(),
        base: "main".into(),
        author: "draugar".into(),
        created: NOW - 2 * 3600,
        url: "https://example.com/pull/131".into(),
        checks: vec![
            check("build", Run::Passed, 72),
            check("clippy", Run::Passed, 18),
            check("fmt", Run::Passed, 41),
            check("test", Run::Passed, 160),
            check("snapshots", Run::Running, 185),
        ],
        reviews: vec![Review {
            author: "mlopez".into(),
            verdict: "Approved".into(),
            at: NOW - 40 * 60,
        }],
        added: 138,
        removed: 9,
        files: 4,
        commits: 3,
        body: "Tool panels opened at the focused pane's folder, which is often deep inside the \
               repository. They now open at its root, so lazygit and the diff see every change."
            .into(),
    }
}

fn lists() -> Lists {
    let item = |number, title: &str, branch: &str, ago: i64, checks| Item {
        number,
        title: title.into(),
        branch: branch.into(),
        updated: NOW - ago,
        checks,
        state: State::Open,
    };
    Lists {
        this: vec![item(
            131,
            "Open tool panels at the repository root",
            "feat/git-view",
            2 * 3600,
            Checks::Pending,
        )],
        yours: vec![
            item(128, "Group tabs by repository", "feat/groups", 86_400, Checks::Passing),
            item(
                124,
                "Keep the cursor on wide characters",
                "fix/wide-cursor",
                3 * 86_400,
                Checks::Failing,
            ),
        ],
        review: vec![item(
            127,
            "Bump rune to the latest revision",
            "deps/rune",
            5 * 3600,
            Checks::Passing,
        )],
    }
}

/// The view a scene shows: `git-a` (the list, three lines picked), `git-a-split` (side by
/// side), `git-b` (the stream, writing a message), `git-prs`, `git-clean`, `git-norepo`,
/// `git-nogit` or `git-nogh`; `git-long`, `git-long-split` and `git-long-stream` show a diff with
/// lines longer than any pane.
pub fn scene(name: &str) -> View {
    let mut v = sample();
    match name {
        "git-a-split" => v.split = true,
        "git-long" | "git-long-split" | "git-long-stream" => {
            let file = v.status.files[v.sel].clone();
            v.set_diff(file, git::parse_diff(LONG_DIFF));
            v.cursor = 2;
            v.split = name == "git-long-split";
            if name == "git-long-stream" {
                v.layout = Layout::Stream;
            }
            v.rebuild_stream();
            let line = |r: &super::stream::SRow| matches!(r, super::stream::SRow::Line(..));
            v.s_cursor = v.stream.iter().position(line).map_or(0, |at| at + 1);
        }
        "git-b" => {
            v.layout = Layout::Stream;
            v.rebuild_stream();
            if let Some(at) = v.stream.iter().position(|r| matches!(r, super::stream::SRow::Line(..))) {
                v.s_anchor = Some(at + 1);
                v.s_cursor = at + 2;
            }
            v.commit = Some(Commit::default());
            v.type_text("docs: say where the git view keeps its header");
        }
        "git-prs" => {
            v.mode = Mode::Prs;
            v.set_prs(lists());
            v.detail = Some(Box::new(detail()));
        }
        "git-clean" => {
            let mut status = v.status.clone();
            status.files.clear();
            status.counts.clear();
            let last = v.last.clone();
            v.set_status(status, last, None);
            v.shown = Some(("a41c9e2".into(), git::split_files(SAMPLE_DIFF)));
        }
        "git-norepo" | "git-nogit" => {
            v.health = if name == "git-norepo" {
                Health::NotRepo
            } else {
                Health::NoGit
            };
            v.loaded = false;
            v.root = Some(
                crate::tab::home()
                    .unwrap_or_else(|| PathBuf::from("/Users/me"))
                    .join("Downloads"),
            );
        }
        "git-loading" => {
            v.health = Health::Loading;
            v.loaded = false;
        }
        "git-nogh" => {
            v.mode = Mode::Prs;
            v.gh = Gh::Missing;
            v.pr = None;
        }
        _ => {
            // Three lines of the first hunk picked, as Space would stage them.
            v.anchor = Some(v.cursor.saturating_sub(1));
            v.cursor += 1;
        }
    }
    v
}

/// A diff of `lines` lines for the benchmark: changed pairs between context lines, `long` ones
/// a few hundred characters each.
#[cfg(feature = "tooling")]
pub fn long_diff(lines: usize, long: bool) -> String {
    let tail = if long {
        ", with a reason that goes on for a while and a path/to/some/deeply/nested/module.rs".repeat(3)
    } else {
        String::new()
    };
    let pairs = lines / 4;
    let mut out = format!(
        "diff --git a/app/src/main.rs b/app/src/main.rs\n@@ -1,{0} +1,{0} @@\n",
        pairs * 3
    );
    for n in 0..pairs {
        out += &format!(
            " let value_{n} = {n}{tail};\n-let old_{n} = {n}{tail};\n+let new_{n} = {n}{tail};\n     call(value_{n});\n"
        );
    }
    out
}

const DESIGN_DIFF: &str = "diff --git a/DESIGN.md b/DESIGN.md
index 1111111..2222222 100644
--- a/DESIGN.md
+++ b/DESIGN.md
@@ -58,7 +58,8 @@ ## Layout (D2)
 - **Status bar** (toggled with a setting): on the left the SSH host or the folder,
-- **Git view**: a native pane with a header row.
+- **Git view**: a native pane; its header lives in the caption.
+- Two layouts, a list beside the diff or one stream, toggled with L.
 - **Git panels**: lazygit, the diff review and the pull requests.
";

const OLD_DIFF: &str = "diff --git a/scripts/old.sh b/scripts/old.sh
deleted file mode 100644
index 3333333..0000000
--- a/scripts/old.sh
+++ /dev/null
@@ -1,4 +0,0 @@
-#!/bin/sh
-# Superseded by cargo xtask.
-set -e
-cargo build --release
";

const LONG_DIFF: &str = "diff --git a/app/src/main.rs b/app/src/main.rs
index 3e7262e..4be1d59 100644
--- a/app/src/main.rs
+++ b/app/src/main.rs
@@ -40,8 +40,9 @@ impl Report {
     /// Says what a run did.
-    pub fn finish(&self, name: &str, passed: usize, failed: usize, took: Duration) -> Result<Summary, ReportError> {
+    pub fn finish(&self, name: &str, passed: usize, failed: usize, elapsed: Duration, retries: Option<usize>) -> Result<Summary, ReportError> {
         let url = \"https://example.com/reports/2026/12/a-very-long-path-without-any-spaces/that-has-to-break/somewhere/in-the-middle/index.html?run=4be1d59&view=summary\";
-        let short = took.as_secs();
+        let short = elapsed.as_secs();
 \t\tself.write(name, \"mixed 漢字とかな、そして絵文字 🚀🎉✅ in one line that is long enough to need a second row, and a third in a narrow pane\")?;
-        let data = r#\"{\"id\":1,\"kind\":\"run\"}\"#;
+        let data = r#\"{\"id\":1,\"kind\":\"run\",\"steps\":[{\"name\":\"build\",\"ok\":true,\"seconds\":72},{\"name\":\"clippy\",\"ok\":true,\"seconds\":18},{\"name\":\"fmt\",\"ok\":true,\"seconds\":4},{\"name\":\"test\",\"ok\":true,\"seconds\":160},{\"name\":\"snapshots\",\"ok\":false,\"seconds\":185}],\"branch\":\"feat/git-view\",\"author\":\"draugar\",\"message\":\"open tool panels at the repository root\",\"files\":[\"app/src/main.rs\",\"app/src/panes.rs\",\"app/src/tab.rs\"],\"end\":true}\"#;
+        self.retries.set(retries);
         self.done(short, data)
     }
";

const SAMPLE_DIFF: &str = "diff --git a/app/src/main.rs b/app/src/main.rs
index 3e7262e..4be1d59 100644
--- a/app/src/main.rs
+++ b/app/src/main.rs
@@ -598,12 +598,14 @@ impl State {
     /// Opens `tool` in a pane split off the active tab's focused pane in `split`'s direction, or
     /// closes it when the tab already shows it.
     pub fn open_tool(&mut self, tool: Tool, split: Split) {
-        self.tabs[self.active].open_tool(tool, split, self.wake.as_ref());
+        let tab = &mut self.tabs[self.active];
+        tab.open_tool(tool, split, self.wake.as_ref());
         self.watch();
     }

     /// Runs `action`; the outcome says what is left for the window to do.
     pub fn run(&mut self, action: Action) -> Outcome {
-        let n = self.tabs.len();
+        let count = self.tabs.len();
         let tab = &mut self.tabs[self.active];
         match action {
@@ -1204,7 +1206,8 @@ fn grid_origin(sidebar: bool, rect: Rect) -> (f32, f32) {
 /// A pane at `rect` in the body: its grid inside the padding, dimmed with `dim` over it while
 /// another pane has focus. A press focuses it.
 fn pane_view(pane: &Pane, rect: Rect, dim: Option<Rgb>) -> El {
+    if let Some(git) = &pane.git {
+        return gitview::view(git, pane.id, rect, dim);
+    }
     let id = pane.id;
     let (w, h) = (f32::from(pane.cols) * cell_w(), pane.rows.len() as f32 * cell_h());
";
