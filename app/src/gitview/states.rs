//! The git view's empty and missing states, and the keys each view offers. A missing state
//! always has the same four parts: what is missing, the command that fixes it (with Copy), a
//! primary button that runs it in a new pane, and "Check again" on `r`. Nothing here assumes
//! a tool is installed: `git`, `gh` and Homebrew are each looked for, never taken for granted.

use rune::{El, Icon, Key, el, row, text};

use super::gh::Gh;
use super::look::{glyph, label, small_code, strong};
use super::view::{column_top, commit_row, with, with_tx};
use super::{Health, Layout, Mode, View, glyphs, stream};
use crate::State;
use crate::chrome::controls::{button, command};
use crate::chrome::{icons, ui};
use crate::panes::PaneId;
use crate::tab::tilde;
use crate::theme::{color, p};

const XCODE: &str = "xcode-select --install";
const BREW_GIT: &str = "brew install git";
const GIT_INIT: &str = "git init";
const BREW_GH: &str = "brew install gh";
const GH_LOGIN: &str = "gh auth login";
/// Asks for a repository's address in the new pane, then clones it there.
const CLONE: &str =
    "printf 'Repository to clone (URL or owner/name): '; read -r url && [ -n \"$url\" ] && git clone \"$url\"";

/// A page that takes the whole view: git missing, not a repository, or still looking.
pub fn page(v: &View, id: PaneId, w: f32, h: f32) -> Option<El> {
    let at = v.root.as_deref().map(tilde).unwrap_or_else(|| "This folder".into());
    let body = match v.health {
        Health::Ready => return None,
        Health::Loading => rune::col().child(label("Reading the repository…", 12.0, p().faint)),
        Health::NoGit => missing(
            id,
            &glyphs::TRIANGLE_ALERT,
            "git is not installed",
            "This view runs the git program on your Mac, and none was found on PATH. Apple ships it \
             with the Command Line Tools.",
            &[
                (XCODE, Some("Apple Command Line Tools, about 1 GB")),
                (
                    BREW_GIT,
                    Some(if v.brew {
                        "With Homebrew, if you use it"
                    } else {
                        "Needs Homebrew (brew.sh), which is not installed"
                    }),
                ),
            ],
            ("Run the first command in a new pane", XCODE),
            vec![check_again(id)],
            "After it installs, press Check again; the view looks for git once more.",
        ),
        Health::NotRepo => missing(
            id,
            &icons::FOLDER,
            "This folder is not a git repository",
            &format!(
                "{at} has no repository in it or above it. Start one here, or open the view from a pane inside a repository."
            ),
            &[(GIT_INIT, None)],
            ("Run git init here", GIT_INIT),
            vec![
                button("git-clone", "Clone a repository")
                    .keycap("c")
                    .build()
                    .on_press(move |s: &mut State, tx: &mut rune::Tx| with_tx(s, tx, id, |v| v.run_in_pane(CLONE))),
                check_again(id),
            ],
            "The view starts showing the repository as soon as one is here.",
        ),
    };
    Some(centered(id, body, w, h))
}

/// `body` in a column 460 wide, centered across the view and a little down from its top.
fn centered(id: PaneId, body: El, w: f32, h: f32) -> El {
    let cw = 460.0f32.min(w - 32.0).max(0.0);
    rune::col()
        .key(format!("git-body-{id}"))
        .w(w)
        .h(h)
        .pt((h * 0.1).clamp(24.0, 100.0))
        .items_center()
        .child(body.w(cw))
}

fn check_again(id: PaneId) -> El {
    button("git-check-again", "Check again")
        .keycap("r")
        .build()
        .on_press(move |s: &mut State| with(s, id, View::recheck))
}

/// A missing-tool state: an icon, the title, why, each command with Copy and a note, the
/// primary button that runs `run` in a new pane, the other buttons, and a closing note.
#[allow(clippy::too_many_arguments)]
fn missing(
    id: PaneId,
    g: &'static Icon,
    title: &str,
    why: &str,
    commands: &[(&'static str, Option<&str>)],
    primary: (&str, &'static str),
    others: Vec<El>,
    foot: &str,
) -> El {
    let pal = p();
    let mut col = rune::col()
        .key("git-missing")
        .gap(8.0)
        .child(glyph(g, 20.0, pal.dim))
        .child(strong(title, 15.0, pal.fg).pt(6.0))
        .child(
            text(why.to_string())
                .font(ui(12.5, 400.0))
                .color(color(pal.dim))
                .max_w(460.0)
                .pb(6.0),
        );
    for (i, (cmd, note)) in commands.iter().enumerate() {
        let cmd: &'static str = cmd;
        let copy = button(format!("git-copy-{i}"), "Copy")
            .icon(&glyphs::COPY)
            .build()
            .on_press(move |s: &mut State, tx: &mut rune::Tx| with_tx(s, tx, id, |v| v.copy = Some(cmd.into())));
        col = col.child(command(format!("git-command-{i}"), cmd, copy));
        if let Some(note) = note {
            col = col.child(label(*note, 11.5, pal.faint).pl(2.0).pb(4.0));
        }
    }
    let (title, run) = primary;
    let run_button = button("git-run", title)
        .primary()
        .keycap("↩")
        .build()
        .on_press(move |s: &mut State, tx: &mut rune::Tx| with_tx(s, tx, id, |v| v.run_in_pane(run)));
    col.child(
        row()
            .key("git-actions")
            .pt(4.0)
            .gap(8.0)
            .center_y()
            .child(run_button)
            .children(others),
    )
    .child(
        text(foot.to_string())
            .font(ui(11.5, 400.0))
            .color(color(pal.faint))
            .max_w(460.0)
            .pt(10.0),
    )
}

/// The pull requests view while `gh` is missing or signed out.
pub fn no_gh(v: &View, id: PaneId, w: f32, h: f32) -> El {
    let body = if v.gh == Gh::SignedOut {
        missing(
            id,
            &icons::GIT_PULL_REQUEST,
            "Sign in to the GitHub CLI",
            "This list is read through gh, which is installed but not signed in. Changes, history, \
             commit, pull and push work without it.",
            &[(GH_LOGIN, None)],
            ("Run gh auth login in a new pane", GH_LOGIN),
            vec![check_again(id)],
            "Until then the pull request part of the caption and of the status bar stays hidden.",
        )
    } else {
        missing(
            id,
            &icons::GIT_PULL_REQUEST,
            "Pull requests need the GitHub CLI",
            "This list is read through gh, which is not installed. Changes, history, commit, pull and \
             push work without it.",
            &[
                (
                    BREW_GH,
                    Some(if v.brew {
                        "Then sign in once:"
                    } else {
                        "Needs Homebrew (brew.sh), which is not installed. Then sign in once:"
                    }),
                ),
                (GH_LOGIN, None),
            ],
            ("Run both in a new pane", "brew install gh && gh auth login"),
            vec![check_again(id)],
            "Until then the pull request part of the caption and of the status bar stays hidden.",
        )
    };
    centered(id, body, w, h)
}

/// The column beside a clean tree: nothing to commit, where the branch stands, Pull and Push,
/// and the recent commits.
pub fn clean(v: &View, id: PaneId, w: f32, h: f32) -> El {
    let pal = p();
    let st = &v.status;
    let branch = st.branch.clone().unwrap_or_else(|| "this commit".into());
    let remote = st
        .upstream
        .as_deref()
        .and_then(|u| u.split('/').next())
        .unwrap_or("its upstream");
    let commits = |n: u32| {
        if n == 1 {
            "1 commit".to_string()
        } else {
            format!("{n} commits")
        }
    };
    let standing = match (st.upstream.is_some(), st.ahead, st.behind) {
        (false, ..) => "It has no upstream yet; Push publishes it.".to_string(),
        (true, 0, 0) => format!("Your branch is up to date with {remote}."),
        (true, a, 0) => format!("Your branch is {} ahead of {remote}.", commits(a)),
        (true, 0, b) => format!("Your branch is {} behind {remote}.", commits(b)),
        (true, a, b) => format!("Your branch is {} ahead of {remote} and {b} behind.", commits(a)),
    };
    let now = v.now();
    let mut list = rune::col().key("git-recent").gap(2.0);
    for (i, c) in v.log.iter().enumerate().take(8) {
        list = list.child(commit_row(c, i, i == 0, now, w - 8.0).on_press(move |s: &mut State| {
            with(s, id, |v| {
                v.set_mode(Mode::History);
                v.select_commit(i);
            })
        }));
    }
    let (pull, push) = (
        button(
            "git-pull",
            if st.behind > 0 {
                format!("Pull {}", st.behind)
            } else {
                "Pull".into()
            },
        )
        .icon(&icons::ARROW_DOWN)
        .keycap("p")
        .disabled(v.busy.is_some())
        .build()
        .on_press(move |s: &mut State| with(s, id, View::pull)),
        button(
            "git-push",
            if st.ahead > 0 {
                format!("Push {}", st.ahead)
            } else {
                "Push".into()
            },
        )
        .icon(&icons::ARROW_UP)
        .keycap("P")
        .disabled(v.busy.is_some())
        .build()
        .on_press(move |s: &mut State| with(s, id, View::push)),
    );
    rune::col()
        .key("git-clean")
        .w(w)
        .h(h)
        .clip_rounded(0.0)
        .children(column_top(v, id, w))
        .child(
            rune::col()
                .px(10.0)
                .pt(12.0)
                .gap(6.0)
                .child(glyph(&icons::CIRCLE_CHECK, 18.0, pal.dim))
                .child(strong("Nothing to commit", 13.0, pal.fg).pt(8.0))
                .child(
                    text(format!("The working tree matches {branch}. {standing}"))
                        .font(ui(12.0, 400.0))
                        .color(color(pal.dim)),
                )
                .child(row().pt(8.0).gap(8.0).child(pull).child(push))
                .child(strong("Recent commits", 12.0, pal.fg).pt(22.0).pb(4.0)),
        )
        .child(list.px(4.0))
}

/// The commit beside a clean tree or selected in History: its hash and subject, who and
/// when, then its files.
pub fn last_commit(v: &View, id: PaneId, w: f32, h: f32) -> El {
    let pal = p();
    let at = if v.mode == Mode::History { v.log_sel } else { 0 };
    let Some(c) = v.log.get(at) else {
        return rune::col()
            .w(w)
            .h(h)
            .child(label("No commits yet", 12.0, pal.faint).px(12.0).pt(12.0));
    };
    let files = v
        .shown
        .as_ref()
        .filter(|(hash, _)| *hash == c.hash)
        .map(|(_, f)| f.as_slice());
    let n = files.map_or(0, <[_]>::len);
    let meta = format!(
        "{} · {} ago{}",
        c.author,
        super::gh::age(v.now() - c.time),
        match n {
            0 => String::new(),
            1 => " · 1 file".into(),
            n => format!(" · {n} files"),
        }
    );
    let head = row()
        .key("git-commit-head")
        .w(w)
        .h(36.0)
        .px(12.0)
        .gap(8.0)
        .center_y()
        .border_sides([0.0, 0.0, 1.0, 0.0], color(pal.line))
        .child(small_code(c.hash.clone(), pal.faint))
        .child(small_code("·", pal.faint))
        .child(
            text(c.subject.clone())
                .font(crate::chrome::mono(12.5, 500.0))
                .color(color(pal.fg))
                .max_lines(1)
                .shrink(),
        )
        .child(el().grow(1.0))
        .child(label(meta, 11.5, pal.faint));
    let body_h = (h - 36.0).max(0.0);
    rune::col()
        .key("git-commit-panel")
        .w(w)
        .h(h)
        .child(head)
        .child(match files {
            Some(files) => stream::commit_files(v, id, files, w, body_h),
            None => label("Loading…", 12.0, pal.faint).px(12.0).pt(10.0),
        })
}

/// The keys the key row shows for what is on screen.
pub fn keys(v: &View) -> Vec<(&'static str, &'static str)> {
    if v.commit.is_some() {
        return vec![("⌘↵", "commit"), ("⇧↵", "new line"), ("⇥", "amend"), ("esc", "leave")];
    }
    match v.health {
        Health::NoGit => return vec![("↩", "install"), ("r", "check again")],
        Health::NotRepo => return vec![("↩", "run git init"), ("c", "clone"), ("r", "check again")],
        Health::Loading => return Vec::new(),
        Health::Ready => {}
    }
    match v.mode {
        Mode::Prs if matches!(v.gh, Gh::Missing | Gh::SignedOut) => {
            vec![
                ("↩", "install"),
                ("r", "check again"),
                ("1", "changes"),
                ("2", "history"),
            ]
        }
        Mode::Prs => vec![
            ("j k", "move"),
            ("↩", "show diff"),
            ("c", "check out"),
            ("o", "open in browser"),
            ("r", "refresh"),
        ],
        Mode::History => vec![("j k", "move"), ("1", "changes"), ("3", "pull requests")],
        Mode::Changes if v.loaded && v.status.files.is_empty() => {
            vec![("p", "pull"), ("P", "push"), ("2", "history"), ("3", "pull requests")]
        }
        Mode::Changes if v.layout == Layout::Stream => {
            vec![
                ("space", "stage"),
                ("v", "select lines"),
                ("↩", "fold"),
                ("c", "commit"),
            ]
        }
        Mode::Changes => vec![
            ("j k", "move"),
            ("space", "stage"),
            ("v", "select lines"),
            ("x", "discard"),
            ("s", if v.split { "unified" } else { "side by side" }),
            ("c", "commit"),
        ],
    }
}

/// Keys of the missing and empty states; `None` when the view's own keys apply.
pub fn on_key(v: &mut View, key: &Key, ch: &str) -> Option<bool> {
    let enter = matches!(key, Key::Enter);
    match v.health {
        Health::NoGit => {
            match (enter, ch) {
                (true, _) => v.run_in_pane(XCODE),
                (_, "r") => v.recheck(),
                _ => return Some(false),
            }
            return Some(true);
        }
        Health::NotRepo => {
            match (enter, ch) {
                (true, _) => v.run_in_pane(GIT_INIT),
                (_, "c") => v.run_in_pane(CLONE),
                (_, "r") => v.recheck(),
                _ => return Some(false),
            }
            return Some(true);
        }
        Health::Loading => return Some(ch == "r"),
        Health::Ready => {}
    }
    if v.mode == Mode::Prs && matches!(v.gh, Gh::Missing | Gh::SignedOut) {
        match (enter, ch) {
            (true, _) if v.gh == Gh::SignedOut => v.run_in_pane(GH_LOGIN),
            (true, _) => v.run_in_pane("brew install gh && gh auth login"),
            (_, "r") => v.recheck(),
            _ => return None,
        }
        return Some(true);
    }
    None
}
