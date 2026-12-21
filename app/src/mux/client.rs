//! The app's side of the session server: starting it, listing and killing its sessions, and
//! turning a session's stream into a `vt::Handle` the panes use as they use a local one.

use std::collections::HashMap;
use std::io;
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use rune::Waker;

use super::proto::{self, ClientMsg, Info, ServerMsg, Size, Style};
use crate::lock::LockExt;
use crate::term::{Delivery, Handle, LONGEST, Parts, START, Sent, ToVt};

/// How long to wait for a server just started to answer.
const START_WAIT: Duration = Duration::from_secs(3);

fn other(msg: impl Into<String>) -> io::Error {
    io::Error::other(msg.into())
}

/// Connects to the server at `path` and shakes hands; fails when it speaks another protocol.
pub fn connect(path: &Path) -> io::Result<UnixStream> {
    greet(UnixStream::connect(path)?)
}

/// Shakes hands on `stream`.
fn greet(mut stream: UnixStream) -> io::Result<UnixStream> {
    proto::send_client(
        &mut stream,
        &ClientMsg::Hello {
            protocol: proto::PROTOCOL,
            build: super::build(),
        },
    )?;
    match proto::recv_server(&mut stream)? {
        ServerMsg::Welcome { protocol, .. } if protocol == proto::PROTOCOL => Ok(stream),
        ServerMsg::Welcome { protocol, .. } => Err(other(format!(
            "the session server speaks protocol {protocol}, this app {}",
            proto::PROTOCOL
        ))),
        other_msg => Err(other(format!("unexpected answer {other_msg:?}"))),
    }
}

/// Makes sure a server answers at `path`, starting one (this executable as `mux-server`, in
/// its own process group so it outlives the app) when none does.
pub fn ensure_server(path: &Path) -> io::Result<()> {
    if connect(path).is_ok() {
        return Ok(());
    }
    if let Some(dir) = path.parent() {
        super::secure_dir(dir)?;
    }
    let exe = std::env::current_exe()?;
    let mut server = std::process::Command::new(exe)
        .arg(super::SUBCOMMAND)
        .arg(path)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .process_group(0)
        .spawn()?;
    let start = Instant::now();
    let answer = loop {
        match connect(path) {
            Ok(_) => break Ok(()),
            Err(e) if start.elapsed() > START_WAIT => break Err(e),
            Err(_) => {}
        }
        // A server that could not start is not waited for.
        if let Ok(Some(status)) = server.try_wait()
            && !status.success()
        {
            break Err(other(format!("the session server ended ({status})")));
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    // Sleeps until the server exits, so one that left idle does not stay behind as a zombie.
    let _ = std::thread::Builder::new()
        .name("mux-reaper".into())
        .spawn(move || server.wait());
    answer
}

/// Every session the server keeps.
pub fn list(path: &Path) -> io::Result<Vec<Info>> {
    let mut stream = connect(path)?;
    proto::send_client(&mut stream, &ClientMsg::List)?;
    match proto::recv_server(&mut stream)? {
        ServerMsg::Sessions(list) => Ok(list),
        m => Err(other(format!("unexpected answer {m:?}"))),
    }
}

/// Ends session `id`.
pub fn kill(path: &Path, id: u64) -> io::Result<()> {
    let mut stream = connect(path)?;
    proto::send_client(&mut stream, &ClientMsg::KillSession(id))?;
    proto::recv_server(&mut stream).map(drop)
}

/// Has the server paste into the agent of session `id`, on a connection of its own. A server
/// from before this could be asked closes that connection at a request it does not know and
/// leaves the session alone; there is then no safe way to paste, and nothing else is tried.
pub(super) fn deliver(path: &Path, id: u64, to: &Delivery) -> Sent {
    let ask = || -> io::Result<UnixStream> {
        let stream = UnixStream::connect(path)?;
        stream.set_read_timeout(Some(START + LONGEST + Duration::from_secs(3)))?;
        stream.set_write_timeout(Some(START))?;
        greet(stream)
    };
    let Ok(mut stream) = ask() else {
        return Sent::Unconfirmed;
    };
    let until = to.until.duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default();
    let msg = ClientMsg::Deliver {
        id,
        text: to.text.clone(),
        agent: to.agent.clone(),
        leader: to.leader,
        until: until.as_millis() as u64,
    };
    match proto::send_client(&mut stream, &msg).and_then(|()| proto::recv_server(&mut stream)) {
        Ok(ServerMsg::Delivered(sent)) => sent,
        Err(e)
            if matches!(
                e.kind(),
                io::ErrorKind::UnexpectedEof | io::ErrorKind::ConnectionReset | io::ErrorKind::BrokenPipe
            ) =>
        {
            Sent::OldServer
        }
        _ => Sent::Unconfirmed,
    }
}

/// The theme and font size in use, which the server colors and sizes rows with.
pub fn style() -> Style {
    Style {
        theme: crate::theme::theme().variant_key(crate::theme::light()),
        font_size: crate::theme::size(),
    }
}

/// Starts `argv` (the login shell when empty) in `cwd` in a new session and attaches to it.
pub fn spawn(
    path: &Path,
    argv: &[String],
    cwd: Option<&Path>,
    size: Size,
    scrollback: usize,
    wake: Waker,
) -> io::Result<Handle> {
    let cwd = crate::term::start_dir(cwd, crate::paths::home()).map(|p| p.to_string_lossy().into_owned());
    let msg = ClientMsg::Spawn {
        argv: argv.to_vec(),
        cwd,
        size,
        scrollback: scrollback as u64,
        style: style(),
        integrate: crate::shell::ENABLED.load(Ordering::Relaxed),
    };
    open(path, &msg, wake)
}

/// Attaches to session `id`, which sends every row again.
pub fn attach(path: &Path, id: u64, size: Size, wake: Waker) -> io::Result<Handle> {
    open(
        path,
        &ClientMsg::Attach {
            id,
            size,
            style: style(),
        },
        wake,
    )
}

fn open(path: &Path, msg: &ClientMsg, wake: Waker) -> io::Result<Handle> {
    let mut stream = connect(path)?;
    proto::send_client(&mut stream, msg)?;
    let (session, pid) = match proto::recv_server(&mut stream)? {
        ServerMsg::Attached { id, pid } => (id, pid),
        ServerMsg::Error(e) => return Err(other(e)),
        m => return Err(other(format!("unexpected answer {m:?}"))),
    };
    Ok(stream_handle(path, stream, session, pid, wake))
}

/// Requests waiting for their answer, by number.
type Pending = Arc<Mutex<HashMap<u32, Sender<Option<String>>>>>;

/// A handle whose requests go out on `stream` from a writer thread and whose batches come in
/// on a reader thread.
fn stream_handle(path: &Path, stream: UnixStream, session: u64, pid: Option<u32>, wake: Waker) -> Handle {
    let (batch_tx, batches) = channel();
    let (control, control_rx) = channel();
    let exited = Arc::new(AtomicBool::new(false));
    let last_output = Arc::new(Mutex::new(None));
    let mouse_tracking = Arc::new(AtomicBool::new(false));
    let scrollable = Arc::new(AtomicBool::new(true));
    let pending: Pending = Arc::default();
    let handle = Handle::from_parts(Parts {
        batches,
        control,
        exited: exited.clone(),
        last_output: last_output.clone(),
        mouse_tracking: mouse_tracking.clone(),
        scrollable: scrollable.clone(),
        pid,
        session,
    });
    let Ok(mut reader) = stream.try_clone() else {
        exited.store(true, Ordering::Release);
        return handle;
    };
    let server = path.to_path_buf();
    let (writer_pending, writer_wake) = (pending.clone(), wake.clone());
    let _ = std::thread::Builder::new()
        .name("mux-writer".into())
        .spawn(move || write_loop(&server, session, stream, &control_rx, &writer_pending, &writer_wake));
    let _ = std::thread::Builder::new().name("mux-reader".into()).spawn(move || {
        while let Ok(msg) = proto::recv_server(&mut reader) {
            match msg {
                ServerMsg::Batch {
                    batch,
                    mouse_tracking: tracking,
                    scrollable: scrolls,
                } => {
                    mouse_tracking.store(tracking, Ordering::Release);
                    scrollable.store(scrolls, Ordering::Release);
                    *last_output.lock_or_recover() = Some(Instant::now());
                    if batch_tx.send(*batch).is_err() {
                        return;
                    }
                    wake();
                }
                ServerMsg::ReadReply { req, text } => {
                    if let Some(reply) = pending.lock_or_recover().remove(&req) {
                        let _ = reply.send(text);
                    }
                }
                ServerMsg::Exited => break,
                _ => {}
            }
        }
        // The shell ended, or the server went away with it.
        exited.store(true, Ordering::Release);
        wake();
    });
    handle
}

/// Sends the handle's requests until it is dropped (closing the stream: a detach) or asks for
/// a kill.
fn write_loop(
    path: &Path,
    session: u64,
    mut stream: UnixStream,
    control: &Receiver<ToVt>,
    pending: &Pending,
    wake: &Waker,
) {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    while let Ok(msg) = control.recv() {
        let out = match msg {
            ToVt::Resize(cols, rows, scale) => ClientMsg::Resize(Size { cols, rows, scale }),
            ToVt::Key(k) => ClientMsg::Key(k),
            ToVt::Text(t) => ClientMsg::Text(t),
            ToVt::Paste(t) => ClientMsg::Paste(t),
            ToVt::Deliver(to) => {
                let _ = to.reply.send(deliver(path, session, &to));
                wake();
                continue;
            }
            ToVt::Mouse(m) => ClientMsg::Mouse(m),
            ToVt::Wheel(w) => ClientMsg::Wheel(w),
            ToVt::Scroll(s) => ClientMsg::Scroll(s),
            ToVt::Find(f) => ClientMsg::Find(f),
            ToVt::Repaint => {
                if proto::send_client(&mut stream, &ClientMsg::SetStyle(style())).is_err() {
                    break;
                }
                ClientMsg::Repaint
            }
            ToVt::Clear => ClientMsg::Clear,
            ToVt::Rerun(id) => ClientMsg::Rerun(id),
            ToVt::Read(what, id, reply) => {
                let req = NEXT.fetch_add(1, Ordering::Relaxed);
                pending.lock_or_recover().insert(req, reply);
                ClientMsg::Read { req, what, id }
            }
            ToVt::Kill => {
                let _ = proto::send_client(&mut stream, &ClientMsg::Kill);
                break;
            }
            // Only a local terminal's PTY reader sends these.
            ToVt::Output(_) | ToVt::Eof => continue,
        };
        if proto::send_client(&mut stream, &out).is_err() {
            break;
        }
    }
    let _ = stream.shutdown(std::net::Shutdown::Both);
}

/// The socket a test server listens on: a fresh folder under the temporary one.
#[cfg(test)]
pub fn test_socket(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("terminal-mux-test-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir.join("mux.sock")
}
