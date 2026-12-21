# Session multiplexer

Shells outlive the window. Closing the window or quitting the app detaches from them; opening
the app again brings back the same windows, tabs and splits with every shell still running and
its scrollback intact. There is nothing to learn: no prefix key, no session names, no status
line. It is the same idea as tmux, zellij or WezTerm's mux, folded into the app.

## Shape

```
 GUI (client)                           mux server (same binary, `lena mux-server`)
 ┌──────────────────────┐   unix socket  ┌──────────────────────────────────────────────┐
 │ Pane ─ vt::Handle ───┼── 1 stream ───►│ Session ─ vt::Handle ─ terminal thread ─ PTY │
 │ Pane ─ vt::Handle ───┼── 1 stream ───►│ Session ─ vt::Handle ─ terminal thread ─ PTY │
 │ (layout.txt on quit) │ control conn ─►│ list / kill                                  │
 └──────────────────────┘                └──────────────────────────────────────────────┘
```

- **One server per user and protocol version.** It is the app's own executable started as
  `lena mux-server <socket>`, on demand, by the first window that wants a session. It runs
  in its own process group with its standard streams closed, so it does not die with the GUI,
  whether the GUI quits or crashes.
- **The server owns the PTYs and the terminal state.** Each session is exactly the in-process
  terminal (`vt::spawn`): the PTY, the libghostty-vt terminal, the command blocks, the search.
  The server runs it unchanged and forwards what it publishes. Nothing about parsing, encoding
  keys or tracking blocks is written twice.
- **The GUI is a thin client.** A pane's `vt::Handle` is either local (the terminal thread in
  this process, as before) or remote: a connection that sends the same requests over the socket
  and receives the same row batches. The rest of the app does not know which one it has.
- **One connection per attached pane.** A pane's connection is its attachment: closing it
  (detach, quit, crash) leaves the session running; an explicit `Kill` ends it. This keeps the
  server free of per-client multiplexing and makes a dead GUI detach by itself, because the
  kernel closes its sockets.

## Socket and security

- Directory: `$TMPDIR/lena-mux-<uid>/` (on macOS `$TMPDIR` is already a per-user folder),
  created with mode `0700` and refused when it is owned by someone else or open to others.
- Socket: `mux-v<PROTOCOL>.sock`, mode `0600`.
- Every accepted connection is checked with `getpeereid`: a peer whose effective uid differs
  from the server's is closed before a byte is read.
- Nothing listens on the network.

## Protocol

Frames are `u32` little-endian length, then a tag byte, then the body; integers little-endian,
strings as `u32` length and UTF-8. The codec is hand-written (`app/src/mux/proto.rs`) so the
client and server share one definition and it costs no dependency. Frames over 64 MiB are an
error.

The first frame on every connection is `Hello { protocol, build }`; the server answers
`Welcome { protocol, build, pid }`. Then one of:

| request                              | answer                                       |
|--------------------------------------|----------------------------------------------|
| `List`                               | `Sessions([{id, title, cwd, pid, attached}])` |
| `Kill(id)`                           | `Done`                                       |
| `Spawn { argv, cwd, size, style }`   | `Attached { id, pid }`, then the stream      |
| `Attach { id, size, style }`         | `Attached { id, pid }` or `Error`, then the stream |
| `Deliver { id, text, agent, leader, until }` | `Delivered(outcome)`            |

On a stream, the client sends what `vt::Handle` sends to its terminal thread (`Key`, `Text`,
`Paste`, `Mouse`, `Wheel`, `Resize`, `Scroll`, `Find`, `Repaint`, `Clear`, `Read`, `Rerun`),
plus `Style` (theme and font size, which the server's rows are colored and sized with),
`Ping` and `Kill`. The server sends `Batch` (the changed rows, cursor, viewport, search marks,
command blocks, activity signals, and whether the app asked for mouse reports), `ReadReply`,
`Pong`, and `Exited` when the shell ends.

`Deliver` is Send to agent: the server pastes the text while the process that `leader` and `agent`
name holds the session's terminal, and answers what became of it (see `app/src/term/deliver.rs`).
It was added within protocol 1. A server from before it does not know the request and closes the
connection, which is why it goes on one of its own: the session and its attachment are not
touched, nothing is pasted, and the app says that the server is too old. It never falls back to
`Paste`. That server leaves once its last shell ends, and the next one can deliver.

Attaching to a session that another window holds takes it over: the old stream is closed.
Attaching asks for a full repaint, so the new client gets every row at once and the history
stays where it is, on the server.

## Versions

The protocol version is part of the socket's name. An app speaking another version starts its
own server beside the old one, and never talks to the old one. The old server keeps running
until the last of its shells exits, then quits; the new app says once, in its log and with a
toast, that sessions from the older version are still running and cannot be reattached. The
`Welcome` also carries the build (the crate version and the executable's modification time):
the same protocol from another build is fine; a different protocol answering on our socket
name (which should not happen) makes the client fall back to in-process shells.

## Lifecycle

- **New pane**: `Spawn` on a new connection. The pane remembers its session id.
- **Close tab / close pane / the shell exits**: the pane's handle is dropped and sends `Kill`.
- **Quit, close the window, "Detach" in the palette**: every handle is marked detached before it
  drops, so it closes its connection without `Kill`. The layout (tabs, splits, ratios, focus,
  each pane's session id, kind, command and folder, and the tab groups with their names, order
  and members) is written to
  `~/Library/Application Support/lena/layout` (a layout saved before the rename, under `.../terminal/layout`, is restored once).
- **Launch**: the layout file is read; each pane whose session still exists is attached,
  others start a fresh shell in the saved folder. The layout file is then removed, so a crash
  after this point does not restore it twice. Detached sessions that no layout mentions show
  in **Sessions** in the palette.
- **GUI crash**: nothing is written. The sessions stay, detached, and show in Sessions.
- **Server idle**: with no session and no client for 5 seconds the server removes its socket
  and exits. It decides that with the door shut: a connection made meanwhile is closed before
  its handshake, never given a shell that would end with the server.
- **New pane after that**: when `Spawn` fails, the app starts the server again and asks once more.
  If that fails too, the shell runs in the app's process and a notice says it ends with the window.

## Sessions picker

"Sessions" in the command palette lists the server's detached sessions (title, folder). Return
opens one in a new tab; ⌘⌫ kills it.

## Latency

Input goes from the key handler straight to the connection's writer thread (one channel hop
and one `write`), the server's connection thread hands it to the terminal thread, and the
echo comes back as a batch that the client's reader thread wakes the UI for. The in-process
path has the same hops minus two socket writes. `mux::tests::round_trip_latency` measures a
`Ping`/`Pong` round trip and an input→echo round trip through `cat` on a local socket and
asserts the median is under 1 ms.

## Setting

`persist-sessions = on | off`. Off runs every shell in the app's process, as before. Snapshot
scenes and the benchmark always run in-process.

## Not done yet

- Only one window: the app has one, so the layout is one window's.
- The sessions picker has no preview of the session's screen.
- The server is not upgraded in place: an incompatible old server is left to wind down.
- No scrollback persistence across a reboot or a server crash (the shells die with it).
