use super::*;

fn size() -> Size {
    Size {
        cols: 80,
        rows: 24,
        scale: 2.0,
    }
}

fn style() -> Style {
    Style {
        theme: "graphite".into(),
        font_size: 13.0,
    }
}

#[test]
fn every_request_survives_the_wire() {
    let msgs = vec![
        ClientMsg::Hello {
            protocol: PROTOCOL,
            build: "0.0.0 1".into(),
        },
        ClientMsg::List,
        ClientMsg::KillSession(7),
        ClientMsg::Spawn {
            argv: vec!["sh".into(), "-c".into(), "echo ñ".into()],
            cwd: Some("/tmp".into()),
            size: size(),
            scrollback: 10_000,
            style: style(),
            integrate: true,
        },
        ClientMsg::Attach {
            id: 3,
            size: size(),
            style: style(),
        },
        ClientMsg::Resize(size()),
        ClientMsg::Key(KeyInput {
            key: key::Key::A,
            text: Some("a".into()),
            unshifted: 'a',
            mods: key::Mods::CTRL | key::Mods::SHIFT,
        }),
        ClientMsg::Text("字".into()),
        ClientMsg::Paste("a\nb".into()),
        ClientMsg::Mouse(MouseInput {
            action: mouse::Action::Press,
            button: Some(mouse::Button::Left),
            x: 1.5,
            y: 2.5,
            mods: key::Mods::ALT,
        }),
        ClientMsg::Mouse(MouseInput {
            action: mouse::Action::Motion,
            button: None,
            x: 0.0,
            y: 0.0,
            mods: key::Mods::empty(),
        }),
        ClientMsg::Wheel(WheelInput {
            lines: -3,
            x: 1.0,
            y: 2.0,
        }),
        ClientMsg::Scroll(Scroll::Pages(-2)),
        ClientMsg::Scroll(Scroll::Failed(1)),
        ClientMsg::Find(Find::Query("x".into())),
        ClientMsg::Find(Find::Close),
        ClientMsg::Repaint,
        ClientMsg::Clear,
        ClientMsg::Read {
            req: 9,
            what: BlockText::Output,
            id: None,
        },
        ClientMsg::Rerun(Some(4)),
        ClientMsg::SetStyle(style()),
        ClientMsg::Ping(u64::MAX),
        ClientMsg::Kill,
        ClientMsg::Deliver {
            id: 3,
            text: "a\nb".into(),
            agent: "claude".into(),
            leader: Process { pid: 7, started: 8 },
            until: 9,
        },
    ];
    for msg in msgs {
        assert_eq!(ClientMsg::decode(&msg.encode()).unwrap(), msg);
    }
}

fn batch() -> Batch {
    Batch {
        cols: 10,
        rows: 2,
        changed: vec![PlainRow {
            y: 1,
            text: "ab 字 ".into(),
            spans: vec![TextSpan {
                start: 0,
                end: 2,
                fg: [1, 2, 3],
                bold: true,
                italic: false,
                underline: Some([4, 5, 6]),
            }],
            fills: vec![(0, 2, [7, 8, 9])],
            pinned: vec![(3, 2, "字".into(), [1, 1, 1])],
            links: vec![(0, 2, "https://example.com".into())],
        }],
        cursor: Some((2, 1)),
        viewport: Viewport {
            offset: 5,
            total: 7,
            len: 2,
        },
        found: Some(Found {
            total: 3,
            current: Some(1),
            searching: true,
            marks: vec![Mark {
                y: 1,
                from: 0,
                to: 2,
                current: true,
            }],
        }),
        signals: vec![
            Signal::Bell,
            Signal::Title("t".into()),
            Signal::CommandEnd(Some(1)),
            Signal::Notify {
                title: "a".into(),
                body: "b".into(),
            },
        ],
        blocks: vec![Shown {
            id: 2,
            top: -3,
            bottom: 1,
            exit: Some(0),
            running: false,
            took: Some(Duration::from_millis(1500)),
        }],
    }
}

#[test]
fn every_reply_survives_the_wire() {
    let msgs = vec![
        ServerMsg::Welcome {
            protocol: PROTOCOL,
            build: "b".into(),
            pid: 42,
        },
        ServerMsg::Sessions(vec![Info {
            id: 1,
            title: "zsh".into(),
            cwd: Some("/Users/me".into()),
            pid: Some(9),
            attached: false,
        }]),
        ServerMsg::Done,
        ServerMsg::Error("no such session".into()),
        ServerMsg::Attached { id: 1, pid: None },
        ServerMsg::Batch {
            batch: Box::new(batch()),
            mouse_tracking: true,
            scrollable: false,
        },
        ServerMsg::ReadReply {
            req: 1,
            text: Some("out".into()),
        },
        ServerMsg::Pong(3),
        ServerMsg::Exited,
        ServerMsg::Delivered(Sent::Done),
        ServerMsg::Delivered(Sent::Partly),
        ServerMsg::Delivered(Sent::Gone),
        ServerMsg::Delivered(Sent::Unconfirmed),
        ServerMsg::Delivered(Sent::NoPaste),
        ServerMsg::Delivered(Sent::OldServer),
    ];
    for msg in msgs {
        assert_eq!(ServerMsg::decode(&msg.encode()).unwrap(), msg);
    }
}

#[test]
fn broken_frames_are_errors_not_panics() {
    let full = ServerMsg::Batch {
        batch: Box::new(batch()),
        mouse_tracking: false,
        scrollable: true,
    }
    .encode();
    for n in 0..full.len() {
        assert!(ServerMsg::decode(&full[..n]).is_err(), "cut at {n}");
    }
    let mut extra = ClientMsg::List.encode();
    extra.push(0);
    assert!(ClientMsg::decode(&extra).is_err());
    assert!(ClientMsg::decode(&[200]).is_err());
    let mut huge = Vec::new();
    huge.extend_from_slice(&u32::MAX.to_le_bytes());
    assert!(read_frame(&mut &huge[..]).is_err());
}

#[test]
fn frames_follow_one_another_on_a_stream() {
    let mut buf = Vec::new();
    send_client(&mut buf, &ClientMsg::Ping(1)).unwrap();
    send_client(&mut buf, &ClientMsg::Text("hi".into())).unwrap();
    let mut r = &buf[..];
    assert_eq!(recv_client(&mut r).unwrap(), ClientMsg::Ping(1));
    assert_eq!(recv_client(&mut r).unwrap(), ClientMsg::Text("hi".into()));
    assert!(recv_client(&mut r).is_err());
}
