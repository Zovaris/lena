//! The session server: owns each session's PTY and terminal (the same `vt::spawn` the app runs
//! in-process) and forwards their batches to the one stream attached to each.

use std::collections::HashMap;
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{channel, sync_channel};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, SystemTime};

use super::proto::{self, ClientMsg, Info, ServerMsg, Size, Style};
use crate::activity::Signal;
use crate::lock::LockExt;
use crate::term::{self, Delivery, Handle, Sent, ToVt};

/// How long the server stays up with no session and no client.
const IDLE: Duration = Duration::from_secs(5);

/// One shell the server keeps.
struct Session {
    id: u64,
    handle: Mutex<Handle>,
    /// The attached stream and its connection number.
    client: Mutex<Option<(u64, UnixStream)>>,
    title: Mutex<String>,
    cwd: Option<String>,
    pid: Option<u32>,
}

impl Session {
    /// Sends `msg` to the stream `conn` when it is still the attached one.
    fn send_to(&self, conn: u64, msg: &ServerMsg) {
        let mut client = self.client.lock_or_recover();
        if let Some((c, stream)) = client.as_mut()
            && *c == conn
            && proto::send_server(stream, msg).is_err()
        {
            *client = None;
        }
    }
}

#[derive(Default)]
pub(super) struct Shared {
    sessions: Mutex<HashMap<u64, Arc<Session>>>,
    next_session: AtomicU64,
    next_conn: AtomicU64,
    /// Open connections. Held locked while the server decides to leave, so a connection is either
    /// counted before that and keeps it up, or never answered.
    clients: Mutex<usize>,
    /// Held while a session starts: the theme and shell-integration switches are process-wide.
    spawning: Mutex<()>,
    /// Counts the sessions that ended and the connections that closed, so the idle watch sleeps
    /// until the server may have emptied instead of looking every so often.
    left: (Mutex<u64>, Condvar),
}

impl Shared {
    fn empty(&self) -> bool {
        *self.clients.lock_or_recover() == 0 && self.sessions.lock_or_recover().is_empty()
    }

    /// Runs `leave` if there is still no session and no client, answering nobody meanwhile: a
    /// client that connects now sees its connection close before the handshake and starts a new
    /// server, rather than getting a shell that ends with this one. False when somebody came.
    fn leave(&self, leave: impl FnOnce()) -> bool {
        let clients = self.clients.lock_or_recover();
        if *clients > 0 || !self.sessions.lock_or_recover().is_empty() {
            return false;
        }
        leave();
        true
    }

    /// Tells the idle watch that a session ended or a connection closed.
    fn left(&self) {
        *self.left.0.lock_or_recover() += 1;
        self.left.1.notify_all();
    }
}

/// Binds the socket at `path` for this user only. Fails with `AddrInUse` when a server already
/// answers there; a stale socket file is replaced.
pub fn bind(path: &Path) -> io::Result<UnixListener> {
    if let Some(dir) = path.parent() {
        super::secure_dir(dir)?;
    }
    if path.exists() {
        if UnixStream::connect(path).is_ok() {
            return Err(io::Error::new(io::ErrorKind::AddrInUse, "a server already runs"));
        }
        std::fs::remove_file(path)?;
    }
    let listener = UnixListener::bind(path)?;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    Ok(listener)
}

/// The `mux-server` subcommand: serves at `path` until idle, then removes the socket.
pub fn main(path: PathBuf) {
    let listener = match bind(&path) {
        Ok(l) => l,
        Err(e) if e.kind() == io::ErrorKind::AddrInUse => return,
        Err(e) => {
            eprintln!("lena mux-server: {e}");
            std::process::exit(1);
        }
    };
    let leave = move || {
        let _ = std::fs::remove_file(&path);
        std::process::exit(0);
    };
    serve_with(listener, Some((IDLE, leave)), Arc::new(Shared::default()));
}

/// Accepts connections on `listener` forever, or, with `idle`, until no session and no client
/// has been there for that long, when it calls the function given, which removes the socket and
/// exits.
fn serve_with<F>(listener: UnixListener, idle: Option<(Duration, F)>, shared: Arc<Shared>)
where
    F: Fn() + Send + 'static,
{
    if let Some((idle, leave)) = idle {
        let shared = shared.clone();
        std::thread::spawn(move || {
            let mut left = shared.left.0.lock_or_recover();
            loop {
                let seen = *left;
                if !shared.empty() {
                    left = shared
                        .left
                        .1
                        .wait_while(left, |n| *n == seen)
                        .unwrap_or_else(|e| e.into_inner());
                    continue;
                }
                // Empty: wait out `idle`, starting over whenever something leaves meanwhile.
                let (guard, wait) = shared
                    .left
                    .1
                    .wait_timeout_while(left, idle, |n| *n == seen)
                    .unwrap_or_else(|e| e.into_inner());
                left = guard;
                if wait.timed_out() && shared.leave(&leave) {
                    return;
                }
            }
        });
    }
    for stream in listener.incoming() {
        let Ok(stream) = stream else { continue };
        if !super::same_user(&stream) {
            continue;
        }
        let shared = shared.clone();
        *shared.clients.lock_or_recover() += 1;
        let _ = std::thread::Builder::new().name("mux-conn".into()).spawn(move || {
            if let Err(e) = connection(&shared, stream)
                && e.kind() != io::ErrorKind::UnexpectedEof
            {
                eprintln!("lena mux-server: {e}");
            }
            *shared.clients.lock_or_recover() -= 1;
            shared.left();
        });
    }
}

/// Serves one connection: the handshake, then requests until it attaches, then its stream.
fn connection(shared: &Arc<Shared>, mut stream: UnixStream) -> io::Result<()> {
    let ClientMsg::Hello { protocol, .. } = proto::recv_client(&mut stream)? else {
        return proto::send_server(&mut stream, &ServerMsg::Error("expected hello".into()));
    };
    proto::send_server(
        &mut stream,
        &ServerMsg::Welcome {
            protocol: proto::PROTOCOL,
            build: super::build(),
            pid: std::process::id(),
        },
    )?;
    if protocol != proto::PROTOCOL {
        return Ok(());
    }
    loop {
        let session = match proto::recv_client(&mut stream)? {
            ClientMsg::List => {
                let list = shared.sessions.lock_or_recover().values().map(|s| info(s)).collect();
                proto::send_server(&mut stream, &ServerMsg::Sessions(list))?;
                continue;
            }
            ClientMsg::KillSession(id) => {
                if let Some(s) = shared.sessions.lock_or_recover().get(&id) {
                    s.handle.lock_or_recover().send(ToVt::Kill);
                }
                proto::send_server(&mut stream, &ServerMsg::Done)?;
                continue;
            }
            ClientMsg::Spawn {
                argv,
                cwd,
                size,
                scrollback,
                style,
                integrate,
            } => match start(shared, argv, cwd, size, scrollback as usize, &style, integrate) {
                Ok(s) => s,
                Err(e) => return proto::send_server(&mut stream, &ServerMsg::Error(e.to_string())),
            },
            ClientMsg::Attach { id, size, style } => {
                let Some(s) = shared.sessions.lock_or_recover().get(&id).cloned() else {
                    return proto::send_server(&mut stream, &ServerMsg::Error("no such session".into()));
                };
                restyle(&style);
                s.handle.lock_or_recover().resize(size.cols, size.rows, size.scale);
                s
            }
            ClientMsg::Deliver {
                id,
                text,
                agent,
                leader,
                until,
            } => {
                let session = shared.sessions.lock_or_recover().get(&id).cloned();
                // The terminal answers in the end, or is gone and drops its side.
                let sent = session.and_then(|s| {
                    let (reply, sent) = channel();
                    s.handle.lock_or_recover().send(ToVt::Deliver(Delivery {
                        text,
                        agent,
                        leader,
                        until: SystemTime::UNIX_EPOCH + Duration::from_millis(until),
                        reply,
                    }));
                    sent.recv().ok()
                });
                let sent = sent.unwrap_or(Sent::Gone);
                proto::send_server(&mut stream, &ServerMsg::Delivered(sent))?;
                continue;
            }
            ClientMsg::Ping(n) => {
                proto::send_server(&mut stream, &ServerMsg::Pong(n))?;
                continue;
            }
            _ => return proto::send_server(&mut stream, &ServerMsg::Error("not attached".into())),
        };
        return attached(shared, &session, stream);
    }
}

fn info(s: &Session) -> Info {
    Info {
        id: s.id,
        title: s.title.lock_or_recover().clone(),
        cwd: s.cwd.clone(),
        pid: s.pid,
        attached: s.client.lock_or_recover().is_some(),
    }
}

/// Applies the client's theme and font size, which the rows are colored and sized with.
fn restyle(style: &Style) {
    if let Some((theme, light)) = crate::theme::Theme::parse(&style.theme) {
        crate::theme::set_theme(theme, light.unwrap_or(false));
    }
    crate::theme::set_size(style.font_size);
}

/// Starts a session and the thread that forwards its batches.
fn start(
    shared: &Arc<Shared>,
    argv: Vec<String>,
    cwd: Option<String>,
    size: Size,
    scrollback: usize,
    style: &Style,
    integrate: bool,
) -> io::Result<Arc<Session>> {
    let (wake_tx, wake_rx) = sync_channel::<()>(1);
    let wake: rune::Waker = Arc::new(move || {
        let _ = wake_tx.try_send(());
    });
    let handle = {
        let _guard = shared.spawning.lock_or_recover();
        restyle(style);
        crate::shell::ENABLED.store(integrate, Ordering::Relaxed);
        let dir = cwd.as_deref().map(Path::new).filter(|d| d.is_dir());
        term::spawn(&argv, dir, size.cols, size.rows, scrollback, wake)?
    };
    handle.resize(size.cols, size.rows, size.scale);
    let id = shared.next_session.fetch_add(1, Ordering::AcqRel) + 1;
    let title = argv
        .last()
        .cloned()
        .or_else(|| std::env::var("SHELL").ok())
        .unwrap_or_else(|| "shell".into());
    let session = Arc::new(Session {
        id,
        pid: handle.pid,
        handle: Mutex::new(handle),
        client: Mutex::new(None),
        title: Mutex::new(title),
        cwd,
    });
    shared.sessions.lock_or_recover().insert(id, session.clone());
    let (shared, s) = (shared.clone(), session.clone());
    std::thread::Builder::new()
        .name("mux-session".into())
        .spawn(move || forward(&shared, &s, &wake_rx))?;
    Ok(session)
}

/// Takes each batch the session's terminal publishes and sends it to the attached stream, or
/// drops it while none is; ends the session when its shell exits.
fn forward(shared: &Shared, s: &Session, wake: &std::sync::mpsc::Receiver<()>) {
    // The terminal wakes this thread for every batch and once more when its shell exits, so it
    // sleeps until then rather than looking every so often.
    while wake.recv().is_ok() {
        let (batches, tracking, scrollable, exited) = {
            let handle = s.handle.lock_or_recover();
            let mut batches = Vec::new();
            while let Some(b) = handle.try_recv() {
                batches.push(b);
            }
            (
                batches,
                handle.mouse_tracking(),
                handle.scrollable(),
                handle.exited.load(Ordering::Acquire),
            )
        };
        for batch in batches {
            if let Some(Signal::Title(t)) = batch.signals.iter().rev().find(|s| matches!(s, Signal::Title(_))) {
                *s.title.lock_or_recover() = t.clone();
            }
            let msg = ServerMsg::Batch {
                batch: Box::new(batch),
                mouse_tracking: tracking,
                scrollable,
            };
            let mut client = s.client.lock_or_recover();
            if let Some((_, stream)) = client.as_mut()
                && proto::send_server(stream, &msg).is_err()
            {
                *client = None;
            }
        }
        if exited {
            break;
        }
    }
    shared.sessions.lock_or_recover().remove(&s.id);
    shared.left();
    let mut client = s.client.lock_or_recover();
    if let Some((_, stream)) = client.as_mut() {
        let _ = proto::send_server(stream, &ServerMsg::Exited);
        let _ = stream.shutdown(std::net::Shutdown::Both);
    }
    *client = None;
}

/// Attaches `stream` to `s`, taking it over from any other stream, and serves its requests until
/// it closes (a detach) or kills the session.
fn attached(shared: &Shared, s: &Arc<Session>, stream: UnixStream) -> io::Result<()> {
    let conn = shared.next_conn.fetch_add(1, Ordering::AcqRel);
    let mut reader = stream.try_clone()?;
    {
        let mut client = s.client.lock_or_recover();
        if let Some((_, old)) = client.take() {
            let _ = old.shutdown(std::net::Shutdown::Both);
        }
        let mut writer = stream;
        proto::send_server(&mut writer, &ServerMsg::Attached { id: s.id, pid: s.pid })?;
        *client = Some((conn, writer));
    }
    s.handle.lock_or_recover().repaint();
    let result = serve_stream(s, conn, &mut reader);
    let mut client = s.client.lock_or_recover();
    if client.as_ref().is_some_and(|(c, _)| *c == conn) {
        *client = None;
    }
    result
}

fn serve_stream(s: &Session, conn: u64, reader: &mut UnixStream) -> io::Result<()> {
    loop {
        let msg = proto::recv_client(reader)?;
        let handle = s.handle.lock_or_recover();
        match msg {
            ClientMsg::Resize(size) => handle.resize(size.cols, size.rows, size.scale),
            ClientMsg::Key(k) => handle.key(k),
            ClientMsg::Text(t) => handle.text(t),
            ClientMsg::Paste(t) => handle.paste(t),
            ClientMsg::Mouse(m) => handle.mouse(m),
            ClientMsg::Wheel(w) => handle.wheel(w),
            ClientMsg::Scroll(sc) => handle.scroll(sc),
            ClientMsg::Find(f) => handle.find(f),
            ClientMsg::Repaint => handle.repaint(),
            ClientMsg::Clear => handle.clear(),
            ClientMsg::Rerun(id) => handle.rerun(id),
            ClientMsg::SetStyle(style) => restyle(&style),
            ClientMsg::Read { req, what, id } => {
                let (tx, rx) = channel();
                handle.send(ToVt::Read(what, id, tx));
                drop(handle);
                let text = rx.recv_timeout(Duration::from_millis(250)).ok().flatten();
                s.send_to(conn, &ServerMsg::ReadReply { req, text });
            }
            ClientMsg::Ping(n) => {
                drop(handle);
                s.send_to(conn, &ServerMsg::Pong(n));
            }
            ClientMsg::Kill => {
                handle.send(ToVt::Kill);
                return Ok(());
            }
            _ => return Err(io::Error::new(io::ErrorKind::InvalidData, "unexpected request")),
        }
    }
}

/// Serves `listener` on this thread for the rest of a test run.
#[cfg(test)]
pub fn serve(listener: UnixListener) {
    serve_with(listener, None::<(Duration, fn())>, Arc::new(Shared::default()));
}

/// [`serve`], calling `leave` once idle for that long.
#[cfg(test)]
pub(super) fn serve_until_idle(listener: UnixListener, idle: Duration, leave: impl Fn() + Send + 'static) {
    serve_with(listener, Some((idle, leave)), Arc::new(Shared::default()));
}

/// Serves `listener` after a thread panicked while holding the session list, as a panic in any
/// connection would leave it.
#[cfg(test)]
pub(super) fn serve_poisoned(listener: UnixListener) {
    let shared = Arc::new(Shared::default());
    let held = shared.clone();
    let _ = std::thread::spawn(move || {
        let _sessions = held.sessions.lock();
        panic!("a connection panicked");
    })
    .join();
    assert!(shared.sessions.is_poisoned());
    serve_with(listener, None::<(Duration, fn())>, shared);
}
