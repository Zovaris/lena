use super::*;
use rune::{Key, KeyEvent, Mods};

fn key(k: Key) -> KeyEvent {
    KeyEvent {
        key: k,
        mods: Mods::default(),
    }
}

fn text(t: &str) -> KeyEvent {
    key(Key::Text(t.into()))
}

#[test]
fn the_wheel_scrolls_the_file_list_until_a_key() {
    let mut v = sample();
    v.files_fit.set(3);
    v.scroll_files(2, 8);
    assert_eq!((v.files_top.get(), v.files_follow.get()), (2, false));
    v.scroll_files(10, 8);
    assert_eq!(v.files_top.get(), 5, "stops at the last rows");
    v.scroll_files(-10, 8);
    assert_eq!(v.files_top.get(), 0);
    v.on_key(&key(Key::Down));
    assert!(v.files_follow.get(), "a key brings the selection back in sight");
}

#[test]
fn rows_and_pairs_line_up_changes() {
    let v = sample();
    let (_, diff) = v.diff.as_ref().unwrap();
    assert_eq!(
        v.rows.len(),
        2 + diff.hunks.iter().map(|h| h.lines.len()).sum::<usize>()
    );
    let first = &v.pairs[1..];
    assert!(
        first[0].left == Some(0) && first[0].right == Some(0),
        "context on both sides"
    );
    let paired: Vec<_> = v
        .pairs
        .iter()
        .filter(|p| p.left.is_some() && p.right.is_some())
        .collect();
    assert!(
        paired.iter().any(|p| p.left != p.right),
        "a removed line beside its added one"
    );
    let lone: Vec<_> = v.pairs.iter().filter(|p| p.left.is_none() && !p.header).collect();
    assert_eq!(lone.len(), 1 + 3, "the extra added lines stand alone");
    for (i, r) in v.rows.iter().enumerate() {
        assert_eq!(v.row_of(r.hunk, r.line), Some(i));
    }
}

#[test]
fn keys_move_switch_focus_and_open_the_commit_box() {
    let mut v = sample();
    assert_eq!(v.focus, Focus::Diff);
    let at = v.cursor;
    assert!(v.rows[at].line.is_some(), "starts on the first change");
    v.on_key(&text("j"));
    assert_eq!(v.cursor, at + 1);
    v.on_key(&key(Key::Tab));
    assert_eq!(v.focus, Focus::Files);
    let sel = v.sel;
    v.on_key(&text("j"));
    assert_eq!(v.sel, sel + 1);
    assert_eq!(
        v.diff.as_ref().map(|(f, _)| f.path.as_str()),
        v.file().map(|f| f.path.as_str()),
        "the diff follows the selection"
    );
    v.on_key(&text("c"));
    for t in ["f", "i", "x"] {
        v.on_key(&text(t));
    }
    assert_eq!(v.commit.as_ref().unwrap().message(), "fix");
    v.on_key(&key(Key::Tab));
    assert!(v.commit.as_ref().unwrap().amend);
    v.on_key(&key(Key::Escape));
    assert!(v.commit.is_none());
    v.on_key(&text("?"));
    assert!(v.help);
    v.on_key(&text("x"));
    assert!(!v.help);
}

fn with(k: Key, f: impl FnOnce(&mut Mods)) -> KeyEvent {
    let mut mods = Mods::default();
    f(&mut mods);
    KeyEvent { key: k, mods }
}

#[test]
fn the_commit_box_edits_like_a_field() {
    let mut v = sample();
    v.on_key(&text("c"));
    v.type_text("fix: the parser");
    let message = |v: &View| v.commit.as_ref().unwrap().message().to_string();
    let send = |v: &mut View, ev: KeyEvent| v.commit_key(&ev).expect("the box takes it");
    // ⌥← by word, then type in the middle.
    send(&mut v, with(Key::Left, |m| m.alt = true));
    send(&mut v, text("new "));
    assert_eq!(message(&v), "fix: the new parser");
    // ⌥⌫ deletes the word before the caret.
    send(&mut v, with(Key::Backspace, |m| m.alt = true));
    assert_eq!(message(&v), "fix: the parser");
    // ⌘← to the start, ⇧⌥→ selects a word, typing replaces it.
    send(&mut v, with(Key::Left, |m| m.cmd = true));
    send(
        &mut v,
        with(Key::Right, |m| {
            m.alt = true;
            m.shift = true;
        }),
    );
    send(&mut v, text("feat"));
    assert_eq!(message(&v), "feat: the parser");
    // ⌘A then ⌘C copies all; Delete forward removes a character.
    send(&mut v, with(Key::Command('a'), |m| m.cmd = true));
    let copied = send(&mut v, with(Key::Command('c'), |m| m.cmd = true));
    assert_eq!(copied.as_deref(), Some("feat: the parser"));
    send(&mut v, key(Key::Home));
    send(&mut v, key(Key::Delete));
    assert_eq!(message(&v), "eat: the parser");
    // Pasted text replaces the selection.
    send(&mut v, with(Key::Command('a'), |m| m.cmd = true));
    v.type_text("docs: x");
    assert_eq!(message(&v), "docs: x");
    // ⇧Return starts a body; other ⌘ shortcuts pass on.
    send(&mut v, with(Key::Enter, |m| m.shift = true));
    assert_eq!(message(&v), "docs: x\n");
    assert_eq!(v.commit_key(&with(Key::Command('t'), |m| m.cmd = true)), None);
}

#[test]
fn amending_with_no_message_starts_from_the_last_one() {
    let mut v = sample();
    v.on_key(&text("A"));
    let c = v.commit.as_ref().unwrap();
    assert!(c.amend);
    assert_eq!(c.message(), v.last);
}

#[test]
fn discarding_asks_first_and_never_touches_staged_files() {
    let mut v = sample();
    v.focus = Focus::Files;
    v.on_key(&text("d"));
    let c = v.confirm.clone().unwrap();
    assert!(c.question.starts_with("Discard all changes to app/src/main.rs"));
    v.on_key(&text("n"));
    assert!(v.confirm.is_none() && v.toast.is_none(), "anything but y cancels");
    v.sel = 0;
    assert_eq!(v.file().unwrap().section, Section::Staged);
    v.on_key(&text("d"));
    assert!(v.confirm.is_none());
    assert!(!v.toast.as_ref().unwrap().ok);
}

#[test]
fn a_line_range_stages_only_its_lines() {
    let mut v = sample();
    let start = v.cursor;
    v.on_key(&text("v"));
    v.on_key(&text("j"));
    let (hunk, lines) = v.picked().unwrap();
    assert_eq!((hunk, lines.unwrap().len()), (0, 2));
    assert_eq!(v.anchor, Some(start));
    v.on_key(&text(" "));
    assert_eq!(v.anchor, None);
    assert_eq!(v.toast.as_ref().unwrap().text, "Staged the selection");
}

#[test]
fn a_refresh_keeps_the_selected_file() {
    let mut v = sample();
    let path = v.file().unwrap().path.clone();
    let mut status = v.status.clone();
    status.files.remove(0);
    v.set_status(status, String::new(), None);
    assert_eq!(v.file().unwrap().path, path);
}
