//! Restarting into an installed update without ending running work unasked. When the install ends
//! the window restarts on its own if that ends nothing: each pane is idle, or its shell is in the
//! session server and the new version will attach to it again. That is told pane by pane, since a
//! shell runs in this process when the server cannot be had. Otherwise the updater stays at
//! `Status::Ready`, naming what runs, until the user restarts or quits. Every restart looks again
//! first, since work may have started meanwhile.

use std::path::Path;

use rune::Tx;

use super::groups::confirm_ending;
use super::poll::{on_close, save_layout};
use crate::app::State;
use crate::settings::Settings;
use crate::update::{Status, Work, install, names};
use crate::{mux, probe};

/// An install ended well: restarts, or leaves the banner asking when.
pub(super) fn installed(s: &mut State, tx: &mut Tx) {
    let _ = restart(s, &[], tx);
}

/// The Restart button keyed `from` was pressed while it showed `seen` as what would end.
pub(super) fn press(s: &mut State, seen: &[Work], from: &'static str, tx: &mut Tx) {
    if let Err(ending) = restart(s, seen, tx) {
        let title = crate::t!("update.ready.confirm", what = names(&ending));
        confirm_ending(tx, from.into(), title, move |s, tx| press(s, &ending, from, tx));
    }
}

/// Keeps what the ready update says would end up to date; true when it changed.
pub(super) fn refresh(s: &mut State) -> bool {
    if !matches!(s.updater.status, Status::Ready { .. }) {
        return false;
    }
    let ending = ending(s, s.updater.kept.as_deref());
    s.updater.set_ending(ending)
}

/// Quits and starts the installed version, unless that ends something not in `agreed`: then
/// nothing happens and it is what would end.
fn restart(s: &mut State, agreed: &[Work], tx: &mut Tx) -> Result<(), Vec<Work>> {
    if !matches!(s.updater.status, Status::Ready { .. }) {
        return Ok(());
    }
    let kept = reattached();
    restart_keeping(s, kept, agreed, tx)
}

/// [`restart`], with the sessions the new version will attach to.
fn restart_keeping(s: &mut State, mut kept: Option<Vec<u64>>, agreed: &[Work], tx: &mut Tx) -> Result<(), Vec<Work>> {
    // Quitting with nothing to start again would leave the user without a terminal.
    if let Some(exe) = std::env::current_exe().ok().filter(|exe| !exe.is_file()) {
        let app = install::bundle_of(&exe).unwrap_or(exe);
        s.updater.gone(app);
        return Ok(());
    }
    let agrees = |ending: &[Work]| ending.iter().all(|w| agreed.contains(w));
    let mut ends = ending(s, kept.as_deref());
    if kept.is_some() && agrees(&ends) && !save_layout(s) {
        kept = None;
        ends = ending(s, None);
    }
    let go = agrees(&ends);
    s.updater.set_ending(ends.clone());
    if !go {
        s.updater.kept = kept;
        return Err(ends);
    }
    // Detaches the shells as closing the window does (quitting runs no `on_close`), or ends the
    // ones in a server the new version will not come back to.
    s.ending = kept.is_none();
    on_close(s, tx);
    tx.relaunch();
    s.updater.status = Status::Restarting;
    Ok(())
}

/// What runs now in panes whose session is not in `kept`.
fn ending(s: &State, kept: Option<&[u64]>) -> Vec<Work> {
    let stays = |id: Option<u64>| id.is_some_and(|id| kept.is_some_and(|k| k.contains(&id)));
    s.tabs
        .iter()
        .flat_map(|t| t.panes.iter().map(|p| (t.id, p)))
        .filter(|(_, p)| !p.exited() && !stays(p.term.as_ref().and_then(|t| t.session)))
        .filter_map(|(tab, p)| {
            let name = p.runs().or_else(|| probe::foreground_program(p.pid()?))?;
            Some(Work { name, at: (tab, p.id) })
        })
        .collect()
}

/// The sessions the installed version will attach to again; `None` when it will not look for any.
fn reattached() -> Option<Vec<u64>> {
    let socket = mux::active()?;
    let exe = std::env::current_exe().ok()?;
    let protocol = install::session_protocol(&install::bundle_of(&exe)?);
    // The setting as the next launch reads it, which may have changed since this one.
    sessions_kept(socket, Settings::load().persist_sessions, protocol)
}

/// The sessions in the server at `socket` that an app with `persist-sessions` at `persist` and
/// speaking `protocol` attaches to when it starts; none when that server has left.
fn sessions_kept(socket: &Path, persist: bool, protocol: Option<u32>) -> Option<Vec<u64>> {
    if !persist || protocol != Some(mux::proto::PROTOCOL) {
        return None;
    }
    let list = mux::client::list(socket).unwrap_or_default();
    Some(list.iter().map(|i| i.id).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tab::Tab;

    /// A tab running `sleep 600`: in the session server at `socket` when given one that answers,
    /// else in this process, as when the server cannot be had.
    fn sleeping(socket: &Path) -> Tab {
        let mut tab = Tab::new(vec!["/bin/sleep".into(), "600".into()], None, (40, 6));
        let no_server = |_: &Path| Err(std::io::Error::other("no server"));
        tab.panes[0].start_shell(Some(socket), no_server, std::sync::Arc::new(|| {}));
        assert!(tab.panes[0].term.is_some());
        tab
    }

    fn server(name: &str) -> std::path::PathBuf {
        let socket = mux::client::test_socket(name);
        let listener = mux::server::bind(&socket).unwrap();
        std::thread::spawn(move || mux::server::serve(listener));
        socket
    }

    #[test]
    fn sessions_are_kept_only_when_the_new_version_will_find_them() {
        let socket = server("restart");
        let tab = sleeping(&socket);
        let ids = vec![tab.panes[0].session.unwrap()];
        let ours = Some(mux::proto::PROTOCOL);
        assert_eq!(sessions_kept(&socket, true, ours), Some(ids));
        assert_eq!(
            sessions_kept(&socket, false, ours),
            None,
            "turned off for the next launch"
        );
        assert_eq!(sessions_kept(&socket, true, Some(mux::proto::PROTOCOL + 1)), None);
        assert_eq!(sessions_kept(&socket, true, None), None, "a version that does not say");
        assert_eq!(
            sessions_kept(&socket.with_extension("gone"), true, ours),
            Some(vec![]),
            "a server that left keeps none, and the next launch starts another"
        );
    }

    #[test]
    fn a_local_shell_is_asked_about_while_the_server_keeps_the_others() {
        let socket = server("restart-mixed");
        let mut s = crate::init();
        s.tabs = vec![sleeping(&socket)];
        let kept = sessions_kept(&socket, true, Some(mux::proto::PROTOCOL));
        assert_eq!(ending(&s, kept.as_deref()), [], "the server keeps it");

        s.tabs.push(sleeping(&socket.with_extension("gone")));
        let local = &s.tabs[1];
        assert_eq!(local.panes[0].session, None);
        let lost = vec![Work {
            name: "sleep 600".into(),
            at: (local.id, local.panes[0].id),
        }];
        s.updater.status = Status::Ready {
            release: Default::default(),
            ending: Vec::new(),
        };
        let mut tx = Tx::default();
        assert_eq!(restart_keeping(&mut s, kept, &[], &mut tx), Err(lost.clone()));
        assert!(matches!(&s.updater.status, Status::Ready { ending, .. } if *ending == lost));
        // Moving the tab does not make it another one.
        s.tabs.swap(0, 1);
        assert!(!refresh(&mut s));
    }
}
