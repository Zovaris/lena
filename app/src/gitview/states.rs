//! The git view's empty and missing states, and the keys each view offers. A missing state
//! always has the same four parts: what is missing, the command that fixes it (with Copy), a
//! primary button that runs it in a new pane, and "Check again" on `r`. Nothing here assumes
//! a tool is installed: `git`, `gh` and Homebrew are each looked for, never taken for granted.

use crate::chrome::tokens::font;
use rune::{El, Icon, Key, el, row, text};

use super::gh::Gh;
use super::look::{glyph, label, small_code, strong};
use super::view::{back, column_top, commit_row, with, with_tx};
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
    let at = v
        .root
        .as_deref()
        .map(tilde)
        .unwrap_or_else(|| crate::t!("git.state.this-folder").into());
    let body = match v.health {
        Health::Ready => return None,
        Health::Loading => crate::chrome::empty::loading("git-loading", crate::t!("git.state.reading")),
        Health::NoGit => missing(
            id,
            &glyphs::TRIANGLE_ALERT,
            crate::t!("git.nogit.title"),
            crate::t!("git.nogit.body"),
            &[
                (XCODE, Some(crate::t!("git.nogit.xcode-note"))),
                (
                    BREW_GIT,
                    Some(if v.brew {
                        crate::t!("git.nogit.brew-note")
                    } else {
                        crate::t!("git.nogit.no-brew-note")
                    }),
                ),
            ],
            (crate::t!("git.nogit.run"), XCODE),
            vec![check_again(id)],
            crate::t!("git.nogit.foot"),
        ),
        Health::NotRepo => missing(
            id,
            &icons::FOLDER,
            crate::t!("git.norepo.title"),
            &crate::t!("git.norepo.body", at = at),
            &[(GIT_INIT, None)],
            (crate::t!("git.norepo.run"), GIT_INIT),
            vec![
                button("git-clone", crate::t!("git.norepo.clone"))
                    .keycap("c")
                    .build()
                    .on_press(move |s: &mut State, tx: &mut rune::Tx| with_tx(s, tx, id, |v| v.run_in_pane(CLONE))),
                check_again(id),
            ],
            crate::t!("git.norepo.foot"),
        ),
    };
    Some(centered(id, body, w, h))
}

/// `body` centred in the view, in the shared empty-state template.
fn centered(id: PaneId, body: El, w: f32, h: f32) -> El {
    crate::chrome::empty::centered(body, w, h)
        .scroll_edge_fade(12.0)
        .key(format!("git-state-{id}"))
}

fn check_again(id: PaneId) -> El {
    button("git-check-again", crate::t!("git.check-again"))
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
        .child(crate::chrome::empty::head("git-missing-head", g, title, why));
    for (i, (cmd, note)) in commands.iter().enumerate() {
        let cmd: &'static str = cmd;
        let copy = button(format!("git-copy-{i}"), crate::t!("git.copy"))
            .icon(&glyphs::COPY)
            .build()
            .on_press(move |s: &mut State, tx: &mut rune::Tx| with_tx(s, tx, id, |v| v.copy = Some(cmd.into())));
        col = col.child(command(format!("git-command-{i}"), cmd, copy));
        if let Some(note) = note {
            col = col.child(label(*note, font::CAPTION, pal.faint).pl(2.0).pb(4.0));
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
            .w_full()
            .pt(4.0)
            .gap(8.0)
            .flex_wrap()
            .center_y()
            .child(run_button)
            .children(others),
    )
    .child(
        text(foot.to_string())
            .font(ui(font::CAPTION, 400.0))
            .color(color(pal.faint))
            .wrap()
            .w_full()
            .pt(10.0),
    )
}

/// The pull requests view while `gh` is missing or signed out.
pub fn no_gh(v: &View, id: PaneId, w: f32, h: f32) -> El {
    let body = if v.gh == Gh::SignedOut {
        missing(
            id,
            &icons::GIT_PULL_REQUEST,
            crate::t!("git.gh.signin.title"),
            crate::t!("git.gh.signin.body"),
            &[(GH_LOGIN, None)],
            (crate::t!("git.gh.signin.run"), GH_LOGIN),
            vec![check_again(id)],
            crate::t!("git.gh.foot"),
        )
    } else {
        missing(
            id,
            &icons::GIT_PULL_REQUEST,
            crate::t!("git.gh.missing.title"),
            crate::t!("git.gh.missing.body"),
            &[
                (
                    BREW_GH,
                    Some(if v.brew {
                        crate::t!("git.gh.missing.then-sign-in")
                    } else {
                        crate::t!("git.gh.missing.no-brew")
                    }),
                ),
                (GH_LOGIN, None),
            ],
            (crate::t!("git.gh.missing.run"), "brew install gh && gh auth login"),
            vec![check_again(id)],
            crate::t!("git.gh.foot"),
        )
    };
    centered(id, body, w, h)
}

/// The column beside a clean tree: nothing to commit, where the branch stands, Pull and Push,
/// and the recent commits.
pub fn clean(v: &View, id: PaneId, w: f32, h: f32) -> El {
    let pal = p();
    let st = &v.status;
    let branch = st
        .branch
        .clone()
        .unwrap_or_else(|| crate::t!("git.clean.this-commit").into());
    let remote = st
        .upstream
        .as_deref()
        .and_then(|u| u.split('/').next())
        .unwrap_or(crate::t!("git.clean.its-upstream"));
    let standing = match (st.upstream.is_some(), st.ahead, st.behind) {
        (false, ..) => crate::t!("git.clean.no-upstream").to_string(),
        (true, 0, 0) => crate::t!("git.clean.up-to-date", remote = remote),
        (true, a, 0) => crate::tn!("git.clean.ahead", a, remote = remote),
        (true, 0, b) => crate::tn!("git.clean.behind", b, remote = remote),
        (true, a, b) => crate::tn!("git.clean.diverged", a, remote = remote, behind = b),
    };
    let now = v.now();
    let mut list = rune::col().key("git-recent").gap(2.0);
    for (i, c) in v.log.iter().enumerate().take(8) {
        list = list.child(
            commit_row(c, i, i == 0 && !v.single.get(), now, w - 8.0).on_press(move |s: &mut State| {
                with(s, id, |v| {
                    v.set_mode(Mode::History);
                    v.select_commit(i);
                    v.open_selected();
                })
            }),
        );
    }
    let (pull, push) = (
        button(
            "git-pull",
            if st.behind > 0 {
                crate::t!("git.pull-n", count = st.behind)
            } else {
                crate::t!("git.pull").into()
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
                crate::t!("git.push-n", count = st.ahead)
            } else {
                crate::t!("git.push").into()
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
                .child(strong(crate::t!("git.clean.title"), font::BODY, pal.fg).pt(8.0))
                .child(
                    text(crate::t!("git.clean.body", branch = branch, standing = standing))
                        .font(ui(font::LABEL, 400.0))
                        .color(color(pal.dim))
                        .wrap(),
                )
                .child(row().pt(8.0).gap(8.0).child(pull).child(push))
                .child(
                    strong(crate::t!("git.clean.recent"), font::LABEL, pal.fg)
                        .pt(22.0)
                        .pb(4.0),
                ),
        )
        .child(list.px(4.0))
}

/// The commit beside a clean tree or selected in History: its hash and subject, who and
/// when, then its files.
pub fn last_commit(v: &View, id: PaneId, w: f32, h: f32) -> El {
    let pal = p();
    let at = if v.mode == Mode::History { v.log_sel } else { 0 };
    let Some(c) = v.log.get(at) else {
        return rune::col().w(w).h(h).child(
            label(crate::t!("git.no-commits"), font::LABEL, pal.faint)
                .px(12.0)
                .pt(12.0),
        );
    };
    let files = v
        .shown
        .as_ref()
        .filter(|(hash, _)| *hash == c.hash)
        .map(|(_, f)| f.as_slice());
    let n = files.map_or(0, <[_]>::len);
    let age = super::gh::age(v.now() - c.time);
    let meta = match n {
        0 => crate::t!("git.commit.meta", author = c.author, age = age),
        n => crate::tn!("git.commit.meta-files", n, author = c.author, age = age),
    };
    let head = row()
        .key("git-commit-head")
        .w(w)
        .h(36.0)
        .px(12.0)
        .gap(8.0)
        .center_y()
        .clip_rounded(0.0)
        .border_sides([0.0, 0.0, 1.0, 0.0], color(pal.line))
        .children(back(v, id))
        .child(small_code(c.hash.clone(), pal.faint))
        .child(small_code("·", pal.faint))
        .child(
            text(c.subject.clone())
                .font(crate::chrome::mono(font::LABEL, 500.0))
                .color(color(pal.fg))
                .max_lines(1)
                .shrink(),
        )
        .child(el().grow(1.0))
        .child(label(meta, font::CAPTION, pal.faint).shrink());
    let body_h = (h - 36.0).max(0.0);
    rune::col()
        .key("git-commit-panel")
        .w(w)
        .h(h)
        .child(head)
        .child(match files {
            Some(files) => stream::commit_files(v, id, files, w, body_h),
            None => label(crate::t!("git.loading"), font::LABEL, pal.faint)
                .px(12.0)
                .pt(10.0),
        })
}

/// The keys the key row shows for what is on screen.
pub fn keys(v: &View) -> Vec<(&'static str, &'static str)> {
    if v.commit.is_some() {
        return vec![
            ("⌘↵", crate::t!("git.key.commit")),
            ("⇧↵", crate::t!("git.key.new-line")),
            ("⇥", crate::t!("git.key.amend")),
            ("esc", crate::t!("git.key.leave")),
        ];
    }
    match v.health {
        // The page's own buttons carry its keys; the key row does not repeat them.
        Health::NoGit | Health::NotRepo | Health::Loading => return Vec::new(),
        Health::Ready => {}
    }
    match v.mode {
        Mode::Prs if matches!(v.gh, Gh::Missing | Gh::SignedOut) => {
            vec![("1", crate::t!("git.key.changes")), ("2", crate::t!("git.key.history"))]
        }
        Mode::History | Mode::Prs if v.single.get() && !v.shows_selected() => vec![
            ("j k", crate::t!("git.key.move")),
            ("↩", crate::t!("git.key.open")),
            ("1", crate::t!("git.key.changes")),
        ],
        Mode::History if v.single.get() => vec![("esc", crate::t!("git.key.back")), ("j k", crate::t!("git.key.move"))],
        Mode::Prs if v.single.get() => vec![
            ("esc", crate::t!("git.key.back")),
            ("c", crate::t!("git.key.check-out")),
            ("o", crate::t!("git.key.open-in-browser")),
            ("↩", crate::t!("git.key.show-diff")),
        ],
        Mode::Prs => vec![
            ("j k", crate::t!("git.key.move")),
            ("↩", crate::t!("git.key.show-diff")),
            ("c", crate::t!("git.key.check-out")),
            ("o", crate::t!("git.key.open-in-browser")),
            ("r", crate::t!("git.key.refresh")),
        ],
        Mode::History => vec![
            ("j k", crate::t!("git.key.move")),
            ("1", crate::t!("git.key.changes")),
            ("3", crate::t!("git.key.pull-requests")),
        ],
        Mode::Changes if v.loaded && v.status.files.is_empty() => {
            vec![
                ("p", crate::t!("git.key.pull")),
                ("P", crate::t!("git.key.push")),
                ("2", crate::t!("git.key.history")),
                ("3", crate::t!("git.key.pull-requests")),
            ]
        }
        Mode::Changes if v.layout == Layout::Stream => {
            vec![
                ("space", crate::t!("git.key.stage")),
                ("v", crate::t!("git.key.select-lines")),
                ("↩", crate::t!("git.key.fold")),
                ("c", crate::t!("git.key.commit")),
            ]
        }
        Mode::Changes if v.single.get() && v.shows_selected() => vec![
            ("esc", crate::t!("git.key.back")),
            ("space", crate::t!("git.key.stage")),
            ("v", crate::t!("git.key.select-lines")),
            ("x", crate::t!("git.key.discard")),
        ],
        Mode::Changes if v.single.get() => vec![
            ("j k", crate::t!("git.key.move")),
            ("space", crate::t!("git.key.stage")),
            ("↩", crate::t!("git.key.show-diff")),
            ("c", crate::t!("git.key.commit")),
            ("x", crate::t!("git.key.discard")),
        ],
        Mode::Changes => vec![
            ("j k", crate::t!("git.key.move")),
            ("space", crate::t!("git.key.stage")),
            ("v", crate::t!("git.key.select-lines")),
            ("x", crate::t!("git.key.discard")),
            (
                "s",
                if v.split {
                    crate::t!("git.key.unified")
                } else {
                    crate::t!("git.key.side-by-side")
                },
            ),
            ("c", crate::t!("git.key.commit")),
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
