# Design

## Product

- Terminal first. The grid is the product; the chrome around it only says where you are and what
  needs you, and gets out of the way.
- Opinionated, with few settings. Good defaults beat options; a setting has to earn its place.

## Layout (A2)

- **Sidebar** on the left, open by default, toggled with ⌘B or the panel button in the title bar.
  It lists the tabs vertically under their groups. A tab joins a group when it opens: ⌘T
  puts it in the active tab's group right after it, ⇧⌘T in a new group (named at once), and a
  project, from the projects picker, in that project's group (its git work tree, the SSH host,
  otherwise the folder). A shell that changes folder never moves its tab; the user does, by
  dragging the tab onto another tab or group header, or with "Move tab to group…" in the
  palette. A group's header has a chevron that collapses it (a collapsed group shows its tabs'
  attention dots and still its active tab), its name (a double-click or "Rename group"
  renames it), its branch and worktree or its host, and on hover a button that closes every tab
  in it, asking first when something runs. Groups are saved with the session layout. Each tab
  is one line: an icon for what runs (shell, editor, agent, Docker, or a server for SSH), its
  title, and only when needed the split count with a chevron, a spinner while a
  command runs, and the attention dots. A split tab lists its panes under it (open while it is
  active), each with an icon for its kind (shell, git, Docker, system, SSH, agent); a press
  focuses that pane. A "New tab ⌘T" row closes the list. Resting the pointer
  on a tab for a moment opens a preview card beside it: its title, folder and branch (or host),
  what a waiting agent asked for, and the last four lines of its screen.
- The macOS window buttons sit in the sidebar's top strip. Nothing overlaps them in any state.
- **Title bar** over the terminal: the program in front and its folder (or host), then buttons
  for the sidebar, search and settings.
- **Sidebar closed**: the tabs move up into the top row beside the window buttons, as horizontal
  tabs. A tab never gets narrower than its icon and a few characters of its title; when they no
  longer all fit, the run that fits around the active tab stays in view and a compact "+N" button
  lists every tab. Tabs never disappear. With more than one group, each run of a group's tabs
  starts with a short rule and the group's name (only the rule while the tabs are crowded). Only the active tab keeps room for its close button;
  the others show it over the end of their title on hover (and it only closes the tab once it
  shows). Crowded tabs cut their title short; the preview card under the tab carries the full
  one, with no tooltip repeating it.
- **Status bar** across the full width: folder, git branch with change counts and worktree,
  running containers on the left; IP address (Tailscale while connected, beside the tailnet's name and, when not connected, its state), CPU, memory (used over
  installed, as "11.2/24G"), battery and clock on the right. Each part opens a panel for its tool (git, Docker, system); the address
  copies itself, and a setting masks it. While the context panel is open the bar leaves the
  addresses to it. Beside the branch, its pull request's number and a mark
  for its checks (passing, running, or failing in the warning color), from `gh` in the
  background, kept for a minute and left as it was while offline; a press opens the pull requests.
- **Git view** (⌘⇧L, or a press on the status bar's folder or branch): a native pane, not a
  TUI, at the focused pane's repository. A header with the branch, ahead/behind, worktree and
  pull request with its checks; the staged, changed and untracked files with their status
  letters and counts; the selected file's diff with line numbers and changed words marked (side
  by side with `s` when wide; binary files say "binary"); the last commit under them. Keyboard
  first: j/k, Tab between files and diff, Space stages or unstages a file or a line (`v` for a
  range, Return for a hunk; part of an untracked file is added with intent to add first), `d`
  discards after asking, `c` commits (Tab toggles amend; the box edits as a macOS field does and
  counts the first line against 50, then 72), `P`/`p` push and pull in the background with a
  toast, `?` lists the keys. Clicks and the wheel work too. It reads git on its own thread and
  refreshes when the index, HEAD or the work tree change; only the rows in sight are drawn.
- **Git panels**: "Open lazygit", "Review diff" (hunk) and "Pull requests" (`gh dash`, else
  `gh pr status` and `gh pr list`) open in a split at the top of the focused pane's repository.
  A tab keeps one panel per tool: it reopens at the new repository when the shell moved, and
  otherwise the same command closes it. A missing tool says so, with its `brew install` line.
- **System monitor** (⌘⇧M, or a press on the status bar's CPU, memory, battery or clock): a
  native pane, not a terminal. Cards for CPU (total and a sparkline per core over the last
  minute), memory (used, cached, swap and pressure), network (down and up rates) and the
  machine (GPU, battery and power draw, free disk), over a process table sorted by CPU, memory,
  pid or name (press a column, or Tab). Typing filters it, ↑ ↓ select, ⌘⌫ asks to end the
  selected process and Return confirms; one still running 3 s later is offered a force quit
  (SIGKILL), confirmed the same way. Processes running in this terminal's panes are marked.
  It samples once a second on a background thread, only while it shows, and redraws only when a
  sample arrives. The Neural Engine and per-cluster power need root (`powermetrics`), so they
  are left out. "Open btop" in the palette still opens btop in a split.
- **Context panel** on the right, on in the Full layout and toggled with ⌘⇧B, its button or the
  "Context panel" setting. It tells about the focused tab in sections: Location (folder, git
  branch, worktree, changed/untracked counts and pull request, or the SSH host), Process (the program, or the
  agent with its task and whether it waits for you), Docker (running containers), System (CPU,
  memory, battery) and Network (local and Tailscale addresses, masked with the status bar's).
  It shows only what the probe already sampled, so it adds no work of its own. Its header sits
  level with the title bar, far from the window buttons; when the window is too short for every
  section, the sections scroll under it with the wheel.

## Visual language

- Chrome icons are flat Lucide SVGs, never ASCII or emoji. The Nerd Font is only for what runs
  inside the terminal.
- Graphite palette. Color is reserved for attention and for host identity:
  - cyan dot: output you have not seen,
  - amber dot: an agent waiting for you (and warnings such as a low battery),
  - SSH red: a remote host, on its icon, group and status bar.
  Everything else stays in greys.
- Text cut at its start (paths, addresses) uses Rune's single-line `truncate_head`, never
  `max_lines(1).elide_head()`: in the Rune revision we build on, that path cuts the first
  character of some strings that fit (`…it@github.com`, `…R #128`), so it stays out of the app.
- UI text uses the system font; terminal content stays JetBrains Mono. Numbers in the status bar
  use the mono font so they do not jump.

## Settings and modes

- A settings modal (⌘, or the gear in the title bar) with sections for Layout, Theme, Font,
  Terminal, Shortcuts (every action, read from the same table as the help overlay), Hosts and
  Passwords. Changes apply at once and are written to the config file. Escape or a click outside closes it. Only one modal is open at a time: opening the
  settings, the help overlay or a picker closes the others. Terminal holds the switch for the zsh
  shell integration, on by default.
- Three layout presets:
  - **Minimal**: tabs on top only, no status bar.
  - **Balanced** (default): the A2 layout, sidebar and status bar.
  - **Full**: Balanced plus the context panel on the right, and the status bar's extra readings
    (both IP addresses and the date).
- Themes: Graphite (default), Graphite Light, Rosé Pine and Ayu. A theme colors the chrome and
  the terminal's ANSI colors together.
- The window background can be translucent (opacity 0.5–1, 0.95 by default) over a blur of the
  desktop; text always stays opaque.
- **Help** (⌘/, or "Keyboard shortcuts and help" in the palette): every action and its shortcut,
  read from the same table the keys and the palette use (a few, such as "Check for updates", have
  no shortcut, say so and run from the palette), grouped by category and filtered as you type, then the
  running version and "Check for updates", which asks GitHub for the latest release in the
  background and says so when there is none yet or it cannot reach it.
- **Hosts** (⇧⌘H, "Connect to host"): a picker over the hosts saved in Settings → Hosts
  (`~/.config/terminal/hosts`, the only host file the app writes), the concrete hosts of
  `~/.ssh/config` and its includes (read, never written), the Tailscale peers with a dot for
  online or offline, and the hosts recently reached over `ssh` in this terminal; an icon tells
  which. Return opens a tab running `ssh` to it, ⌘Return a split. Tailscale is asked in the
  background every half minute, wherever its CLI is, and never holds up the window; the context
  panel's Network section adds the tailnet's name, state and peers online.
- **Passwords** (⇧⌘K, "Paste password"): labels (with an optional host) saved in Settings →
  Passwords, their secrets in the macOS Keychain. Picking one pastes it into the focused pane,
  bracketed when the program asked, and wipes it from memory; it is never shown, logged or
  written to disk. While the focused pane's cursor sits after a password prompt, a small note
  beside it offers them.
- **Focus mode** (⌘.) hides the sidebar, title bar and status bar and leaves only the terminal
  under a thin centred title line (program and folder, and ⌘. to leave). ⌘. again restores them.
