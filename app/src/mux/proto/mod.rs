//! The session server's wire format: length-prefixed frames of a tag byte and a body, with a
//! small hand-written codec so the client and the server share one definition. See
//! `docs/multiplexer.md`.

use std::io::{self, Read, Write};
use std::time::Duration;

use ghostty_vt::{key, mouse};

use crate::activity::Signal;
use crate::blocks::Shown;
use crate::process::Process;
use crate::term::{
    Batch, BlockText, Find, Found, KeyInput, Mark, MouseInput, PlainRow, Scroll, Sent, TextSpan, Viewport, WheelInput,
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
    /// Paste `text` into a session's agent, or nowhere (see [`crate::term::Delivery`]). Added
    /// after the first servers of this protocol: it goes on a connection of its own, which they
    /// close without reading on, so nothing is pasted and no session is touched.
    Deliver {
        id: u64,
        text: String,
        agent: String,
        leader: Process,
        /// Milliseconds since 1970.
        until: u64,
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
    /// What became of a [`ClientMsg::Deliver`].
    Delivered(Sent),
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

mod codec;
mod msg;

use codec::bad;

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
mod tests;
