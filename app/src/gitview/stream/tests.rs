use super::*;
use crate::gitview::{Layout, sample};

#[test]
fn the_stream_opens_changed_files_and_folds_staged_ones() {
    let mut v = sample();
    v.layout = Layout::Stream;
    v.rebuild_stream();
    let first = v.stream[0];
    assert_eq!(
        v.status.files[first.file()].section,
        Section::Unstaged,
        "changes come first"
    );
    let staged = v
        .stream
        .iter()
        .filter(|r| matches!(r, SRow::File(i) if v.status.files[*i].section == Section::Staged))
        .count();
    assert_eq!(staged, v.status.count(Section::Staged));
    assert!(
        !v.stream
            .iter()
            .any(|r| !matches!(r, SRow::File(_)) && v.status.files[r.file()].section == Section::Staged),
        "staged files start folded"
    );
    let i = v.stream[0].file();
    v.fold(i);
    assert_eq!(
        v.stream[1],
        SRow::File(v.stream[1].file()),
        "folded: only headers left at the top"
    );
}

#[test]
fn space_in_the_stream_stages_the_picked_lines() {
    let mut v = sample();
    v.layout = Layout::Stream;
    v.rebuild_stream();
    let at = v
        .stream
        .iter()
        .position(|r| matches!(r, SRow::Line(i, h, l) if v.diffs[&key_of(&v.status.files[*i])].hunks[*h].lines[*l].kind == Kind::Added))
        .expect("an added line");
    v.s_cursor = at;
    v.on_key(&KeyEvent {
        key: Key::Text("v".into()),
        mods: Default::default(),
    });
    v.on_key(&KeyEvent {
        key: Key::Text("j".into()),
        mods: Default::default(),
    });
    assert_eq!(v.picked_lines(), 2);
    v.on_key(&KeyEvent {
        key: Key::Text(" ".into()),
        mods: Default::default(),
    });
    assert_eq!(v.toast.as_ref().unwrap().text, "Staged the selection");
    assert_eq!(v.s_anchor, None);
}

#[test]
fn a_commits_rows_are_counted_as_they_are_listed() {
    let files = crate::gitview::scene("git-clean").shown.unwrap().1;
    let rows = commit_rows(&files, 200.0);
    let listed: Vec<SRow> = (0..).map_while(|k| commit_row(&files, k)).collect();
    assert_eq!(listed.len(), rows.len);
    assert_eq!(listed[..3], [SRow::File(0), SRow::Hunk(0, 0), SRow::Line(0, 0, 0)]);
    assert!((0..rows.len).any(|k| (rows.size)(k).0 > 1), "long lines wrap");
}
