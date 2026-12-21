use super::*;
use std::path::PathBuf;

#[test]
fn agents_are_found_by_name_path_or_wrapper_args() {
    assert_eq!(agent_of("claude --resume"), Some("claude"));
    assert_eq!(agent_of("-claude"), Some("claude"));
    assert_eq!(
        agent_of("/Users/me/.local/share/claude/versions/2.1.326"),
        Some("claude")
    );
    assert_eq!(
        agent_of("node /opt/homebrew/lib/node_modules/@openai/codex/bin/codex.js"),
        Some("codex")
    );
    assert_eq!(agent_of("bun /Users/me/.bun/bin/opencode"), Some("opencode"));
    assert_eq!(agent_of("/usr/local/bin/cursor-agent"), Some("cursor-agent"));
    assert_eq!(agent_of("python3 -m aider"), Some("aider"));
    assert_eq!(agent_of("nvim pi.md"), None);
    assert_eq!(agent_of("cargo build"), None);
    assert_eq!(agent_of("vim notes claude.md other words beyond"), None);
}

#[test]
fn an_agent_itself_is_not_a_program_that_names_one() {
    let itself = |command: &str| agent_itself(&command.split_whitespace().collect::<Vec<_>>());
    for (command, agent) in [
        ("claude --resume", "claude"),
        ("/Users/me/.local/share/claude/versions/2.1.326", "claude"),
        (
            "node /opt/homebrew/lib/node_modules/@openai/codex/bin/codex.js",
            "codex",
        ),
        ("node --no-warnings /opt/homebrew/bin/gemini", "gemini"),
        ("/opt/homebrew/bin/python3.13 -m aider", "aider"),
        (
            "/opt/Python.app/Contents/MacOS/Python /Users/me/.local/bin/aider",
            "aider",
        ),
        ("/bin/bash /usr/local/bin/claude", "claude"),
    ] {
        assert_eq!(itself(command), Some(agent), "{command}");
    }
    for command in [
        "ssh pi",
        "ssh box claude",
        "tmux attach -t claude",
        "vim claude",
        "less /Users/me/.claude/settings.json",
        "caffeinate claude",
        "-zsh",
        "bash",
        "bash --rcfile /Users/pi/rc",
        "zsh /Users/pi/build.sh",
    ] {
        assert_eq!(itself(command), None, "{command}");
    }
    assert_eq!(agent_itself(&[""; 0]), None);
}

#[test]
fn the_same_agent_started_again_is_another_run() {
    let at = |pid| Place {
        process: Some(Process { pid, started: 7 }),
        ..place(Some("claude"))
    };
    let mut t = Tracker::default();
    let start = Instant::now();
    t.update(&at(10), false, start);
    let first = t.activity().run.clone().unwrap();
    assert_eq!(first.process.map(|p| p.pid), Some(10));
    let mut moved = at(10);
    moved.cwd = None;
    t.update(&moved, false, start + Duration::from_secs(2));
    assert_eq!(t.activity().run.as_ref().unwrap().started, first.started);
    t.update(&at(11), false, start + Duration::from_secs(4));
    let second = t.activity().run.as_ref().unwrap();
    assert_eq!(second.process.map(|p| p.pid), Some(11));
    assert_ne!(second.started, first.started);
}

#[test]
fn task_titles_drop_the_glyph_and_skip_names_and_paths() {
    assert_eq!(
        task_title("✳ Fix login bug", "claude").as_deref(),
        Some("Fix login bug")
    );
    assert_eq!(
        task_title("⠐ Fix login bug", "claude").as_deref(),
        Some("Fix login bug")
    );
    assert_eq!(
        task_title("Refactor (part 2)", "codex").as_deref(),
        Some("Refactor (part 2)")
    );
    assert_eq!(task_title("✳ Claude Code", "claude"), None);
    assert_eq!(task_title("~/Codes/terminal", "claude"), None);
    assert_eq!(task_title("", "claude"), None);
}

fn place(program: Option<&str>) -> Place {
    Place {
        cwd: Some(PathBuf::from("/Users/me/Codes/terminal")),
        program: program.map(|p| p.split_whitespace().next().unwrap().to_string()),
        command: program.map(Into::into),
        ..Place::default()
    }
}

#[test]
fn a_long_command_from_the_probe_notifies_when_it_ends_in_the_background() {
    let mut t = Tracker::default();
    let start = Instant::now();
    assert!(t.update(&place(Some("cargo build")), true, start).is_empty());
    assert!(t.activity().running);
    let out = t.update(&place(None), false, start + Duration::from_secs(12));
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].reason, Reason::Finished(None));
    assert_eq!(out[0].title, "cargo");
    assert_eq!(out[0].folder.as_deref(), Some("terminal"));
    assert!(!t.activity().running);
    assert!(t.activity().unseen_output);
    t.update(&place(None), true, start + Duration::from_secs(13));
    assert!(!t.activity().unseen_output, "focusing the tab clears it");
}

#[test]
fn a_short_command_does_not_notify() {
    let mut t = Tracker::default();
    let start = Instant::now();
    t.update(&place(Some("ls")), false, start);
    assert!(t.update(&place(None), false, start + Duration::from_secs(2)).is_empty());
    assert!(t.activity().unseen_output);
}

#[test]
fn the_long_command_threshold_follows_the_setting() {
    let start = Instant::now();
    let run = |long: u64, secs: u64| {
        let mut t = Tracker::default();
        t.set_long(Duration::from_secs(long));
        t.update(&place(Some("cargo test")), false, start);
        t.update(&place(None), false, start + Duration::from_secs(secs))
    };
    assert!(run(30, 12).is_empty(), "under 30 s stays quiet");
    let out = run(5, 6);
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].took, Some(Duration::from_secs(6)));
}

#[test]
fn a_long_failure_notifies_with_its_exit_and_time() {
    let mut t = Tracker::default();
    let start = Instant::now();
    t.queue(vec![Signal::CommandStart]);
    t.update(&place(Some("cargo")), false, start);
    t.queue(vec![Signal::CommandEnd(Some(101))]);
    let out = t.update(&place(None), false, start + Duration::from_secs(15));
    assert_eq!(out[0].reason, Reason::Finished(Some(101)));
    assert_eq!(out[0].took, Some(Duration::from_secs(15)));
    t.queue(vec![Signal::CommandStart]);
    t.update(&place(None), false, start + Duration::from_secs(16));
    t.queue(vec![Signal::CommandEnd(Some(1))]);
    let out = t.update(&place(None), false, start + Duration::from_secs(17));
    assert!(out.is_empty(), "a quick failure stays quiet");
    assert_eq!(t.activity().failed.as_ref().map(|f| f.exit), Some(1));
}

#[test]
fn an_agent_that_ran_long_notifies_when_it_leaves() {
    let mut t = Tracker::default();
    let start = Instant::now();
    t.update(&place(Some("claude")), false, start);
    let out = t.update(&place(None), false, start + Duration::from_secs(60));
    assert_eq!(out.len(), 1);
    assert_eq!((out[0].reason, out[0].title.as_str()), (Reason::AgentDone, "claude"));
    assert_eq!(out[0].took, Some(Duration::from_secs(60)));
    t.update(&place(Some("claude")), false, start + Duration::from_secs(61));
    assert!(
        t.update(&place(None), false, start + Duration::from_secs(62))
            .is_empty()
    );
}

#[test]
fn prompt_marks_decide_running_and_carry_the_exit_status() {
    let mut t = Tracker::default();
    let start = Instant::now();
    t.queue(vec![Signal::CommandStart]);
    t.update(&place(None), false, start);
    assert!(t.activity().running, "marks run even before the probe sees the program");
    t.update(&place(Some("make")), false, start + Duration::from_secs(4));
    t.update(&place(None), false, start + Duration::from_secs(6));
    assert!(t.activity().running, "the probe no longer ends a marked command");
    t.queue(vec![Signal::CommandEnd(Some(2)), Signal::Prompt]);
    let out = t.update(&place(None), false, start + Duration::from_secs(20));
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].reason, Reason::Finished(Some(2)));
    assert_eq!(out[0].title, "make");
    assert_eq!(t.activity().last_exit, Some(2));
    assert!(!t.activity().running);
}

#[test]
fn an_agent_ringing_the_bell_waits_until_the_tab_is_seen() {
    let mut t = Tracker::default();
    let now = Instant::now();
    t.queue(vec![Signal::Title("✳ Fix login bug".into())]);
    t.update(&place(Some("node /usr/local/bin/claude")), true, now);
    let agent = t.activity().agent.clone().expect("claude is detected");
    assert_eq!(agent.name, "claude");
    assert_eq!(agent.title.as_deref(), Some("Fix login bug"));
    assert!(!t.activity().running, "an agent is not a running command");

    t.queue(vec![Signal::Bell]);
    let out = t.update(&place(Some("node /usr/local/bin/claude")), false, now);
    assert_eq!(out.len(), 1);
    assert_eq!((out[0].reason, out[0].title.as_str()), (Reason::Waiting, "claude"));
    assert!(t.activity().waiting);
    t.queue(vec![Signal::Bell]);
    assert!(
        t.update(&place(Some("node /usr/local/bin/claude")), false, now)
            .is_empty()
    );
    t.update(&place(Some("node /usr/local/bin/claude")), true, now);
    assert!(!t.activity().waiting);

    t.queue(vec![Signal::Title("⠂ Write tests".into())]);
    t.update(&place(Some("node /usr/local/bin/claude")), true, now);
    assert_eq!(
        t.activity().agent.as_ref().and_then(|a| a.title.as_deref()),
        Some("Write tests")
    );
    t.update(&place(None), true, now);
    assert_eq!(t.activity().agent, None);
}

#[test]
fn an_agent_notification_says_why_it_waits_until_seen() {
    let mut t = Tracker::default();
    let now = Instant::now();
    let claude = place(Some("claude"));
    t.update(&claude, false, now);
    t.queue(vec![Signal::Notify {
        title: String::new(),
        body: "Claude needs your permission to use Bash".into(),
    }]);
    t.update(&claude, false, now);
    assert_eq!(
        t.activity().reason.as_deref(),
        Some("Claude needs your permission to use Bash")
    );
    t.update(&claude, true, now);
    assert_eq!(t.activity().reason, None);
}

#[test]
fn a_bell_without_an_agent_flags_the_tab_but_does_not_notify() {
    let mut t = Tracker::default();
    t.queue(vec![Signal::Bell]);
    assert!(t.update(&place(None), false, Instant::now()).is_empty());
    assert!(t.activity().waiting);
}

#[test]
fn ssh_is_neither_a_command_nor_an_agent() {
    let mut t = Tracker::default();
    let mut p = place(Some("ssh web-1"));
    p.ssh = Some("web-1".into());
    t.update(&p, true, Instant::now());
    assert_eq!(t.activity().ssh_host.as_deref(), Some("web-1"));
    assert!(!t.activity().running);
}

#[test]
fn requested_notifications_fall_back_to_the_agent_name() {
    let mut t = Tracker::default();
    t.queue(vec![Signal::Notify {
        title: String::new(),
        body: "Needs your permission".into(),
    }]);
    let out = t.update(&place(Some("codex")), true, Instant::now());
    assert_eq!(out[0].reason, Reason::Requested);
    assert_eq!(out[0].title, "codex");
    assert_eq!(out[0].body.as_deref(), Some("Needs your permission"));
}

#[test]
fn the_scanner_reads_marks_and_kitty_notifications_across_reads() {
    let mut s = OscScanner::default();
    let mut out = Vec::new();
    s.feed(b"\x1b]133;A\x07$ ls\r\n\x1b]13", &mut out);
    s.feed(b"3;C\x1b\\files\x1b]133;D;1\x07", &mut out);
    s.feed(b"\x1b]99;i=1:d=0;Build\x1b\\\x1b]99;i=1:p=body;done\x1b\\", &mut out);
    s.feed(b"\x1b]0;title\x07\x1b[1m", &mut out);
    assert_eq!(
        out,
        vec![
            Signal::Prompt,
            Signal::CommandStart,
            Signal::CommandEnd(Some(1)),
            Signal::Notify {
                title: "Build".into(),
                body: "done".into()
            },
        ]
    );
}

#[test]
fn the_scanner_reads_the_same_byte_by_byte_and_skips_oversized_payloads() {
    let mut stream = b"\x1b[1mbold\x1b[0m \x1b\x1b]133;A\x07".to_vec();
    stream.extend(b"\x1b]133;");
    stream.extend(std::iter::repeat_n(b'x', 5000));
    stream.extend(b"\x07\x1b]133;C\x1b\\out\x1b]133;D;0\x07");
    let mut whole = Vec::new();
    OscScanner::default().feed(&stream, &mut whole);
    let (mut s, mut split) = (OscScanner::default(), Vec::new());
    for b in &stream {
        s.feed(std::slice::from_ref(b), &mut split);
    }
    let want = vec![Signal::Prompt, Signal::CommandStart, Signal::CommandEnd(Some(0))];
    assert_eq!((whole, split), (want.clone(), want));
}

fn state(t: &Tracker) -> Option<(AgentState, bool, bool)> {
    t.activity().run.as_ref().map(|r| (r.state, r.ended, r.unseen))
}

#[test]
fn an_agent_works_while_it_writes_and_finishes_once_quiet() {
    let mut t = Tracker::default();
    let start = Instant::now();
    let at = |s| start + Duration::from_secs(s);
    t.update(&place(Some("claude")), false, start);
    assert_eq!(state(&t), Some((AgentState::Working, false, false)));
    // Its start-up drawing alone does not count as work.
    t.output(Some(at(1)));
    assert!(t.update(&place(Some("claude")), false, at(30)).is_empty());
    assert_eq!(state(&t).unwrap().0, AgentState::Working);
    // Work, then quiet: finished, notified once, flagged until seen.
    t.output(Some(at(40)));
    assert!(t.update(&place(Some("claude")), false, at(50)).is_empty());
    let out = t.update(&place(Some("claude")), false, at(55));
    assert_eq!(out.len(), 1);
    assert_eq!(
        (out[0].reason, out[0].took),
        (Reason::AgentDone, Some(Duration::from_secs(55)))
    );
    assert_eq!(state(&t), Some((AgentState::Finished, false, true)));
    assert!(t.update(&place(Some("claude")), false, at(80)).is_empty());
    // Seen: the dot goes, the agent stays.
    t.update(&place(Some("claude")), true, at(81));
    assert_eq!(state(&t), Some((AgentState::Finished, false, false)));
    // Output again: it works again.
    t.output(Some(at(90)));
    t.update(&place(Some("claude")), false, at(91));
    assert_eq!(state(&t).unwrap().0, AgentState::Working);
    // Leaving after a quiet finish that notified does not notify twice.
    t.update(&place(Some("claude")), false, at(120));
    let out = t.update(&place(None), false, at(121));
    assert!(out.is_empty(), "{out:?}");
    assert_eq!(state(&t), Some((AgentState::Finished, true, true)));
    // Visiting the tab clears an ended run.
    t.update(&place(None), true, at(122));
    assert_eq!(state(&t), None);
}

#[test]
fn a_bell_makes_the_agent_wait_until_it_writes_again() {
    let mut t = Tracker::default();
    let start = Instant::now();
    let at = |s| start + Duration::from_secs(s);
    t.update(&place(Some("codex")), false, start);
    t.output(Some(at(10)));
    t.queue(vec![Signal::Bell]);
    let out = t.update(&place(Some("codex")), false, at(11));
    assert_eq!(out[0].reason, Reason::Waiting);
    assert_eq!(state(&t).unwrap().0, AgentState::Waiting);
    // Its prompt still drawing just after the bell keeps it waiting; quiet does not finish it.
    t.output(Some(at(12)));
    t.update(&place(Some("codex")), false, at(60));
    assert_eq!(state(&t).unwrap().0, AgentState::Waiting);
    t.output(Some(at(70)));
    t.update(&place(Some("codex")), true, at(71));
    assert_eq!(state(&t).unwrap().0, AgentState::Working);
}

#[test]
fn an_agent_exiting_non_zero_fails_and_notifies_once() {
    let mut t = Tracker::default();
    let start = Instant::now();
    let at = |s| start + Duration::from_secs(s);
    t.queue(vec![Signal::CommandStart]);
    t.update(&place(Some("aider")), false, start);
    t.queue(vec![Signal::CommandEnd(Some(2))]);
    let out = t.update(&place(Some("aider")), false, at(3));
    assert_eq!(out.len(), 1, "{out:?}");
    assert_eq!(
        (out[0].reason, out[0].title.as_str()),
        (Reason::Finished(Some(2)), "aider")
    );
    assert_eq!(state(&t), Some((AgentState::Failed(2), true, true)));
    assert!(t.update(&place(None), false, at(4)).is_empty());
    assert_eq!(state(&t).unwrap().0, AgentState::Failed(2));
}

#[test]
fn a_late_exit_status_turns_a_finished_run_failed() {
    let mut t = Tracker::default();
    let start = Instant::now();
    let at = |s| start + Duration::from_secs(s);
    t.queue(vec![Signal::CommandStart]);
    t.update(&place(Some("gemini")), false, start);
    t.update(&place(None), false, at(2));
    assert_eq!(state(&t).unwrap().0, AgentState::Finished);
    t.queue(vec![Signal::CommandEnd(Some(1))]);
    let out = t.update(&place(None), false, at(3));
    assert_eq!(out.len(), 1);
    assert_eq!(state(&t).unwrap().0, AgentState::Failed(1));
}

#[test]
fn agent_times_read_short() {
    assert_eq!(short(Duration::from_secs(45)), "45s");
    assert_eq!(short(Duration::from_secs(12 * 60 + 9)), "12m");
    assert_eq!(short(Duration::from_secs(3900)), "1h 05m");
}
