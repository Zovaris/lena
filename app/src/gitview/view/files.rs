//! The file column of the list layout: the staged and changed files, in folders when wide.

use crate::chrome::tokens::{font, radius};
use rune::{El, Tx, WheelEvent, el, row, text};

use crate::State;
use crate::chrome::controls::RADIUS;
use crate::chrome::{list, ui};
use crate::gitview::git::Section;
use crate::gitview::look::{CHAR_W, code, counts_on, keep_in_sight, label, letter_ink, shown_letter, strong};
use crate::gitview::{Focus, View};
use crate::panes::PaneId;
use crate::theme::{color, p};

use super::*;

/// One line of the file lists as drawn: a list's title, or a file.
pub(super) enum Entry {
    /// Staged, or Changes (changed and untracked together), and how many.
    Title(bool, usize),
    File(usize),
}

pub(super) fn entries(v: &View) -> Vec<Entry> {
    let mut out = Vec::new();
    let staged: Vec<usize> = (0..v.status.files.len())
        .filter(|&i| v.status.files[i].section == Section::Staged)
        .collect();
    let changed: Vec<usize> = (0..v.status.files.len())
        .filter(|&i| v.status.files[i].section != Section::Staged)
        .collect();
    for (is_staged, list) in [(true, staged), (false, changed)] {
        if list.is_empty() {
            continue;
        }
        out.push(Entry::Title(is_staged, list.len()));
        out.extend(list.into_iter().map(Entry::File));
    }
    out
}

/// The file column: the switch, the lists, and the commit box under them.
pub(super) fn files_column(v: &View, id: PaneId, w: f32, h: f32) -> El {
    // In the shortest pane the switch gives its room to the files; its keys still work.
    let top = column_top(v, id, w).filter(|_| h >= SWITCH_ROW + SHORTEST);
    let top_h = if top.is_some() { SWITCH_ROW } else { 0.0 };
    let size = CommitBox::fit(v, w, h - top_h);
    let list_h = (h - top_h - size.height()).max(0.0);
    rune::col()
        .key("git-files-column")
        .w(w)
        .h(h)
        .children(top)
        .child(files(v, id, w, list_h))
        .child(commit_box(v, id, w, size))
}

pub(super) fn files(v: &View, id: PaneId, w: f32, h: f32) -> El {
    let list = entries(v);
    let fit = ((h - 4.0) / FILE_ROW).floor().max(1.0) as usize;
    v.files_fit.set(fit);
    let at = list
        .iter()
        .position(|e| matches!(e, Entry::File(i) if *i == v.sel))
        .unwrap_or(0);
    // Keep the list's title in sight above its first file.
    let want_top = at.saturating_sub(usize::from(at > 0 && matches!(list[at - 1], Entry::Title(..))));
    let last_top = list.len().saturating_sub(fit);
    let top = if v.files_follow.get() {
        keep_in_sight(v.files_top.get(), at, fit).min(last_top).min(want_top)
    } else {
        v.files_top.get().min(last_top)
    };
    v.files_top.set(top);
    let focused = v.focus == Focus::Files;
    let lines = list.len();
    let mut col = rune::col()
        .key("git-files")
        .w(w)
        .h(h)
        .px(4.0)
        .clip_rounded(0.0)
        .on_wheel(move |s: &mut State, ev: WheelEvent, _: &mut Tx| {
            let tab = &mut s.tabs[s.active];
            let Some(v) = tab.pane_mut(id).and_then(|p| p.git.as_deref_mut()) else {
                return false;
            };
            v.wheel += ev.dy;
            let rows = (v.wheel / FILE_ROW).trunc();
            if rows != 0.0 {
                v.wheel -= rows * FILE_ROW;
                v.scroll_files(-(rows as isize), lines);
            }
            true
        });
    if !v.loaded {
        col = col.child(
            label(crate::t!("git.state.reading"), font::LABEL, p().faint)
                .px(12.0)
                .pt(12.0),
        );
    }
    let inner = w - 8.0;
    for entry in list.iter().skip(top).take(fit) {
        col = col.child(match *entry {
            Entry::Title(staged, n) => {
                let (title, action, key) = if staged {
                    (
                        crate::t!("git.files.staged"),
                        crate::t!("git.files.unstage-all"),
                        "git-title-staged",
                    )
                } else {
                    (
                        crate::t!("git.files.changes"),
                        crate::t!("git.files.stage-all"),
                        "git-title-changes",
                    )
                };
                row()
                    .key(key)
                    .w(inner)
                    .h(TITLE_ROW)
                    .px(6.0)
                    .gap(6.0)
                    .center_y()
                    .child(strong(title, font::LABEL, p().fg))
                    .child(label(n.to_string(), font::CAPTION, p().faint))
                    .child(el().grow(1.0))
                    .child(
                        label(action, font::CAPTION, p().dim)
                            .key(format!("{key}-all"))
                            .px(4.0)
                            .py(2.5)
                            .radius(radius::SM)
                            .hover(color(p().hover))
                            .role("button")
                            .on_press(move |s: &mut State| with(s, id, |v| v.stage_all(!staged))),
                    )
            }
            Entry::File(i) => file_row(v, id, i, inner, focused, w >= COLUMN),
        });
    }
    col
}

pub(super) fn file_row(v: &View, id: PaneId, i: usize, w: f32, focused: bool, folders: bool) -> El {
    let f = &v.status.files[i];
    let selected = i == v.sel;
    let (dir, name) = match f.path.rsplit_once('/') {
        Some((d, n)) => (Some(d), n),
        None => (None, f.path.as_str()),
    };
    let mark = list::status_ink(selected, letter_ink(f.letter));
    let r = row()
        .key(format!("git-file-{i}"))
        .w(w)
        .h(FILE_ROW)
        .px(6.0)
        .gap(8.0)
        .center_y()
        .radius(RADIUS)
        .label(format!("{} {}", shown_letter(f.letter), f.path))
        .on_press(move |s: &mut State| with(s, id, |v| v.click_file(i)))
        .child(code(shown_letter(f.letter).to_string(), mark).w(CHAR_W * 1.4))
        .child(
            text(name.to_string())
                .font(ui(font::LABEL, 400.0))
                .color(color(p().fg))
                .max_lines(1)
                .shrink(),
        )
        .children(dir.filter(|_| folders).map(|d| {
            text(d.to_string())
                .font(ui(font::CAPTION, 400.0))
                .color(color(list::ink(selected, p().faint)))
                .truncate_head()
                .shrink()
        }))
        .child(el().grow(1.0))
        .children(v.status.lines(f).map(|(a, r)| counts_on(selected, a, r)));
    if selected && !focused {
        // The arrows move in the diff now.
        return list::held(r);
    }
    list::row_state(r, selected, FILE_ROW)
}
