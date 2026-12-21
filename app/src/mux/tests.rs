//! The server and the client together, in this process, on a temporary socket.

use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use super::proto::{self, ClientMsg, ServerMsg, Size};
use super::{client, server};
use crate::term::deliver_tests::{self as deliver, Bench};
use crate::term::{self, Handle, Scroll};

const SIZE: Size = Size {
    cols: 40,
    rows: 6,
    scale: 2.0,
};

/// A server on its own socket, serving from a background thread for the rest of the test run.
fn start_server(name: &str) -> PathBuf {
    let path = client::test_socket(name);
    let listener = server::bind(&path).unwrap();
    std::thread::spawn(move || server::serve(listener));
    path
}

/// A waker that counts on a channel, and the channel.
fn waker() -> (rune::Waker, Receiver<()>) {
    let (tx, rx) = channel();
    (
        Arc::new(move || {
            let _ = tx.send(());
        }),
        rx,
    )
}

/// The screen as text, kept up to date from `handle`'s batches.
#[derive(Default)]
struct Screen {
    rows: Vec<String>,
}

impl Screen {
    fn pump(&mut self, handle: &Handle) {
        while let Some(batch) = handle.try_recv() {
            self.rows.resize(usize::from(batch.rows), String::new());
            for row in batch.changed {
                if let Some(slot) = self.rows.get_mut(usize::from(row.y)) {
                    *slot = row.text.trim_end().to_string();
                }
            }
        }
    }

    /// Waits until a row satisfies `f`.
    fn wait(&mut self, handle: &Handle, wake: &Receiver<()>, what: &str, f: impl Fn(&str) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            self.pump(handle);
            if self.rows.iter().any(|r| f(r)) {
                return;
            }
            assert!(Instant::now() < deadline, "waited for {what}; screen: {:#?}", self.rows);
            let _ = wake.recv_timeout(Duration::from_millis(50));
        }
    }
}

fn sh() -> Vec<String> {
    vec!["/bin/sh".into()]
}

fn wait_until(what: &str, f: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !f() {
        assert!(Instant::now() < deadline, "waited for {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn detached(path: &Path, id: u64) -> bool {
    client::list(path).unwrap().iter().any(|s| s.id == id && !s.attached)
}

#[test]
fn a_session_outlives_its_window_with_its_scrollback() {
    let path = start_server("outlive");
    let (wake, woken) = waker();
    let handle = client::spawn(&path, &sh(), Some(Path::new("/")), SIZE, 1000, wake).unwrap();
    let id = handle.session.unwrap();
    assert!(handle.pid.is_some());
    let mut screen = Screen::default();
    handle.text("PS1='$ '; echo hel''lo\r".into());
    screen.wait(&handle, &woken, "the echo", |r| r == "hello");
    handle.text("i=1; while [ $i -le 60 ]; do echo line$i; i=$((i+1)); done\r".into());
    screen.wait(&handle, &woken, "the last line", |r| r == "line60");

    // Detach: the window goes, the shell stays.
    handle.detach();
    drop(handle);
    wait_until("the session to show as detached", || detached(&path, id));

    // Attach again: every row comes back, and the history is still there.
    let (wake, woken) = waker();
    let handle = client::attach(&path, id, SIZE, wake).unwrap();
    let mut screen = Screen::default();
    screen.wait(&handle, &woken, "the screen after attaching", |r| r == "line60");
    handle.scroll(Scroll::Lines(-40));
    screen.wait(&handle, &woken, "older lines from the scrollback", |r| r == "line20");
    handle.text("echo still''here\r".into());
    screen.wait(&handle, &woken, "the shell still running", |r| r == "stillhere");
    assert!(!client::list(&path).unwrap().iter().any(|s| s.id == id && !s.attached));

    // Closing the tab kills it.
    drop(handle);
    wait_until("the session to end", || {
        client::list(&path).unwrap().iter().all(|s| s.id != id)
    });
}

#[test]
fn a_second_attach_takes_the_session_over_and_exit_ends_it() {
    let path = start_server("takeover");
    let (wake, _) = waker();
    let first = client::spawn(&path, &sh(), None, SIZE, 100, wake).unwrap();
    let id = first.session.unwrap();
    let (wake, woken) = waker();
    let second = client::attach(&path, id, SIZE, wake).unwrap();
    wait_until("the first stream to close", || {
        first.exited.load(std::sync::atomic::Ordering::Acquire)
    });
    first.detach();
    drop(first);
    let mut screen = Screen::default();
    second.text("echo o''k\r".into());
    screen.wait(&second, &woken, "the echo", |r| r == "ok");
    second.text("exit\r".into());
    wait_until("the shell to exit", || {
        second.exited.load(std::sync::atomic::Ordering::Acquire)
    });
    wait_until("the session to go", || client::list(&path).unwrap().is_empty());
    assert!(
        client::attach(&path, id, SIZE, waker().0).is_err(),
        "a gone session cannot be attached"
    );
}

#[test]
fn sessions_are_killed_by_id_and_block_text_comes_back() {
    let path = start_server("kill");
    let (wake, woken) = waker();
    let handle = client::spawn(&path, &sh(), None, SIZE, 100, wake).unwrap();
    let id = handle.session.unwrap();
    let mut screen = Screen::default();
    handle.text("echo r''eady\r".into());
    screen.wait(&handle, &woken, "the shell", |r| r == "ready");
    assert_eq!(
        handle.block_text(term::BlockText::Command, None),
        None,
        "sh marks no blocks"
    );
    handle.detach();
    drop(handle);
    client::kill(&path, id).unwrap();
    wait_until("the session to end", || client::list(&path).unwrap().is_empty());
}

#[test]
fn the_socket_is_private_and_one_server_holds_it() {
    let path = start_server("private");
    let dir = path.parent().unwrap();
    let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(dir), 0o700);
    assert_eq!(mode(&path), 0o600);
    assert_eq!(
        server::bind(&path).err().map(|e| e.kind()),
        Some(std::io::ErrorKind::AddrInUse)
    );
    let (a, _b) = UnixStream::pair().unwrap();
    assert!(super::same_user(&a));

    // A stale socket file, with no server behind it, is replaced.
    let stale = client::test_socket("stale");
    drop(server::bind(&stale).unwrap());
    assert!(stale.exists());
    // A shell another test forks at this moment can briefly hold a copy of the closed
    // listener (until its exec closes it), so the socket may answer for a few milliseconds.
    let mut bound = server::bind(&stale);
    for _ in 0..50 {
        if bound.is_ok() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
        bound = server::bind(&stale);
    }
    bound.unwrap();
}

#[test]
fn a_client_of_another_protocol_is_turned_away() {
    let path = start_server("version");
    let mut stream = UnixStream::connect(&path).unwrap();
    proto::send_client(
        &mut stream,
        &ClientMsg::Hello {
            protocol: proto::PROTOCOL + 1,
            build: "future".into(),
        },
    )
    .unwrap();
    match proto::recv_server(&mut stream).unwrap() {
        ServerMsg::Welcome { protocol, .. } => assert_eq!(protocol, proto::PROTOCOL),
        m => panic!("unexpected {m:?}"),
    }
    proto::send_client(&mut stream, &ClientMsg::List).ok();
    assert!(proto::recv_server(&mut stream).is_err(), "the server hangs up");
    assert!(client::connect(&path).is_ok(), "this protocol is welcome");
}

fn median(mut v: Vec<Duration>) -> Duration {
    v.sort();
    v[v.len() / 2]
}

fn p99(mut v: Vec<Duration>) -> Duration {
    v.sort();
    v[v.len() * 99 / 100]
}

/// Types one character at a time into `cat` and times each until its echo arrives in a batch.
fn echo_times(handle: &Handle, woken: &Receiver<()>, n: usize) -> Vec<Duration> {
    let mut screen = Screen::default();
    let mut typed = String::new();
    let mut times = Vec::new();
    for i in 0..n {
        if typed.len() >= 30 {
            // Ctrl+U: the tty erases the line it echoed.
            handle.text("\x15".into());
            typed.clear();
            let deadline = Instant::now() + Duration::from_secs(10);
            while screen.rows.iter().any(|r| !r.is_empty()) {
                assert!(Instant::now() < deadline, "the line stays: {:#?}", screen.rows);
                let _ = woken.recv_timeout(Duration::from_millis(50));
                screen.pump(handle);
            }
        }
        let c = char::from(b'a' + (i % 26) as u8);
        typed.push(c);
        while woken.try_recv().is_ok() {}
        let start = Instant::now();
        handle.text(c.to_string());
        screen.wait(handle, woken, "the echo", |r| r.ends_with(typed.as_str()));
        times.push(start.elapsed());
    }
    times
}

#[test]
fn round_trips_stay_under_a_millisecond() {
    let path = start_server("latency");
    let mut stream = client::connect(&path).unwrap();
    let mut pings = Vec::new();
    for n in 0..500 {
        let start = Instant::now();
        proto::send_client(&mut stream, &ClientMsg::Ping(n)).unwrap();
        assert_eq!(proto::recv_server(&mut stream).unwrap(), ServerMsg::Pong(n));
        pings.push(start.elapsed());
    }

    let cat = vec!["/bin/cat".to_string()];
    let (wake, woken) = waker();
    let remote = client::spawn(&path, &cat, None, SIZE, 100, wake).unwrap();
    let remote_echo = echo_times(&remote, &woken, 200);
    let (wake, woken) = waker();
    let local = term::spawn(&cat, None, SIZE.cols, SIZE.rows, 100, wake).unwrap();
    let local_echo = echo_times(&local, &woken, 200);

    let (ping, remote_med, local_med) = (
        median(pings.clone()),
        median(remote_echo.clone()),
        median(local_echo.clone()),
    );
    eprintln!(
        "mux latency: ping p50 {:?} p99 {:?}; echo through the server p50 {:?} p99 {:?}; in-process p50 {:?} p99 {:?}",
        ping,
        p99(pings),
        remote_med,
        p99(remote_echo),
        local_med,
        p99(local_echo)
    );
    assert!(ping < Duration::from_millis(1), "ping {ping:?}");
    assert!(
        remote_med.saturating_sub(local_med) < Duration::from_millis(1),
        "the server adds {:?} to an echo",
        remote_med.saturating_sub(local_med)
    );
}

#[test]
fn a_panicking_thread_does_not_take_the_server_down() {
    let path = client::test_socket("poisoned");
    let listener = server::bind(&path).unwrap();
    std::thread::spawn(move || server::serve_poisoned(listener));
    let (wake, woken) = waker();
    let handle = client::spawn(&path, &sh(), None, SIZE, 100, wake).unwrap();
    let id = handle.session.unwrap();
    let mut screen = Screen::default();
    handle.text("echo a''live\r".into());
    screen.wait(&handle, &woken, "the shell", |r| r == "alive");
    assert!(client::list(&path).unwrap().iter().any(|s| s.id == id));
    handle.detach();
    drop(handle);
    client::kill(&path, id).unwrap();
    wait_until("the session to end", || client::list(&path).unwrap().is_empty());
}

#[test]
fn a_leaving_server_answers_nobody() {
    let path = client::test_socket("leaving");
    let listener = server::bind(&path).unwrap();
    let (told, answer) = channel();
    let socket = path.clone();
    std::thread::spawn(move || {
        server::serve_until_idle(listener, Duration::from_millis(50), move || {
            // A tab opens just as the server leaves.
            let mut stream = UnixStream::connect(&socket).unwrap();
            stream.set_read_timeout(Some(Duration::from_millis(300))).unwrap();
            let hello = ClientMsg::Hello {
                protocol: proto::PROTOCOL,
                build: "test".into(),
            };
            proto::send_client(&mut stream, &hello).unwrap();
            told.send(proto::recv_server(&mut stream).is_ok()).unwrap();
        });
    });
    let answered = answer
        .recv_timeout(Duration::from_secs(10))
        .expect("the idle server leaves");
    assert!(!answered, "a session given now would end with the server");
}

#[test]
fn a_server_with_a_client_does_not_leave() {
    let path = client::test_socket("staying");
    let listener = server::bind(&path).unwrap();
    let (left, leaves) = channel();
    std::thread::spawn(move || {
        server::serve_until_idle(listener, Duration::from_millis(200), move || left.send(()).unwrap());
    });
    let stream = client::connect(&path).unwrap();
    assert!(leaves.recv_timeout(Duration::from_millis(600)).is_err());
    drop(stream);
    leaves
        .recv_timeout(Duration::from_secs(10))
        .expect("it leaves once alone");
}

/// A shell to start agents in, held by the server at `path`.
fn bench(path: &Path) -> Bench {
    Bench::on(client::spawn(path, &Bench::argv(), None, SIZE, 100, waker().0).unwrap())
}

#[test]
fn whole_text_through_the_server() {
    deliver::whole_text_reaches_the_agent(bench(&start_server("deliver-whole")));
}

#[test]
fn ended_agent_through_the_server() {
    deliver::an_ended_agent_gets_nothing(bench(&start_server("deliver-ended")));
}

#[test]
fn ends_midway_through_the_server() {
    deliver::an_agent_that_ends_midway_leaves_the_shell_nothing(bench(&start_server("deliver-midway")));
}

#[test]
fn killed_around_the_write_through_the_server() {
    deliver::an_agent_killed_around_the_write_leaves_the_shell_nothing(bench(&start_server("deliver-race")), 25);
}

/// Stands between clients and the server at `path` as a server from before deliveries: it hangs
/// up at a request it does not know.
fn before_deliveries(path: &Path, name: &str) -> PathBuf {
    let old = client::test_socket(name);
    let listener = server::bind(&old).unwrap();
    let path = path.to_path_buf();
    std::thread::spawn(move || {
        for client in listener.incoming() {
            let (mut client, mut server) = (client.unwrap(), UnixStream::connect(&path).unwrap());
            let (mut replies, mut out) = (server.try_clone().unwrap(), client.try_clone().unwrap());
            std::thread::spawn(move || {
                let _ = std::io::copy(&mut replies, &mut out);
                let _ = out.shutdown(std::net::Shutdown::Both);
            });
            std::thread::spawn(move || {
                while let Ok(frame) = proto::read_frame(&mut client) {
                    let known = !matches!(ClientMsg::decode(&frame), Ok(ClientMsg::Deliver { .. }));
                    if !known || proto::write_frame(&mut server, &frame).is_err() {
                        break;
                    }
                }
                let _ = server.shutdown(std::net::Shutdown::Both);
                let _ = client.shutdown(std::net::Shutdown::Both);
            });
        }
    });
    old
}

#[test]
fn a_server_from_before_deliveries_pastes_nothing_and_keeps_its_shell() {
    let path = before_deliveries(&start_server("deliver-new"), "deliver-old");
    deliver::an_old_server_is_told_apart(bench(&path));
    let gone = client::test_socket("deliver-none");
    let to = term::Delivery {
        text: "a\n".into(),
        agent: "claude".into(),
        leader: crate::process::Process { pid: 1, started: 1 },
        until: std::time::SystemTime::now(),
        reply: channel().0,
    };
    assert_eq!(client::deliver(&gone, 1, &to), term::Sent::Unconfirmed);
}

/// Text the server could only take up after its sender gave up is not pasted.
#[test]
fn a_delivery_taken_up_too_late_is_dropped() {
    let path = start_server("deliver-late");
    let mut b = bench(&path);
    let leader = b.start("claude", "cat > got");
    let to = term::Delivery {
        text: "a\n".into(),
        agent: "claude".into(),
        leader,
        until: std::time::SystemTime::now() - Duration::from_secs(1),
        reply: channel().0,
    };
    let id = b.term.session.unwrap();
    assert_eq!(client::deliver(&path, id, &to), term::Sent::Unconfirmed);
    assert_eq!(b.read("got"), "");
    assert_eq!(client::deliver(&path, id + 99, &to), term::Sent::Gone);
}
