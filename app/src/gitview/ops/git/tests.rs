use std::collections::BTreeMap;
use std::path::PathBuf;

use super::diff::changed;
use super::*;

#[test]
fn status_reads_the_branch_and_each_list() {
    let out = "# branch.oid 4be1d59aa1\0# branch.head feat/git-view\0# branch.upstream origin/feat/git-view\0\
                   # branch.ab +2 -1\0\
                   1 M. N... 100644 100644 100644 aaa bbb app/src/main.rs\0\
                   1 MM N... 100644 100644 100644 aaa bbb app/src/panes.rs\0\
                   1 .D N... 100644 100644 000000 aaa bbb old.txt\0\
                   2 R. N... 100644 100644 100644 aaa bbb R100 app/src/new name.rs\0app/src/old.rs\0\
                   u UU N... 100644 100644 100644 100644 a b c conflict.rs\0\
                   ? notes/draft one.md\0! target/\0";
    let st = parse_status(out);
    assert_eq!(st.branch.as_deref(), Some("feat/git-view"));
    assert_eq!((st.oid.as_str(), st.ahead, st.behind), ("4be1d59", 2, 1));
    assert_eq!(st.upstream.as_deref(), Some("origin/feat/git-view"));
    let got: Vec<(Section, &str, char)> = st
        .files
        .iter()
        .map(|f| (f.section, f.path.as_str(), f.letter))
        .collect();
    assert_eq!(
        got,
        [
            (Section::Staged, "app/src/main.rs", 'M'),
            (Section::Staged, "app/src/new name.rs", 'R'),
            (Section::Staged, "app/src/panes.rs", 'M'),
            (Section::Unstaged, "app/src/panes.rs", 'M'),
            (Section::Unstaged, "conflict.rs", 'U'),
            (Section::Unstaged, "old.txt", 'D'),
            (Section::Untracked, "notes/draft one.md", '?'),
        ]
    );
    assert_eq!(st.files[1].orig.as_deref(), Some("app/src/old.rs"));
    assert_eq!(st.count(Section::Staged), 3);
}

#[test]
fn status_reads_a_detached_head_and_a_fresh_repository() {
    let st = parse_status("# branch.oid (initial)\0# branch.head (detached)\0");
    assert_eq!((st.branch, st.oid.as_str(), st.files.len()), (None, "", 0));
}

const DIFF: &str = "diff --git a/f.txt b/f.txt\nindex 1..2 100644\n--- a/f.txt\n+++ b/f.txt\n\
                        @@ -1,4 +1,4 @@ fn main\n one\n-let x = 1;\n+let y = 1;\n three\n four\n\
                        @@ -10,2 +10,3 @@\n ten\n+new\n eleven\n\\ No newline at end of file\n";

#[test]
fn a_diff_reads_hunks_numbers_and_changed_words() {
    let d = parse_diff(DIFF);
    assert_eq!((d.head.len(), d.hunks.len(), d.binary), (4, 2, false));
    let h = &d.hunks[0];
    assert_eq!((h.old_start, h.old_len, h.new_start, h.new_len), (1, 4, 1, 4));
    assert_eq!(h.header, "@@ -1,4 +1,4 @@ fn main");
    let kinds: Vec<Kind> = h.lines.iter().map(|l| l.kind).collect();
    assert_eq!(
        kinds,
        [Kind::Context, Kind::Removed, Kind::Added, Kind::Context, Kind::Context]
    );
    assert_eq!((h.lines[1].old, h.lines[1].new), (Some(2), None));
    assert_eq!((h.lines[2].old, h.lines[2].new), (None, Some(2)));
    assert_eq!((h.lines[3].old, h.lines[3].new), (Some(3), Some(3)));
    assert_eq!(h.lines[1].changed, Some((4, 5)), "x");
    assert_eq!(h.lines[2].changed, Some((4, 5)), "y");
    let tail = &d.hunks[1].lines;
    assert_eq!((tail[1].new, tail[3].kind), (Some(11), Kind::NoNewline));
    assert_eq!((d.added(), d.removed()), (2, 1));
}

#[test]
fn a_binary_diff_says_so() {
    let d = parse_diff("diff --git a/i.png b/i.png\nindex 1..2 100644\nBinary files a/i.png and b/i.png differ\n");
    assert!(d.binary && d.hunks.is_empty());
}

#[test]
fn a_long_diff_is_cut() {
    let mut s = String::from("--- a/x\n+++ b/x\n@@ -0,0 +1,30000 @@\n");
    for i in 0..30_000 {
        s.push_str(&format!("+{i}\n"));
    }
    let d = parse_diff(&s);
    assert!(d.truncated);
    assert_eq!(d.hunks[0].lines.len(), MAX_DIFF_LINES);
}

#[test]
fn words_change_in_the_middle_only() {
    assert_eq!(changed("abc", "abc"), (None, None));
    assert_eq!(changed("foo(a)", "foo(bb)"), (Some((4, 5)), Some((4, 6))));
    assert_eq!(changed("añb", "acb"), (Some((1, 3)), Some((1, 2))));
    assert_eq!(changed("x", "y"), (None, None), "nothing shared, nothing marked");
    assert_eq!(changed("ab", "abc"), (None, Some((2, 3))));
}

#[test]
fn a_partial_patch_keeps_what_the_other_side_has() {
    let d = parse_diff(DIFF);
    // Stage only the added line of the first hunk: the removed one stays as context.
    let fwd = patch(&d, 0, Some(&[2]), Way::Forward).unwrap();
    assert!(
        fwd.ends_with("@@ -1,4 +1,5 @@\n one\n let x = 1;\n+let y = 1;\n three\n four\n"),
        "{fwd}"
    );
    // Unstage only the removed line: the added one is in the index, so stays as context.
    let rev = patch(&d, 0, Some(&[1]), Way::Reverse).unwrap();
    assert!(
        rev.ends_with("@@ -1,5 +1,4 @@\n one\n-let x = 1;\n let y = 1;\n three\n four\n"),
        "{rev}"
    );
    assert_eq!(
        patch(&d, 0, Some(&[0]), Way::Forward),
        None,
        "context alone is no patch"
    );
    let whole = patch(&d, 1, None, Way::Forward).unwrap();
    assert!(
        whole.ends_with("+new\n eleven\n\\ No newline at end of file\n"),
        "{whole}"
    );
}

/// A repository in a fresh temporary folder, removed on drop.
struct Repo(PathBuf);

impl Repo {
    fn new(name: &str) -> Repo {
        let dir = std::env::temp_dir().join(format!("terminal-gitview-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let repo = Repo(dir);
        repo.git(&["init", "-q", "-b", "main"]);
        repo.git(&["config", "user.name", "test"]);
        repo.git(&["config", "user.email", "test@example.com"]);
        repo.git(&["config", "commit.gpgsign", "false"]);
        repo
    }

    fn git(&self, args: &[&str]) -> String {
        run(&self.0, args).unwrap_or_else(|e| panic!("git {args:?}: {e}"))
    }

    fn write(&self, name: &str, text: &str) {
        std::fs::write(self.0.join(name), text).unwrap();
    }

    fn file(&self, section: Section, path: &str) -> File {
        status(&self.0)
            .unwrap()
            .files
            .into_iter()
            .find(|f| f.section == section && f.path == path)
            .unwrap_or_else(|| panic!("{path} not in {section:?}"))
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn staging_and_unstaging_single_lines_round_trips_through_git_apply() {
    let repo = Repo::new("lines");
    repo.write("f.txt", "a\nb\nc\nd\ne\nf\ng\nh\n");
    repo.git(&["add", "f.txt"]);
    repo.git(&["commit", "-q", "-m", "init"]);
    repo.write("f.txt", "a\nB\nc\nd\ne\nf\ng\nh\ni\n");

    let d = diff(&repo.0, &repo.file(Section::Unstaged, "f.txt"));
    assert_eq!(d.hunks.len(), 1);
    let lines = &d.hunks[0].lines;
    let added_b = lines.iter().position(|l| l.text == "B").unwrap();
    let p = patch(&d, 0, Some(&[added_b]), Way::Forward).unwrap();
    perform(
        &repo.0,
        &Op::Apply {
            patch: p,
            cached: true,
            way: Way::Forward,
        },
    )
    .unwrap();
    assert_eq!(repo.git(&["show", ":f.txt"]), "a\nb\nB\nc\nd\ne\nf\ng\nh\n");

    // Stage the rest of the file, then take the added `i` back out of the index alone.
    let d = diff(&repo.0, &repo.file(Section::Unstaged, "f.txt"));
    for h in 0..d.hunks.len() {
        let p = patch(&d, h, None, Way::Forward).unwrap();
        perform(
            &repo.0,
            &Op::Apply {
                patch: p,
                cached: true,
                way: Way::Forward,
            },
        )
        .unwrap();
    }
    assert_eq!(repo.git(&["show", ":f.txt"]), "a\nB\nc\nd\ne\nf\ng\nh\ni\n");
    let staged = diff(&repo.0, &repo.file(Section::Staged, "f.txt"));
    let (h, i) = staged
        .hunks
        .iter()
        .enumerate()
        .find_map(|(h, hunk)| hunk.lines.iter().position(|l| l.text == "i").map(|i| (h, i)))
        .unwrap();
    let p = patch(&staged, h, Some(&[i]), Way::Reverse).unwrap();
    perform(
        &repo.0,
        &Op::Apply {
            patch: p,
            cached: true,
            way: Way::Reverse,
        },
    )
    .unwrap();
    assert_eq!(repo.git(&["show", ":f.txt"]), "a\nB\nc\nd\ne\nf\ng\nh\n");
    assert_eq!(
        std::fs::read_to_string(repo.0.join("f.txt")).unwrap(),
        "a\nB\nc\nd\ne\nf\ng\nh\ni\n"
    );

    // Discard the unstaged `i` from the work tree.
    let d = diff(&repo.0, &repo.file(Section::Unstaged, "f.txt"));
    let p = patch(&d, 0, None, Way::Reverse).unwrap();
    perform(
        &repo.0,
        &Op::Apply {
            patch: p,
            cached: false,
            way: Way::Reverse,
        },
    )
    .unwrap();
    assert_eq!(
        std::fs::read_to_string(repo.0.join("f.txt")).unwrap(),
        "a\nB\nc\nd\ne\nf\ng\nh\n"
    );
}

#[test]
fn a_line_of_an_untracked_file_stages_with_intent_to_add() {
    let repo = Repo::new("intent");
    repo.write("init.txt", "x\n");
    repo.git(&["add", "init.txt"]);
    repo.git(&["commit", "-q", "-m", "init"]);
    repo.write("new.txt", "one\ntwo\nthree\n");
    let d = diff(&repo.0, &repo.file(Section::Untracked, "new.txt"));
    let two = d.hunks[0].lines.iter().position(|l| l.text == "two").unwrap();
    let patch = patch(&d, 0, Some(&[two]), Way::Forward).unwrap();
    perform(
        &repo.0,
        &Op::StageNew {
            path: "new.txt".into(),
            patch,
        },
    )
    .unwrap();
    assert_eq!(repo.git(&["show", ":new.txt"]), "two\n");
    repo.file(Section::Staged, "new.txt");
    repo.file(Section::Unstaged, "new.txt");
    let bad = Op::StageNew {
        path: "other.txt".into(),
        patch: "not a patch".into(),
    };
    repo.write("other.txt", "a\n");
    assert!(perform(&repo.0, &bad).is_err());
    repo.file(Section::Untracked, "other.txt");
}

#[test]
fn files_stage_unstage_discard_and_commit() {
    let repo = Repo::new("files");
    repo.write("new.txt", "hello\n");
    let file = repo.file(Section::Untracked, "new.txt");
    let d = diff(&repo.0, &file);
    assert_eq!((d.added(), d.hunks[0].lines[0].text.as_str()), (1, "hello"));
    perform(&repo.0, &Op::Stage(vec!["new.txt".into()])).unwrap();
    repo.file(Section::Staged, "new.txt");
    perform(&repo.0, &Op::Unstage(vec!["new.txt".into()])).unwrap();
    repo.file(Section::Untracked, "new.txt");
    perform(&repo.0, &Op::Stage(vec!["new.txt".into()])).unwrap();
    perform(
        &repo.0,
        &Op::Commit {
            message: "feat: add new".into(),
            amend: false,
        },
    )
    .unwrap();
    assert_eq!(last_subject(&repo.0), "feat: add new");
    repo.write("new.txt", "changed\n");
    perform(
        &repo.0,
        &Op::Discard {
            path: "new.txt".into(),
            untracked: false,
        },
    )
    .unwrap();
    assert_eq!(std::fs::read_to_string(repo.0.join("new.txt")).unwrap(), "hello\n");
    repo.write("junk.txt", "x\n");
    perform(
        &repo.0,
        &Op::Discard {
            path: "junk.txt".into(),
            untracked: true,
        },
    )
    .unwrap();
    assert!(!repo.0.join("junk.txt").exists());
    let err = perform(
        &repo.0,
        &Op::Commit {
            message: "empty".into(),
            amend: false,
        },
    )
    .unwrap_err();
    assert!(!err.is_empty());
    perform(
        &repo.0,
        &Op::Commit {
            message: "feat: renamed".into(),
            amend: true,
        },
    )
    .unwrap();
    assert_eq!(last_subject(&repo.0), "feat: renamed");
    assert_eq!(dirs(&repo.0).map(|d| d.1), Some(None), "not a linked worktree");
}

#[test]
fn numstat_counts_each_file_and_a_rename_by_its_new_path() {
    let mut c = BTreeMap::new();
    parse_numstat(
        "3\t1\tsrc/a.rs\0-\t-\tlogo.png\x002\t0\t\0old.rs\0new.rs\0",
        Section::Staged,
        &mut c,
    );
    assert_eq!(c.get(&(Section::Staged, "src/a.rs".into())), Some(&(3, 1)));
    assert_eq!(c.get(&(Section::Staged, "new.rs".into())), Some(&(2, 0)));
    assert!(
        !c.contains_key(&(Section::Staged, "logo.png".into())),
        "binary has no count"
    );
}

#[test]
fn a_log_reads_each_commit() {
    let log =
        parse_log("a41c9e2\x1ffix: round\x1fdraugar\x1f1700000000\x1e\n7d02b1f\x1fchore\x1fmo\x1f1699990000\x1e\n");
    assert_eq!(log.len(), 2);
    assert_eq!((log[0].hash.as_str(), log[0].time), ("a41c9e2", 1_700_000_000));
    assert_eq!(log[1].subject, "chore");
}

#[test]
fn a_commit_splits_into_its_files() {
    let out = format!(
        "{DIFF}diff --git a/n.txt b/n.txt\nnew file mode 100644\n--- /dev/null\n+++ b/n.txt\n@@ -0,0 +1 @@\n+hi\n"
    );
    let files = split_files(&out);
    assert_eq!(files.len(), 2);
    assert_eq!((files[0].path.as_str(), files[0].letter), ("f.txt", 'M'));
    assert_eq!((files[1].path.as_str(), files[1].letter), ("n.txt", 'A'));
    assert_eq!(files[1].diff.added(), 1);
}

#[test]
fn status_records_are_told_apart() {
    assert_eq!(record("# branch.head main"), Record::Head("main"));
    assert_eq!(record("# branch.oid (initial)"), Record::Oid("(initial)"));
    assert_eq!(record("# branch.ab +3 -0"), Record::AheadBehind(Some(3), Some(0)));
    assert_eq!(record("# branch.ab +3"), Record::AheadBehind(Some(3), None));
    assert_eq!(record("# stash 2"), Record::Header);
    assert_eq!(record("? a b.txt"), Record::Untracked("? a b.txt"));
    assert_eq!(record("! target/"), Record::Ignored);
    assert_eq!(record(""), Record::Empty);
    let changed = "1 .M N... 1 1 1 a b f";
    assert_eq!(record(changed), Record::Changed(changed));
}
