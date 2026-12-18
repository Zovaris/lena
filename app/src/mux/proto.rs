//! The session server's wire format: length-prefixed frames of a tag byte and a body, with a
//! small hand-written codec so the client and the server share one definition. See
//! `docs/multiplexer.md`.

use std::io::{self, Read, Write};
use std::time::Duration;

use ghostty_vt::{key, mouse};

use crate::activity::Signal;
use crate::blocks::Shown;
use crate::vt::{
    Batch, BlockText, Find, Found, KeyInput, Mark, MouseInput, PlainRow, Scroll, TextSpan, Viewport, WheelInput,
};

/// The protocol version. It is part of the socket's name, so an app speaking another version
/// never talks to this server.
pub const PROTOCOL: u32 = 1;

/// The largest frame either side accepts.
const MAX_FRAME: usize = 64 << 20;

/// A grid size and the display's pixels per point.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Size {
    pub cols: u16,
    pub rows: u16,
    pub scale: f32,
}

/// What the server's rows are colored and sized with: the theme's key and the font size.
#[derive(Debug, Clone, PartialEq)]
pub struct Style {
    pub theme: String,
    pub font_size: f32,
}

/// A session as the sessions picker lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Info {
    pub id: u64,
    /// The last title the program set, else its command.
    pub title: String,
    /// The folder it started in.
    pub cwd: Option<String>,
    pub pid: Option<u32>,
    /// Whether a window shows it.
    pub attached: bool,
}

/// What a client sends.
#[derive(Debug, Clone, PartialEq)]
pub enum ClientMsg {
    Hello {
        protocol: u32,
        build: String,
    },
    List,
    /// End a session that no stream holds.
    KillSession(u64),
    Spawn {
        argv: Vec<String>,
        cwd: Option<String>,
        size: Size,
        scrollback: u64,
        style: Style,
        /// Whether a login zsh gets the shell integration.
        integrate: bool,
    },
    Attach {
        id: u64,
        size: Size,
        style: Style,
    },
    // On a stream, what `vt::Handle` asks of its terminal.
    Resize(Size),
    Key(KeyInput),
    Text(String),
    Paste(String),
    Mouse(MouseInput),
    Wheel(WheelInput),
    Scroll(Scroll),
    Find(Find),
    Repaint,
    Clear,
    Read {
        req: u32,
        what: BlockText,
        id: Option<u64>,
    },
    Rerun(Option<u64>),
    SetStyle(Style),
    Ping(u64),
    /// End the attached session.
    Kill,
}

/// What the server sends.
#[derive(Debug, Clone, PartialEq)]
pub enum ServerMsg {
    Welcome {
        protocol: u32,
        build: String,
        pid: u32,
    },
    Sessions(Vec<Info>),
    Done,
    Error(String),
    Attached {
        id: u64,
        pid: Option<u32>,
    },
    Batch {
        batch: Box<Batch>,
        /// Whether the app on the screen asked for mouse reports.
        mouse_tracking: bool,
        /// Whether the screen scrolls through history.
        scrollable: bool,
    },
    ReadReply {
        req: u32,
        text: Option<String>,
    },
    Pong(u64),
    /// The shell ended; the session is gone.
    Exited,
}

/// Writes one frame.
pub fn write_frame(w: &mut impl Write, body: &[u8]) -> io::Result<()> {
    let mut out = Vec::with_capacity(body.len() + 4);
    out.extend_from_slice(&(body.len() as u32).to_le_bytes());
    out.extend_from_slice(body);
    w.write_all(&out)?;
    w.flush()
}

/// Reads one frame's body; `UnexpectedEof` when the peer closed between frames.
pub fn read_frame(r: &mut impl Read) -> io::Result<Vec<u8>> {
    let mut len = [0; 4];
    r.read_exact(&mut len)?;
    let len = u32::from_le_bytes(len) as usize;
    if len > MAX_FRAME {
        return Err(bad("frame too large"));
    }
    let mut body = vec![0; len];
    r.read_exact(&mut body)?;
    Ok(body)
}

fn bad(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, what.to_string())
}

#[derive(Default)]
struct Enc(Vec<u8>);

impl Enc {
    fn u8(&mut self, v: u8) -> &mut Self {
        self.0.push(v);
        self
    }
    fn bool(&mut self, v: bool) -> &mut Self {
        self.u8(v.into())
    }
    fn u16(&mut self, v: u16) -> &mut Self {
        self.0.extend_from_slice(&v.to_le_bytes());
        self
    }
    fn u32(&mut self, v: u32) -> &mut Self {
        self.0.extend_from_slice(&v.to_le_bytes());
        self
    }
    fn i32(&mut self, v: i32) -> &mut Self {
        self.0.extend_from_slice(&v.to_le_bytes());
        self
    }
    fn u64(&mut self, v: u64) -> &mut Self {
        self.0.extend_from_slice(&v.to_le_bytes());
        self
    }
    fn i64(&mut self, v: i64) -> &mut Self {
        self.0.extend_from_slice(&v.to_le_bytes());
        self
    }
    fn f32(&mut self, v: f32) -> &mut Self {
        self.u32(v.to_bits())
    }
    fn str(&mut self, v: &str) -> &mut Self {
        self.u32(v.len() as u32);
        self.0.extend_from_slice(v.as_bytes());
        self
    }
    fn opt<T>(&mut self, v: Option<T>, f: impl FnOnce(&mut Self, T)) -> &mut Self {
        match v {
            Some(v) => {
                self.u8(1);
                f(self, v);
            }
            None => {
                self.u8(0);
            }
        }
        self
    }
    fn list<T>(&mut self, v: &[T], mut f: impl FnMut(&mut Self, &T)) -> &mut Self {
        self.u32(v.len() as u32);
        for x in v {
            f(self, x);
        }
        self
    }
    fn rgb(&mut self, c: [u8; 3]) -> &mut Self {
        self.0.extend_from_slice(&c);
        self
    }
    fn size(&mut self, s: Size) -> &mut Self {
        self.u16(s.cols).u16(s.rows).f32(s.scale)
    }
    fn style(&mut self, s: &Style) -> &mut Self {
        self.str(&s.theme).f32(s.font_size)
    }
}

struct Dec<'a> {
    b: &'a [u8],
}

impl<'a> Dec<'a> {
    fn take(&mut self, n: usize) -> io::Result<&'a [u8]> {
        if self.b.len() < n {
            return Err(bad("frame ends early"));
        }
        let (head, rest) = self.b.split_at(n);
        self.b = rest;
        Ok(head)
    }
    fn arr<const N: usize>(&mut self) -> io::Result<[u8; N]> {
        Ok(self.take(N)?.try_into().expect("length checked"))
    }
    fn u8(&mut self) -> io::Result<u8> {
        Ok(self.take(1)?[0])
    }
    fn bool(&mut self) -> io::Result<bool> {
        Ok(self.u8()? != 0)
    }
    fn u16(&mut self) -> io::Result<u16> {
        Ok(u16::from_le_bytes(self.arr()?))
    }
    fn u32(&mut self) -> io::Result<u32> {
        Ok(u32::from_le_bytes(self.arr()?))
    }
    fn i32(&mut self) -> io::Result<i32> {
        Ok(i32::from_le_bytes(self.arr()?))
    }
    fn u64(&mut self) -> io::Result<u64> {
        Ok(u64::from_le_bytes(self.arr()?))
    }
    fn i64(&mut self) -> io::Result<i64> {
        Ok(i64::from_le_bytes(self.arr()?))
    }
    fn f32(&mut self) -> io::Result<f32> {
        Ok(f32::from_bits(self.u32()?))
    }
    fn str(&mut self) -> io::Result<String> {
        let n = self.u32()? as usize;
        String::from_utf8(self.take(n)?.to_vec()).map_err(|_| bad("string is not UTF-8"))
    }
    fn opt<T>(&mut self, f: impl FnOnce(&mut Self) -> io::Result<T>) -> io::Result<Option<T>> {
        Ok(if self.bool()? { Some(f(self)?) } else { None })
    }
    fn list<T>(&mut self, mut f: impl FnMut(&mut Self) -> io::Result<T>) -> io::Result<Vec<T>> {
        let n = self.u32()? as usize;
        if n > self.b.len() {
            return Err(bad("list longer than the frame"));
        }
        (0..n).map(|_| f(self)).collect()
    }
    fn rgb(&mut self) -> io::Result<[u8; 3]> {
        self.arr()
    }
    fn size(&mut self) -> io::Result<Size> {
        Ok(Size {
            cols: self.u16()?,
            rows: self.u16()?,
            scale: self.f32()?,
        })
    }
    fn style(&mut self) -> io::Result<Style> {
        Ok(Style {
            theme: self.str()?,
            font_size: self.f32()?,
        })
    }
    fn end(&self) -> io::Result<()> {
        if self.b.is_empty() {
            Ok(())
        } else {
            Err(bad("trailing bytes"))
        }
    }
}

fn mods(e: &mut Enc, m: key::Mods) {
    e.u16(m.bits());
}

fn dec_mods(d: &mut Dec) -> io::Result<key::Mods> {
    Ok(key::Mods::from_bits_truncate(d.u16()?))
}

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

fn enc_row(e: &mut Enc, r: &PlainRow) {
    e.u16(r.y).str(&r.text);
    e.list(&r.spans, |e, s| {
        e.u32(s.start as u32)
            .u32(s.end as u32)
            .rgb(s.fg)
            .bool(s.bold)
            .bool(s.italic)
            .opt(s.underline, |e, c| {
                e.rgb(c);
            });
    });
    e.list(&r.fills, |e, (a, b, c)| {
        e.u16(*a).u16(*b).rgb(*c);
    });
    e.list(&r.pinned, |e, (x, w, t, c)| {
        e.u16(*x).u16(*w).str(t).rgb(*c);
    });
    e.list(&r.links, |e, (a, b, uri)| {
        e.u16(*a).u16(*b).str(uri);
    });
}

fn dec_row(d: &mut Dec) -> io::Result<PlainRow> {
    let y = d.u16()?;
    let text = d.str()?;
    let spans = d.list(|d| {
        let (start, end) = (d.u32()? as usize, d.u32()? as usize);
        if start > end || end > text.len() || !text.is_char_boundary(start) || !text.is_char_boundary(end) {
            return Err(bad("span outside its row"));
        }
        Ok(TextSpan {
            start,
            end,
            fg: d.rgb()?,
            bold: d.bool()?,
            italic: d.bool()?,
            underline: d.opt(Dec::rgb)?,
        })
    })?;
    Ok(PlainRow {
        y,
        spans,
        fills: d.list(|d| Ok((d.u16()?, d.u16()?, d.rgb()?)))?,
        pinned: d.list(|d| Ok((d.u16()?, d.u16()?, d.str()?, d.rgb()?)))?,
        links: d.list(|d| Ok((d.u16()?, d.u16()?, d.str()?)))?,
        text,
    })
}

fn enc_signal(e: &mut Enc, s: &Signal) {
    match s {
        Signal::Bell => e.u8(0),
        Signal::Title(t) => e.u8(1).str(t),
        Signal::Prompt => e.u8(2),
        Signal::CommandStart => e.u8(3),
        Signal::CommandEnd(code) => e.u8(4).opt(*code, |e, c| {
            e.i32(c);
        }),
        Signal::Notify { title, body } => e.u8(5).str(title).str(body),
    };
}

fn dec_signal(d: &mut Dec) -> io::Result<Signal> {
    Ok(match d.u8()? {
        0 => Signal::Bell,
        1 => Signal::Title(d.str()?),
        2 => Signal::Prompt,
        3 => Signal::CommandStart,
        4 => Signal::CommandEnd(d.opt(Dec::i32)?),
        5 => Signal::Notify {
            title: d.str()?,
            body: d.str()?,
        },
        _ => return Err(bad("unknown signal")),
    })
}

fn enc_batch(e: &mut Enc, b: &Batch) {
    e.u16(b.cols).u16(b.rows);
    e.list(&b.changed, enc_row);
    e.opt(b.cursor, |e, (x, y)| {
        e.u16(x).u16(y);
    });
    e.u64(b.viewport.offset).u64(b.viewport.total).u64(b.viewport.len);
    e.opt(b.found.as_ref(), |e, f| {
        e.u64(f.total as u64)
            .opt(f.current, |e, c| {
                e.u64(c as u64);
            })
            .bool(f.searching)
            .list(&f.marks, |e, m| {
                e.u16(m.y).u16(m.from).u16(m.to).bool(m.current);
            });
    });
    e.list(&b.signals, enc_signal);
    e.list(&b.blocks, |e, s| {
        e.u64(s.id)
            .i64(s.top)
            .i64(s.bottom)
            .opt(s.exit, |e, c| {
                e.i32(c);
            })
            .bool(s.running)
            .opt(s.took, |e, t| {
                e.u64(t.as_millis() as u64);
            });
    });
}

fn dec_batch(d: &mut Dec) -> io::Result<Batch> {
    Ok(Batch {
        cols: d.u16()?,
        rows: d.u16()?,
        changed: d.list(dec_row)?,
        cursor: d.opt(|d| Ok((d.u16()?, d.u16()?)))?,
        viewport: Viewport {
            offset: d.u64()?,
            total: d.u64()?,
            len: d.u64()?,
        },
        found: d.opt(|d| {
            Ok(Found {
                total: d.u64()? as usize,
                current: d.opt(Dec::u64)?.map(|c| c as usize),
                searching: d.bool()?,
                marks: d.list(|d| {
                    Ok(Mark {
                        y: d.u16()?,
                        from: d.u16()?,
                        to: d.u16()?,
                        current: d.bool()?,
                    })
                })?,
            })
        })?,
        signals: d.list(dec_signal)?,
        blocks: d.list(|d| {
            Ok(Shown {
                id: d.u64()?,
                top: d.i64()?,
                bottom: d.i64()?,
                exit: d.opt(Dec::i32)?,
                running: d.bool()?,
                took: d.opt(Dec::u64)?.map(Duration::from_millis),
            })
        })?,
    })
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
            _ => return Err(bad("unknown reply")),
        };
        d.end()?;
        Ok(msg)
    }
}

/// Sends `msg` as one frame.
pub fn send_client(w: &mut impl Write, msg: &ClientMsg) -> io::Result<()> {
    write_frame(w, &msg.encode())
}

/// Sends `msg` as one frame.
pub fn send_server(w: &mut impl Write, msg: &ServerMsg) -> io::Result<()> {
    write_frame(w, &msg.encode())
}

pub fn recv_client(r: &mut impl Read) -> io::Result<ClientMsg> {
    ClientMsg::decode(&read_frame(r)?)
}

pub fn recv_server(r: &mut impl Read) -> io::Result<ServerMsg> {
    ServerMsg::decode(&read_frame(r)?)
}

#[cfg(test)]
mod tests {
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
}
