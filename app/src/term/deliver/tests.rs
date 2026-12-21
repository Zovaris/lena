use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Instant;

use super::*;
use crate::term::{Handle, Scroll, spawn};

/// A shell without bracketed paste, where a line that arrives runs, with stand-ins for an agent
/// to start in it.
pub(crate) struct Bench {
    pub dir: PathBuf,
    pub term: Handle,
    seen: String,
}

impl Bench {
    /// The shell every bench runs.
    pub fn argv() -> Vec<String> {
        ["/bin/bash", "--norc", "--noprofile", "-i"].map(String::from).to_vec()
    }

    pub fn local() -> Self {
        Self::on(spawn(&Self::argv(), None, 60, 6, 100, Arc::new(|| {})).unwrap())
    }

    pub fn on(term: Handle) -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("lena-deliver-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut bench = Bench {
            dir,
            term,
            seen: String::new(),
        };
        bench.shell_answers();
        bench
    }

    /// Runs `body` from a script called `name`, in raw mode with bracketed paste on, and returns
    /// the process that leads it once it is up.
    pub fn start(&mut self, name: &str, body: &str) -> Process {
        self.start_in(name, "stty raw -echo; printf '\\033[?2004h'", body)
    }

    pub fn start_in(&mut self, name: &str, modes: &str, body: &str) -> Process {
        let script = self.dir.join(name);
        let up = format!("cd '{}'\n{modes}\necho $$ > pid\necho up$$.\n", self.dir.display());
        std::fs::write(&script, format!("{up}{body}\n")).unwrap();
        let _ = std::fs::remove_file(self.dir.join("pid"));
        self.term.text(format!("/bin/bash '{}'\r", script.display()));
        let mut pid = 0;
        self.until("the program to start", |b| {
            pid = b.read("pid").trim().parse().unwrap_or(0);
            pid != 0 && b.seen.contains(&format!("up{pid}."))
        });
        Process::of(pid).unwrap()
    }

    pub fn read(&self, file: &str) -> String {
        std::fs::read_to_string(self.dir.join(file)).unwrap_or_default()
    }

    /// Lines that leave a file behind if a shell runs any of them.
    pub fn harmful(&self, lines: usize) -> String {
        format!("touch {}\n", self.dir.join("ran").display()).repeat(lines)
    }

    pub fn ran(&self) -> bool {
        self.dir.join("ran").exists()
    }

    pub fn deliver(&self, text: String, leader: Process) -> Sent {
        self.term
            .deliver(text, "claude".into(), leader)
            .recv_timeout(Duration::from_secs(20))
            .expect("an answer")
    }

    pub fn until(&mut self, what: &str, mut f: impl FnMut(&mut Self) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            while let Some(batch) = self.term.try_recv() {
                for row in batch.changed {
                    self.seen.push_str(row.text.trim_end());
                    self.seen.push('\n');
                }
            }
            if f(self) {
                return;
            }
            assert!(Instant::now() < deadline, "waited for {what}; seen: {}", self.seen);
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// Waits until the shell has run a command, and so everything that reached it before.
    pub fn shell_answers(&mut self) {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let mut asked = None;
        self.until("the shell", |b| {
            if asked.is_none_or(|at: Instant| at.elapsed() > Duration::from_secs(1)) {
                // Not answered: Ctrl+C ends an unfinished quote.
                let first = if asked.is_some() { "\x03" } else { "" };
                // Ctrl+U drops what is left on the line: pressing Return would run it.
                b.term.text(format!("{first}\x15echo shell$((0+{n})).\r"));
                asked = Some(Instant::now());
            }
            b.seen.contains(&format!("shell{n}."))
        });
    }
}

impl Drop for Bench {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn kill(group: Process) {
    let group = format!("-{}", group.pid);
    let status = std::process::Command::new("/bin/kill")
        .args(["-9", "--", &group])
        .status();
    assert!(status.unwrap().success());
}

/// Reads all it is sent, then says it ended.
const READS: &str = "cat > got";

/// The agent gets a text many times what the terminal holds unread, whole and in its brackets.
pub(crate) fn whole_text_reaches_the_agent(mut b: Bench) {
    let leader = b.start("claude", READS);
    b.term.scroll(Scroll::Lines(-1));
    let text = b.harmful(400);
    assert_eq!(b.deliver(text.clone(), leader), Sent::Done);
    let want = format!("\x1b[200~{text}\x1b[201~");
    b.until("the text", |b| b.read("got").len() >= want.len());
    assert_eq!(b.read("got"), want);
    kill(leader);
    b.shell_answers();
    assert!(!b.ran());
}

/// The agent ended and nothing here has noticed.
pub(crate) fn an_ended_agent_gets_nothing(mut b: Bench) {
    let leader = b.start("claude", READS);
    kill(leader);
    assert_eq!(b.deliver(b.harmful(3), leader), Sent::Gone);
    b.shell_answers();
    assert_eq!(b.deliver(b.harmful(3), leader), Sent::Gone);
    b.shell_answers();
    assert!(!b.ran());
}

/// The agent ends with most of the text still to be written, and part of it unread.
pub(crate) fn an_agent_that_ends_midway_leaves_the_shell_nothing(mut b: Bench) {
    let leader = b.start("claude", "head -c 300 > got; kill -9 $$");
    assert_eq!(b.deliver(b.harmful(400), leader), Sent::Partly);
    b.shell_answers();
    assert!(!b.ran());
}

/// The agent is killed anywhere around the write, over and over.
pub(crate) fn an_agent_killed_around_the_write_leaves_the_shell_nothing(mut b: Bench, times: u64) {
    let mut told = [0; 3];
    for i in 0..times {
        let leader = b.start("claude", READS);
        let killer = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_micros(i * 7919 % 6000));
            kill(leader);
        });
        match b.deliver(b.harmful(400), leader) {
            Sent::Done => told[0] += 1,
            Sent::Partly => told[1] += 1,
            Sent::Gone => told[2] += 1,
            other => panic!("{other:?}"),
        }
        killer.join().unwrap();
        b.shell_answers();
        assert!(!b.ran(), "a line ran at try {i}");
    }
    eprintln!("done, partly, gone: {told:?}");
}

/// The shell's server cannot check: nothing is written, and the agent and its shell go on.
pub(crate) fn an_old_server_is_told_apart(mut b: Bench) {
    let leader = b.start("claude", READS);
    assert_eq!(b.deliver(b.harmful(3), leader), Sent::OldServer);
    b.term.text("typed".into());
    b.until("what is typed", |b| b.read("got") == "typed");
    kill(leader);
    b.shell_answers();
    assert!(!b.ran());
}

#[test]
fn a_line_ends_only_after_the_agent_read_it() {
    use super::macos::piece;
    assert_eq!(piece(b"ls\nrm x\n", 0), b"ls");
    assert_eq!(piece(b"\nrm x\n", 2), b"", "`ls` is still unread");
    assert_eq!(piece(b"\nrm x\n", 0), b"\nrm x");
    assert_eq!(piece(b"\n\r\n", 0), b"\n");
    assert_eq!(piece(b"\n", 0), b"\n");
    assert_eq!(piece(b"", 0), b"");
    let long = [b'x'; 1500];
    assert_eq!(piece(&long, 0).len(), 1000);
    assert_eq!(piece(&long, 990).len(), 10);
    assert_eq!(piece(&long, 1022).len(), 0);
}

#[test]
fn whole_text_local() {
    whole_text_reaches_the_agent(Bench::local());
}

#[test]
fn ended_agent_local() {
    an_ended_agent_gets_nothing(Bench::local());
}

#[test]
fn ends_midway_local() {
    an_agent_that_ends_midway_leaves_the_shell_nothing(Bench::local());
}

#[test]
fn killed_around_the_write_local() {
    an_agent_killed_around_the_write_leaves_the_shell_nothing(Bench::local(), 25);
}

/// What the checks are for: a plain paste into the same shell runs.
#[test]
fn a_plain_paste_does_run_when_the_agent_ends_midway() {
    let mut b = Bench::local();
    b.start("claude", "head -c 300 > got; kill -9 $$");
    b.term.paste(b.harmful(400));
    b.until("a line to run", |b| b.ran());
}

#[test]
fn an_agent_under_a_wrapper_is_found() {
    let mut b = Bench::local();
    let claude = b.dir.join("claude");
    let leader = b.start(
        "wrapper",
        "while [ ! -e claude ]; do sleep 0.01; done; /bin/bash ./claude",
    );
    std::fs::write(&claude, "echo in > in\ncat > got\n").unwrap();
    b.until("the agent", |b| !b.read("in").is_empty());
    assert_eq!(b.deliver("a\nb\n".into(), leader), Sent::Done);
    kill(leader);
}

#[test]
fn a_program_that_only_names_the_agent_gets_nothing() {
    let mut b = Bench::local();
    for name in ["ssh", "tmux"] {
        let leader = b.start(name, "cat > got");
        assert_eq!(b.deliver("a\nb\n".into(), leader), Sent::Unconfirmed);
        assert_eq!(b.read("got"), "");
        kill(leader);
        b.shell_answers();
    }
}

#[test]
fn an_agent_not_taking_pastes_gets_nothing() {
    let mut b = Bench::local();
    for modes in ["stty raw -echo; printf '\\033[?2004l'", "printf '\\033[?2004h'"] {
        let leader = b.start_in("claude", modes, READS);
        assert_eq!(b.deliver("a\nb\n".into(), leader), Sent::NoPaste);
        assert_eq!(b.read("got"), "");
        kill(leader);
        b.shell_answers();
    }
}

#[test]
fn text_the_agent_never_reads_is_taken_back() {
    let mut b = Bench::local();
    let leader = b.start("claude", "sleep 60");
    assert_eq!(b.deliver(b.harmful(3), leader), Sent::Partly);
    kill(leader);
    b.shell_answers();
    assert!(!b.ran());
}

#[test]
fn a_process_id_given_to_another_process_is_not_the_agent() {
    let mut b = Bench::local();
    let mut leader = b.start("claude", READS);
    leader.started += 1;
    assert_eq!(b.deliver("a\nb\n".into(), leader), Sent::Gone);
    leader.started -= 1;
    kill(leader);
}

#[test]
fn a_stopped_agent_gets_nothing() {
    let mut b = Bench::local();
    let leader = b.start("claude", "kill -STOP -- -$$; cat > got");
    b.shell_answers();
    assert!(leader.alive());
    assert_eq!(b.deliver(b.harmful(3), leader), Sent::Gone);
    b.shell_answers();
    assert!(!b.ran());
    kill(leader);
}
