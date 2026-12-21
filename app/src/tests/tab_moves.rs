//! What is chosen while tabs close, open or move goes to the tab it was chosen for.

use std::sync::mpsc::Receiver;

use super::*;
use crate::blocks::send;
use crate::picker::Picker;
use crate::process::Process;
use crate::vt::{Handle, Sent, ToVt};

fn press(rt: &mut Runtime<State>, key: Key) {
    let ev = KeyEvent {
        key,
        mods: rune::Mods::default(),
    };
    rt.update(|s, tx| {
        on_key(s, &ev, tx);
    });
}

/// What was pasted into the pane that `sent` records.
fn pasted(sent: &Receiver<ToVt>) -> Vec<String> {
    sent.try_iter()
        .filter_map(|m| match m {
            ToVt::Paste(text) => Some(text),
            ToVt::Deliver(to) => Some(to.text),
            _ => None,
        })
        .collect()
}

/// The agents scene with the send-to-agent picker open on its first agent, the one in tab 2,
/// and what each tab's pane is sent.
fn sending() -> (Runtime<State>, Vec<Receiver<ToVt>>) {
    let mut s = init();
    agents_scene(&mut s);
    s.active = 0;
    let sent = s
        .tabs
        .iter_mut()
        .map(|t| {
            let (term, sent) = Handle::recorded();
            t.focused_mut().term = Some(term);
            sent
        })
        .collect();
    for tab in &mut s.tabs {
        let mut activity = tab.activity().clone();
        if let Some(run) = &mut activity.run {
            run.process = Some(Process { pid: 1, started: 1 });
        }
        tab.set_activity(activity);
    }
    let targets = send::targets(&s);
    assert_eq!(targets.len(), 2, "two agents run");
    s.open(Overlay::Picker(send::picker(&targets, "the block")));
    (frame_with(s), sent)
}

#[test]
fn a_block_reaches_the_chosen_agent_after_the_tabs_shift() {
    let (mut rt, sent) = sending();
    let agent = rt.state.tabs[2].id;
    rt.state.close(1);
    press(&mut rt, Key::Enter);
    for (i, sent) in sent.iter().enumerate() {
        let want: &[&str] = if i == 2 { &["the block"] } else { &[] };
        assert_eq!(pasted(sent), want, "the pane that was in tab {i}");
    }
    assert_eq!(rt.state.tabs[rt.state.active].id, agent, "its tab shows");
    assert!(rt.state.notice.is_none());
}

#[test]
fn a_block_goes_nowhere_when_the_chosen_agent_is_gone() {
    // Its tab closed, its run ended, and another run started in the same pane.
    let gone: [fn(&mut State); 3] = [
        |s| {
            s.close(2);
        },
        |s| {
            let mut activity = s.tabs[2].activity().clone();
            activity.run.as_mut().unwrap().ended = true;
            s.tabs[2].set_activity(activity);
        },
        |s| {
            let mut activity = s.tabs[2].activity().clone();
            activity.run = Some(crate::activity::Run::new("claude", None, std::time::Instant::now()));
            s.tabs[2].set_activity(activity);
        },
    ];
    for go in gone {
        let (mut rt, sent) = sending();
        go(&mut rt.state);
        press(&mut rt, Key::Enter);
        assert!(sent.iter().all(|s| pasted(s).is_empty()));
        assert_eq!(rt.state.active, 0, "the window stays where it was");
        let (notice, _) = rt.state.notice.as_ref().expect("it says so");
        assert_eq!(notice, "claude is no longer running there, so nothing was sent");
    }
}

#[test]
fn text_that_did_not_reach_the_agent_is_told() {
    // In English or Spanish: the language is one for the whole test run, and a scene changes it.
    let gone = ["is no longer running there", "ya no se está ejecutando ahí"];
    let cases = [
        (Some(Sent::Done), None),
        (Some(Sent::Gone), Some(gone)),
        (None, Some(gone)),
        (Some(Sent::Partly), Some(["was dropped", "se descartó"])),
        (
            Some(Sent::Unconfirmed),
            Some(["could not confirm", "no pudo confirmar"]),
        ),
        (
            Some(Sent::NoPaste),
            Some(["is not taking pasted text", "no acepta texto pegado"]),
        ),
        (
            Some(Sent::OldServer),
            Some(["from an earlier Lena", "versión anterior de Lena"]),
        ),
    ];
    for (answer, notice) in cases {
        let (mut rt, sent) = sending();
        press(&mut rt, Key::Enter);
        assert!(!send::poll(&mut rt.state), "no answer yet");
        let to = sent[2]
            .try_iter()
            .find_map(|m| match m {
                ToVt::Deliver(to) => Some(to),
                _ => None,
            })
            .expect("it is on its way");
        assert_eq!(to.agent, "claude");
        if let Some(answer) = answer {
            to.reply.send(answer).unwrap();
        }
        drop(to);
        assert_eq!(send::poll(&mut rt.state), notice.is_some());
        let said = rt.state.notice.as_ref().map(|(m, _)| m.as_str());
        match notice {
            Some(want) => {
                let said = said.expect("it says so");
                assert!(
                    said.contains("claude") && want.iter().any(|w| said.contains(w)),
                    "{said}"
                );
            }
            None => assert_eq!(said, None),
        }
        assert!(!send::poll(&mut rt.state), "told once");
    }
}

#[test]
fn an_agent_whose_process_is_not_known_gets_nothing() {
    let (mut rt, sent) = sending();
    let targets = send::targets(&rt.state);
    let mut agent = targets[0].agent.clone();
    agent.process = None;
    send::deliver(&mut rt.state, &agent, "the block".into());
    assert!(sent.iter().all(|s| pasted(s).is_empty()));
    assert!(rt.state.notice.as_ref().unwrap().0.contains("claude"));
}

#[test]
fn the_group_picker_moves_the_tab_it_opened_for() {
    let mut s = init();
    chrome_scene(&mut s);
    s.active = 2;
    let tab = s.tabs[2].id;
    s.open(Overlay::Picker(Picker::groups(&s.groups, &s.tabs[2])));
    let mut rt = frame_with(s);
    let others: Vec<_> = rt.state.tabs[3..].iter().map(|t| (t.id, t.group.id)).collect();
    // The tab closes on its own, and the next one becomes the active one.
    rt.state.close(2);
    press(&mut rt, Key::Enter);
    assert!(rt.state.tab_at(tab).is_none());
    for (id, group) in others {
        let i = rt.state.tab_at(id).unwrap();
        assert_eq!(rt.state.tabs[i].group.id, group, "no other tab moves");
    }
    assert!(rt.state.notice.is_some());
}

#[test]
fn the_overflow_list_picks_the_tab_it_named() {
    let mut rt = frame(tabs_overflow_scene);
    rt.click("tab-overflow");
    rt.frame(0.1);
    let last = rt.state.tabs.last().unwrap().id;
    let picked = format!("{last:?}");
    rt.state.close(0);
    rt.resolve_popup(Some(&picked)).expect("the list is open");
    rt.frame(0.2);
    assert_eq!(rt.state.tabs[rt.state.active].id, last);
}

#[test]
fn a_toast_goes_to_the_pane_that_posted_it() {
    let mut s = init();
    toasts_scene(&mut s);
    let toast = s.toasts.items()[1].clone();
    let from = s.tabs[2].id;
    s.close(0);
    chrome::toast::go(&mut s, &toast);
    assert_eq!(s.tabs[s.active].id, from);
}

#[test]
fn the_monitor_goes_to_the_tab_that_owns_the_process() {
    let mut s = init();
    strip_scene(&mut s);
    // `claude`, under the third tab's shell.
    s.monitor.selected = Some(4120);
    let owner = s.tabs[2].id;
    s.close(0);
    sysmon::go_to_owner(&mut s);
    assert_eq!(s.tabs[s.active].id, owner);
}

#[test]
fn a_paste_lands_in_the_pane_that_asked() {
    let mut s = init();
    chrome_scene(&mut s);
    let (term, asked) = Handle::recorded();
    s.tabs[1].focused_mut().term = Some(term);
    let (term, other) = Handle::recorded();
    s.tabs[2].focused_mut().term = Some(term);
    s.active = 1;
    let mut rt = frame_with(s);
    rt.update(|s, tx| {
        perform(s, Action::Paste, tx);
        s.active = 2;
    });
    let read = rt.take_clipboard_read_requests();
    assert!(rt.complete_clipboard_read(read[0].id, rune::ClipboardContent::new("text")));
    rt.frame(0.1);
    assert_eq!(pasted(&asked), ["text"]);
    assert!(pasted(&other).is_empty());
}

#[test]
fn a_dragged_tab_stays_the_one_picked_up() {
    let mut rt = frame(chrome_scene);
    let last = rt.state.tabs.len() - 1;
    let dragged = rt.state.tabs[last].id;
    let to = rt.state.groups.arrange(&rt.state.tabs)[0].0;
    assert_ne!(rt.state.tabs[last].group.id, to);
    let centre = |r: [f32; 4]| (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    let (x, y) = centre(rect(&rt, &format!("tab-{last}")));
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_move(x, y - 12.0);
    rt.frame(0.1);
    rt.state.close(1);
    rt.update(|_, _| {});
    rt.frame(0.2);
    let (x, y) = centre(rect(&rt, "group-0"));
    rt.pointer_move(x, y);
    rt.frame(0.3);
    rt.pointer_up(x, y);
    rt.frame(0.4);
    let at = rt.state.tab_at(dragged).unwrap();
    assert_eq!(rt.state.tabs[at].group.id, to);
}
