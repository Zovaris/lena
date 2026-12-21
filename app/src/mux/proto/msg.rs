//! Encoding and decoding of the two message kinds.

use super::codec::{Dec, Enc, bad, dec_batch, dec_mods, enc_batch, mods};
use super::*;

impl ClientMsg {
    pub fn encode(&self) -> Vec<u8> {
        let mut e = Enc::default();
        match self {
            ClientMsg::Hello { protocol, build } => e.u8(0).u32(*protocol).str(build),
            ClientMsg::List => e.u8(1),
            ClientMsg::KillSession(id) => e.u8(2).u64(*id),
            ClientMsg::Spawn {
                argv,
                cwd,
                size,
                scrollback,
                style,
                integrate,
            } => e
                .u8(3)
                .list(argv, |e, a| {
                    e.str(a);
                })
                .opt(cwd.as_deref(), |e, c| {
                    e.str(c);
                })
                .size(*size)
                .u64(*scrollback)
                .style(style)
                .bool(*integrate),
            ClientMsg::Attach { id, size, style } => e.u8(4).u64(*id).size(*size).style(style),
            ClientMsg::Deliver {
                id,
                text,
                agent,
                leader,
                until,
            } => e
                .u8(5)
                .u64(*id)
                .str(text)
                .str(agent)
                .u32(leader.pid)
                .u64(leader.started)
                .u64(*until),
            ClientMsg::Resize(size) => e.u8(10).size(*size),
            ClientMsg::Key(k) => e
                .u8(11)
                .i32(k.key.into())
                .opt(k.text.as_deref(), |e, t| {
                    e.str(t);
                })
                .u32(k.unshifted.into())
                .u16(k.mods.bits()),
            ClientMsg::Text(t) => e.u8(12).str(t),
            ClientMsg::Paste(t) => e.u8(13).str(t),
            ClientMsg::Mouse(m) => {
                e.u8(14).i32(m.action.into()).opt(m.button, |e, b| {
                    e.i32(b.into());
                });
                e.f32(m.x).f32(m.y);
                mods(&mut e, m.mods);
                &mut e
            }
            ClientMsg::Wheel(w) => e.u8(15).i32(w.lines).f32(w.x).f32(w.y),
            ClientMsg::Scroll(s) => {
                let (tag, n) = match *s {
                    Scroll::Lines(n) => (0, n),
                    Scroll::Pages(n) => (1, n),
                    Scroll::Prompts(n) => (2, n),
                    Scroll::Failed(n) => (3, n),
                };
                e.u8(16).u8(tag).i64(n as i64)
            }
            ClientMsg::Find(f) => match f {
                Find::Query(q) => e.u8(17).u8(0).str(q),
                Find::Next => e.u8(17).u8(1),
                Find::Prev => e.u8(17).u8(2),
                Find::Close => e.u8(17).u8(3),
            },
            ClientMsg::Repaint => e.u8(18),
            ClientMsg::Clear => e.u8(19),
            ClientMsg::Read { req, what, id } => {
                e.u8(20).u32(*req).bool(*what == BlockText::Output).opt(*id, |e, id| {
                    e.u64(id);
                })
            }
            ClientMsg::Rerun(id) => e.u8(21).opt(*id, |e, id| {
                e.u64(id);
            }),
            ClientMsg::SetStyle(s) => e.u8(22).style(s),
            ClientMsg::Ping(n) => e.u8(23).u64(*n),
            ClientMsg::Kill => e.u8(24),
        };
        e.0
    }

    pub fn decode(b: &[u8]) -> io::Result<Self> {
        let mut d = Dec { b };
        let msg = match d.u8()? {
            0 => ClientMsg::Hello {
                protocol: d.u32()?,
                build: d.str()?,
            },
            1 => ClientMsg::List,
            2 => ClientMsg::KillSession(d.u64()?),
            3 => ClientMsg::Spawn {
                argv: d.list(Dec::str)?,
                cwd: d.opt(Dec::str)?,
                size: d.size()?,
                scrollback: d.u64()?,
                style: d.style()?,
                integrate: d.bool()?,
            },
            4 => ClientMsg::Attach {
                id: d.u64()?,
                size: d.size()?,
                style: d.style()?,
            },
            5 => ClientMsg::Deliver {
                id: d.u64()?,
                text: d.str()?,
                agent: d.str()?,
                leader: Process {
                    pid: d.u32()?,
                    started: d.u64()?,
                },
                until: d.u64()?,
            },
            10 => ClientMsg::Resize(d.size()?),
            11 => ClientMsg::Key(KeyInput {
                key: key::Key::try_from(d.i32()?).map_err(|_| bad("unknown key"))?,
                text: d.opt(Dec::str)?,
                unshifted: char::from_u32(d.u32()?).unwrap_or('\0'),
                mods: dec_mods(&mut d)?,
            }),
            12 => ClientMsg::Text(d.str()?),
            13 => ClientMsg::Paste(d.str()?),
            14 => ClientMsg::Mouse(MouseInput {
                action: mouse::Action::try_from(d.i32()?).map_err(|_| bad("unknown mouse action"))?,
                button: d
                    .opt(Dec::i32)?
                    .map(|b| mouse::Button::try_from(b).map_err(|_| bad("unknown button")))
                    .transpose()?,
                x: d.f32()?,
                y: d.f32()?,
                mods: dec_mods(&mut d)?,
            }),
            15 => ClientMsg::Wheel(WheelInput {
                lines: d.i32()?,
                x: d.f32()?,
                y: d.f32()?,
            }),
            16 => {
                let tag = d.u8()?;
                let n = d.i64()? as isize;
                ClientMsg::Scroll(match tag {
                    0 => Scroll::Lines(n),
                    1 => Scroll::Pages(n),
                    2 => Scroll::Prompts(n),
                    3 => Scroll::Failed(n),
                    _ => return Err(bad("unknown scroll")),
                })
            }
            17 => ClientMsg::Find(match d.u8()? {
                0 => Find::Query(d.str()?),
                1 => Find::Next,
                2 => Find::Prev,
                3 => Find::Close,
                _ => return Err(bad("unknown find")),
            }),
            18 => ClientMsg::Repaint,
            19 => ClientMsg::Clear,
            20 => ClientMsg::Read {
                req: d.u32()?,
                what: if d.bool()? {
                    BlockText::Output
                } else {
                    BlockText::Command
                },
                id: d.opt(Dec::u64)?,
            },
            21 => ClientMsg::Rerun(d.opt(Dec::u64)?),
            22 => ClientMsg::SetStyle(d.style()?),
            23 => ClientMsg::Ping(d.u64()?),
            24 => ClientMsg::Kill,
            _ => return Err(bad("unknown request")),
        };
        d.end()?;
        Ok(msg)
    }
}

impl ServerMsg {
    pub fn encode(&self) -> Vec<u8> {
        let mut e = Enc::default();
        match self {
            ServerMsg::Welcome { protocol, build, pid } => {
                e.u8(0).u32(*protocol).str(build).u32(*pid);
            }
            ServerMsg::Sessions(list) => {
                e.u8(1).list(list, |e, i| {
                    e.u64(i.id)
                        .str(&i.title)
                        .opt(i.cwd.as_deref(), |e, c| {
                            e.str(c);
                        })
                        .opt(i.pid, |e, p| {
                            e.u32(p);
                        })
                        .bool(i.attached);
                });
            }
            ServerMsg::Done => {
                e.u8(2);
            }
            ServerMsg::Error(m) => {
                e.u8(3).str(m);
            }
            ServerMsg::Attached { id, pid } => {
                e.u8(4).u64(*id).opt(*pid, |e, p| {
                    e.u32(p);
                });
            }
            ServerMsg::Batch {
                batch,
                mouse_tracking,
                scrollable,
            } => {
                e.u8(5).bool(*mouse_tracking).bool(*scrollable);
                enc_batch(&mut e, batch);
            }
            ServerMsg::ReadReply { req, text } => {
                e.u8(6).u32(*req).opt(text.as_deref(), |e, t| {
                    e.str(t);
                });
            }
            ServerMsg::Pong(n) => {
                e.u8(7).u64(*n);
            }
            ServerMsg::Exited => {
                e.u8(8);
            }
            ServerMsg::Delivered(sent) => {
                e.u8(9).u8(match sent {
                    Sent::Done => 0,
                    Sent::Partly => 1,
                    Sent::Gone => 2,
                    Sent::Unconfirmed => 3,
                    Sent::NoPaste => 4,
                    Sent::OldServer => 5,
                });
            }
        }
        e.0
    }

    pub fn decode(b: &[u8]) -> io::Result<Self> {
        let mut d = Dec { b };
        let msg = match d.u8()? {
            0 => ServerMsg::Welcome {
                protocol: d.u32()?,
                build: d.str()?,
                pid: d.u32()?,
            },
            1 => ServerMsg::Sessions(d.list(|d| {
                Ok(Info {
                    id: d.u64()?,
                    title: d.str()?,
                    cwd: d.opt(Dec::str)?,
                    pid: d.opt(Dec::u32)?,
                    attached: d.bool()?,
                })
            })?),
            2 => ServerMsg::Done,
            3 => ServerMsg::Error(d.str()?),
            4 => ServerMsg::Attached {
                id: d.u64()?,
                pid: d.opt(Dec::u32)?,
            },
            5 => {
                let mouse_tracking = d.bool()?;
                let scrollable = d.bool()?;
                ServerMsg::Batch {
                    batch: Box::new(dec_batch(&mut d)?),
                    mouse_tracking,
                    scrollable,
                }
            }
            6 => ServerMsg::ReadReply {
                req: d.u32()?,
                text: d.opt(Dec::str)?,
            },
            7 => ServerMsg::Pong(d.u64()?),
            8 => ServerMsg::Exited,
            9 => ServerMsg::Delivered(match d.u8()? {
                0 => Sent::Done,
                1 => Sent::Partly,
                2 => Sent::Gone,
                3 => Sent::Unconfirmed,
                4 => Sent::NoPaste,
                5 => Sent::OldServer,
                _ => return Err(bad("unknown delivery")),
            }),
            _ => return Err(bad("unknown reply")),
        };
        d.end()?;
        Ok(msg)
    }
}
