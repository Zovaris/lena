# Design

## Product

- Terminal first. The grid is the product; the chrome around it only says where you are and what
  needs you, and gets out of the way.
- Opinionated, with few settings. Good defaults beat options; a setting has to earn its place.

## Layout (D2)

D2 is the current direction: the terminal starts at the very top of the window, with no title
bar; the chrome is the sidebar (or a tab row), a caption over each pane, the status bar and the
optional context panel, all in greys from the D2 tokens below.

- **No title bar.** The macOS window buttons sit over the sidebar's top strip (38 points), or at
  the start of the tab row when the sidebar is hidden; nothing is drawn in their clear zone in
  any state (`no_scene_draws_near_the_window_buttons`). The window keeps macOS's rounded corners.
- **Sidebar** on the left, open by default, toggled with ⌘B or its panel button. Tabs are grouped:
  one group per git repository (named after it, with its branch), then **Home** for every tab
  outside a repository, then one group per SSH host, last, in SSH red. A shell's tab follows its
  folder into another group when it is back at a prompt, unless the user put it in a group
  themselves (by dragging, "Move tab to group…", or ⇧⌘T, which names a new group at once).
  A group's header has its name, its branch or `~` or `ssh`, a chevron (shown on hover or while
  collapsed; a collapsed group still shows its active tab and its tabs' attention dots), and on
  hover a button that closes every tab in it, asking first when something runs. Groups are saved
  with the session layout. Each tab is one 30-point line: an icon for what runs (shell, editor,
  agent, Docker, or a server for SSH) in a 16-point box so every row lines up, its title, a
  folder hint in mono only when the tab is not at its group's root, and only when needed the
  split count, a spinner while a command runs, and the attention dots. A split tab lists its
  panes under it on a thin guide line, without icons. "New tab ⌘T" closes the list; the foot of
  the sidebar has the palette, hosts and passwords on the left, shortcuts and settings on the
  right. Resting the pointer on a tab opens a preview card beside it.
- **Sidebar hidden**: the tabs move into a 38-point row at the top, after the window buttons'
  80 points, with the sidebar button before them and new tab, palette and settings after them.
  Group names show inline before each run of a group's tabs while everything fits. A tab never
  gets narrower than its icon and a few characters; when they no longer fit, the run around the
  active tab stays in view and a "+N" button lists every tab. Close buttons show on hover only.
- **Pane captions**: a 24-point mono row over every pane, always, even with a single pane: the
  kind's icon, the program in bold, the folder (or the agent's task, or the SSH host in red),
  "waiting for you" with an amber dot or a spinner, and the pane's position as "n/m". The focused
  pane's caption is brighter. A press focuses the pane, a double press zooms it. The "Pane
  captions" setting hides them; the panes without focus then dim to 85% instead.
- **Status bar** (toggled with ⇧⌘J or a setting): left of the gap is about the focused pane
  (SSH host in SSH red, folder, branch and worktree, "N changed" in amber, the pull request and
  its checks, and the command: a spinner, its name and time once it has run 3 s, or its name,
  exit status and time in red when it failed); right of the gap is about this Mac (an agent
  waiting in any tab, in amber, which a press goes to; running containers; the network rate;
  the local IP with a Wi-Fi icon and the Tailscale IP as two parts; CPU, amber after 10 s over
  90%; memory as "11.2/24G"; free disk, amber under 10%; battery; the clock, with the date in
  Full), then the context panel's button. Every part has its own switch in Settings → Status
  bar, a page with a live preview at its width; the network rate and the disk start off. The
  Minimal layout keeps only the SSH host, folder, branch, a waiting agent and the clock. A part
  with nothing to say takes no room: no docker or no running containers, Tailscale not connected,
  no `gh` or no pull request, no battery or one full on mains. When the window is too narrow,
  parts leave in a fixed order (network rate, disk, local IP, Tailscale IP, battery, memory,
  CPU, Docker, pull request, folder, changes); the SSH host, branch, command, agent and clock
  stay. The addresses copy themselves on a press, and a setting masks them; while the context
  panel is open the bar leaves them to it.
- Every optional integration (Tailscale, docker, `gh`, lazygit, hunk, btop) is detected, never
  assumed: missing, its part stays silent, and a command that needs it says so with its install
  line.
- **Git view** (⌘⇧L, or a press on the status bar's folder or branch): a native pane, not a
  TUI, at the focused pane's repository. A header with the branch, ahead/behind, worktree and
  pull request with its checks; the staged, changed and untracked files with their status
  letters and counts; the selected file's diff with line numbers and changed words marked (side
  by side with `s` when wide; binary files say "binary"); the last commit under them. Keyboard
  first: j/k, Tab between files and diff, Space stages or unstages a file or a line (`v` for a
  range, Return for a hunk; part of an untracked file is added with intent to add first), `d`
  discards after asking, `c` commits (Tab toggles amend; the box edits as a macOS field does and
  counts the first line against 50, then 72), `P`/`p` push and pull in the background with a
  toast, `?` lists the keys. In a pane under 480 points wide the list and what it opens take turns,
  and in a short one the commit box shrinks to its buttons. Below 300 the caption leaves
  out what is ahead and behind and keeps the pull request's number and the mark of its checks. Long
  diff lines wrap, each row after the first with an arrow in place of its sign or number: a pane
  this narrow would hide most of a line behind sideways scrolling, and side by side both halves
  would have to scroll. Clicks and the wheel work too. It reads git on its own thread and refreshes
  when the index, HEAD or the work tree change; only the rows in sight are measured and drawn.
- **Git panels**: "Open lazygit", "Review diff" (hunk) and "Pull requests" (`gh dash`, else
  `gh pr status` and `gh pr list`) open in a split at the top of the focused pane's repository.
  A tab keeps one panel per tool: it reopens at the new repository when the shell moved, and
  otherwise the same command closes it. A missing tool says so, with its `brew install` line.
- **System monitor** (⌘⇧M, or a press on the status bar's CPU, memory, battery or clock): a
  native pane, not a terminal. Its readings (CPU with a minute of history and the cores now,
  memory as one stacked bar, network, disk and power) sit either in a strip of four columns over
  the table, split by hairlines, each with one headline number, or in a 304-point rail beside
  it; ⌃L or the button by the filter switches, and `system-layout` remembers it. Charts are
  3-point columns on a baseline. Two pages: **Processes** (PID, name, the tab that started it
  with that tab's icon, user, CPU with a bar, memory, CPU time; User and CPU time leave under
  860 points) and **Ports** (⌃P, or "Ports" in the palette): every listening TCP port and bound
  UDP port from `lsof`, with its process, pid, tab, address and memory; a press on a TCP port or
  Return opens `http://localhost:<port>`. Typing filters either page, ↑ ↓ select, Tab or a
  column header sorts, Return on a process goes to its tab, ⌘⌫ asks to quit the selected
  process (any process, or a port's owner) in the key row with Quit and Keep buttons; one still
  running 3 s later is offered a force quit (SIGKILL), confirmed the same way. A 28-point key
  row at the foot lists the keys. It samples once a second on a background thread, and lists
  the ports every two seconds on another, only while the pane (and that page) shows, and
  redraws only when a reading arrives. The Neural Engine and per-cluster power need root
  (`powermetrics`), so they are left out. "Open btop" in the palette still opens btop in a split.
- **Context panel** on the right (304 points), on in the Full layout and toggled with ⇧⌘B, its
  button in the status bar or the "Context panel" setting. No header; padding 16 × 20. On top,
  while an agent waits, a "needs you" block in amber with its question and buttons that answer
  it as its keys would (1 Yes, 3 No, esc Cancel). Then calm sections separated by space alone,
  each with one header and at most three rows: Git (branch and worktree, "N changed" with
  modified and new counts, the pull request) or the SSH host; Docker (how many run); System (CPU,
  memory and battery with thin meters); Network (the Tailscale and local addresses, masked with
  the status bar's, and the tailnet's peers online). A section with nothing to say is not drawn.
  It shows only what the probe already sampled; when the window is too short, it scrolls.

- **Notifications**: what a pane out of sight asks for (a command that ran longer than the
  Long command setting, finished or failed; an agent waiting for you or done; a program's OSC
  9/777/99 request) shows once, in one place. While the window has focus, a toast: a 320 × 52
  card at the bottom right, 12 points over the status bar, in `raised` with a `line2` border,
  its icon in the accent (done, requested), red (failed) or amber (waiting), the command in
  bold cut at 44 characters, the tab's name in mono, and what happened under it. At most three
  stack, newest at the bottom; each leaves after 5 s, the pointer over them holds them, and
  only then do Return (go to the newest one's tab) and Escape (dismiss it) reach them, so the
  terminal keeps its keys. A press goes to the tab. Without focus, Notification Center instead,
  unless the Notify setting is In app. In-app toasts come with a short system sound (Glass,
  Basso, Ping, Purr); Notification Center plays its own, which Focus silences.

## Visual language

- Chrome icons are flat Lucide SVGs, never ASCII or emoji. The Nerd Font is only for what runs
  inside the terminal.
- D2 tokens (Graphite; every theme defines the same roles in `theme.rs`): bg0 `#111315` for the
  chrome, bg1 `#17191b` for the terminal, bg2 `#1f2225` for hover and captions, bg3 `#2a2e32` for
  the active row; hairlines `#272b2e` and `#3a4045`; text fg `#d2d6d8`, fg2 `#a4acb1`, fg3
  `#868f95`; focus `#66717a`; blue `#91aab9` for the selection and switches.
- Color is reserved for attention and for host identity:
  - cyan dot: output you have not seen,
  - amber (`#d9b26a`, on `#211d14`): an agent waiting for you, changed files, failing checks,
    a low battery,
  - SSH red (`#c68782`): a remote host, on its icon, group, caption and status bar.
  Everything else stays in greys.
- Text cut at its start (paths, addresses) uses Rune's single-line `truncate_head`, never
  `max_lines(1).elide_head()`: in the Rune revision we build on, that path cuts the first
  character of some strings that fit (`…it@github.com`, `…R #128`), so it stays out of the app.
- UI text uses the system font; terminal content stays JetBrains Mono. Numbers in the status bar
  use the mono font so they do not jump.

## Settings and modes

- A settings modal (⌘, or the gear), 920 × 680: sections down the left (Layout, Appearance,
  Terminal, Status bar, Shortcuts, SSH hosts, Passwords) with the config file's path at the
  bottom. Changes apply at once and are written to the config file. Escape, the close button or
  a click outside closes it. Only one modal is open at a time.
- Layout holds four preset cards, then Show (Sidebar ⌘B, Status bar ⇧⌘J, Pane captions, Context
  panel ⇧⌘B, Group tabs by project) and Window (Translucent chrome, Hide window buttons in
  Terminal only) switches:
  - **Terminal only**: just the terminal (see below).
  - **Minimal** (default): tabs on top only, no status bar.
  - **Balanced**: sidebar and status bar.
  - **Full**: Balanced plus the context panel, and the date in the status bar.
- Themes: Graphite (default), Graphite Light, Rosé Pine and Ayu. A theme colors the chrome and
  the terminal's ANSI colors together.
- The window background can be translucent (opacity 0.5–1, 0.95 by default) over a blur of the
  desktop; text always stays opaque.
- **Translucent chrome** (off by default): the sidebar, tab row, status bar and context panel
  draw their bg0 at 80% over the native behind-window sidebar material (NSVisualEffectView
  through Rune's `system_material`), which also follows the window's active state and
  macOS's Reduce transparency. No private API is used.
- **Help** (⌘/, or "Keyboard shortcuts and help" in the palette): every action and its shortcut,
  read from the same table the keys and the palette use (a few, such as "Check for updates", have
  no shortcut, say so and run from the palette), grouped by category and filtered as you type, then the
  running version and "Check for updates", which asks GitHub for the latest release in the
  background and says so when there is none yet or it cannot reach it.
- **Hosts** (⇧⌘H, "Connect to host"): the Connect sheet over the hosts saved in Settings →
  Hosts (`~/.config/lena/hosts`, the only host file the app writes), the concrete hosts of
  `~/.ssh/config` and its includes (read, never written), the Tailscale peers with a dot for
  online or offline, and the hosts recently reached over `ssh` in this terminal. Only hosts that
  answer SSH are listed (no Git-only hosts, no peers without SSH), pinned ones first. One search
  field matches name, address, user and source; chips with counts (All, SSH config, Tailscale,
  Pinned) filter by source, Tab and ⇧Tab move between them. Each row is two lines: the name in
  bold over `user@host:port` in mono. Beside the list, a preview says what Lena knows: the
  source, the config file and line, the port, online, offline or reachable when known, the last
  connection and the tabs open to it. Return opens a tab running `ssh` to it, ⌘Return a split,
  Escape closes. The selection, the chosen chip and the focus use the chrome accent (`#91aab9`
  dark, `#4a6578` light). `~/.ssh/config` is read when the sheet or the hosts page opens, and
  again only when its change time moves; opening either asks Tailscale at once. Tailscale is
  otherwise asked in the background every half minute, wherever its CLI is, and never holds up
  the window; the context panel's Network section adds the tailnet's name, state and peers
  online.
- **Settings → SSH hosts**: three lists, Pinned, Tailscale devices and SSH hosts, then the form
  that adds or edits a saved host. Each row shows the name over `user@host:port`, a badge for
  its source (Saved, SSH config, Tailscale, Recent), its status only when known (online or
  offline from Tailscale, reachable when port 22 answered), when it was last connected to, a
  pin, and Connect when it answers SSH, or a muted reason (No SSH, Git only, Offline) when it
  does not. Pins live in `~/.config/lena/pinned-hosts`, last connections in
  `~/.config/lena/last-connected`.
- **Passwords** (⇧⌘K, "Paste password"): labels (with an optional host) saved in Settings →
  Passwords, their secrets in the macOS Keychain. Picking one pastes it into the focused pane,
  bracketed when the program asked, and wipes it from memory; it is never shown, logged or
  written to disk. While the focused pane's cursor sits after a password prompt, a small note
  beside it offers them.
- **Terminal only** (⌘., or its preset) replaces focus mode: no sidebar, tabs, captions or
  status bar; the terminal starts 10 points from the top edge and the panes without focus dim to
  85%. The window buttons are hidden (`Titlebar::controls(false)` through `Cx::set_titlebar`) and
  come back on a small plate while the pointer is in the top-left corner (120 × 44), staying
  600 ms after it leaves (`hover_delays`). The window stays movable: the top 10 points and that
  corner are window-drag regions (`El::window_drag`), and macOS still resizes it from every
  edge, since the window keeps its full-size content view. "Hide window buttons in Terminal
  only" off keeps the buttons. ⌘. again restores the chrome.
