# Changelog

All notable changes to Lena are listed here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and versions follow
[Semantic Versioning](https://semver.org).

## [Unreleased]

## [0.3.0] - 2026-12-21

### Added

- A font picker: Settings ▸ Appearance ▸ Text lists the monospaced fonts installed on the Mac,
  each name and a sample line in its own face, with a search field for long lists. The choice is
  saved as `font-family = <name>`; JetBrains Mono stays the bundled default, the Nerd Font icons
  and the ligatures switch keep working with any font, and the older `font = menlo` still reads.
  A configured font that is not installed falls back to JetBrains Mono with a notice at launch.
- An updater. **Lena ▸ Check for Updates…** in the menu bar, the palette and a new Updates row in
  Settings ▸ General (with the running version and when GitHub was last asked) check for a newer
  release and show its notes. **Install and Restart** runs `brew upgrade --cask lena` for the copy
  Homebrew installed, showing its output, or downloads the release zip, checks its sha256 against
  `checksums.txt`, signs it ad hoc and swaps it for the running app, putting the old one back if
  the swap fails. Lena then restarts on its own if that ends nothing: every tab is idle, or
  `persist-sessions = on` keeps the shells for the new version. Otherwise it says what is running
  and offers Restart Anyway or Later, which keeps the update ready in the banner and in Settings ▸
  General.
- The daily check's notice is now a banner with Install and Restart, Release notes and Later.
- The check says when it is offline, rate limited by GitHub or has neither `gh` nor `curl`, and
  an install says why it failed: an untrusted Homebrew tap (with the `brew trust sthbryan/tap`
  command to copy), a folder Lena cannot write to (with the installer line), a checksum mismatch
  or a release without the expected assets.
- A hub the size of Settings with Projects (⌘O), Help (⌘/), Shortcuts and Updates down the
  left. Projects lists the folders your tabs have been in (the top of a repository, the 30 most
  recent, kept in `~/.config/lena/recent-projects`; nothing is scanned) with their branch and
  open tabs, then `zoxide`'s folders when it is installed. Type to filter, ↑↓ to pick, ↩ opens
  it in a new tab and ⌘↩ in a split. Help covers getting started, shell integration (and whether
  it is on) and changing shortcuts, with links to the docs; Updates is the updater of Settings ▸
  General. Tab and ⇧Tab change page; it replaces the old shortcuts overlay.
- `LENA_FRAME_LOG=<file>` logs each frame's start, the gap since the last one, its CPU time and
  the display's refresh rate, and `scripts/bench/frames.sh` reads it to report the frame rate,
  frame-time percentiles and dropped frames while a shell streams output.

### Fixed

- Selected text stays readable: inverse-video text under the selection no longer turns dark on
  dark, and cells with a background color of their own keep it, tinted, under the selection.
- The current search match reads in every theme, its text in whichever color contrasts with the
  fill, and the find bar shows its keys: Return and Shift+Return to move, esc to close.
- Quick select's letters sit beside their matches instead of covering the first character, also
  at the start of a line, as with the hashes of `git log --oneline`.
- The git view works in a narrow pane: below 480 points the list and what it opens take turns
  (Return or a click opens, Escape or the back button returns), and in a short one the commit box
  shrinks so the files stay in sight.
- Long lines in the git view's diffs wrap instead of being cut at the pane's edge: unified, side
  by side with both sides level, in the stream and in a commit's files. A line taller than the
  pane scrolls with the arrow keys before the cursor leaves it.
- The git view's caption keeps the pull request's number and the mark of its checks (a check, a
  cross or a dashed circle) in panes narrower than 300 points.
- The selected row looks the same in the git view, Docker and the system monitor as in the rest
  of the app, and is calmer in the light themes.
- Settings pages fade under their title when scrolled, and the sidebar no longer shows cut-off
  letters beside Settings and the hub.
- The SSH tint switch in Settings now saves: it was lost at the next launch. `scrollback`,
  `issue-url` and `keybind` stay config-file settings the app never rewrites.
- A thread that crashes in the session server no longer takes the server down, and with it
  every shell it keeps alive.
- A status bar with nothing to show (every part off, or none with anything to say) no longer
  leaves an empty band at the window's foot: the terminal takes its height.
- The git view's confirmation and keys cards dim the view behind them with the same scrim as
  Settings and Help, and a click outside a card closes it.
- Send to agent delivers to the agent you picked even when tabs close or move while the picker
  is open; if that agent is gone, nothing is sent and a notice says so. A saved password goes only
  to the pane it was picked for, and the group picker, the top tabs' overflow list, a dragged
  tab, a paste, toasts and the system monitor's "go to tab" keep to their tab the same way.
- With `persist-sessions = on`, a tab opened after the session server has left (it exits when it
  has no shells to keep) gets a working shell: Lena starts the server again. If it cannot, the
  shell runs in the window and a notice says that it ends with it.
- With no Docker engine installed, Return in the Docker panel no longer starts installing Docker
  Desktop. Pick an engine first, with ↑↓ or a click; Return then installs that one. Without
  Homebrew, it opens the engine's website instead of running a `brew` command that cannot work.
- The Docker panel's command for Kiri names its Homebrew tap, without which it found nothing.
- Send to agent writes only while that agent holds the pane's terminal, checked by whoever owns
  the terminal as it writes. Before, an agent that had just exited left the text to its shell,
  which could run its lines. If the agent ends or stops reading midway, the unread rest is
  discarded, and no line's end is written before the agent has read the line. When Lena cannot
  confirm the agent (it runs over SSH or in tmux, it does not take pasted text, or the shells
  are held by a session server from an earlier Lena) it sends nothing and says so.
- Toasts, notices, the update banner and the git view's cards ease in and out instead of popping,
  and a notice leaves when its time is up even while the window is idle.
- In an SSH tab the status bar shows the host and the clock, no longer this Mac's addresses, CPU,
  memory and battery.
- The context panel lists every running container, also those that publish no ports, and failing
  checks show in red.
- Spanish: the update banner's buttons fit, and wording is consistent across the app.

### Changed

- The `open_project` action is now `recent_projects`. `keybind` lines with the old id keep
  working.
- Closing a tab group also asks first when one of its tabs was opened on an SSH host or runs a
  tool such as lazygit or btop.
- While the context panel is open, the status bar leaves out what the panel already shows (the
  branch, changes, pull request, containers, CPU, memory, battery and addresses) and keeps the
  folder, the running command, a waiting agent, the network rate, free disk and the clock.
- Crowded top tabs shrink the inactive tabs first: the active tab keeps its whole title (up to
  the widest a tab gets), and a short title no longer leaves an empty gap after it. Tabs with
  the same title in different folders add the folder, as `claude · api`, in the tab row and
  its overflow list.
- Empty and error states in the Docker panel and the git view (no containers, Docker missing or
  stopped, git or gh missing, not a repository) share one template: centred in the panel, at
  most about 60 characters wide. Their key row no longer repeats the state's own buttons, so
  Check again shows once.
- ⌘P opens Projects, like ⌘O. The old picker, which scanned a folder of projects, is gone.
- Printing a lot of text costs less CPU, and with `persist-sessions = on` the session server no
  longer wakes several times a second while its shells are quiet.
- Selected rows share one look with a mark at their start, borders of controls have more
  contrast, and the dimming behind overlays is stronger.
- An agent's state shows in fewer places at once: with the sidebar open, only there.

## [0.2.0] - 2026-12-20

### Changed

- Release builds use whole-program link-time optimisation in one codegen unit and strip
  symbols: the executable is about a third smaller (53 MB to 36 MB per architecture).

- ⇧⌘H opens a Connect sheet: one search over name, address, user and source; source chips with
  counts (All, SSH config, Tailscale, Pinned; Tab moves between them); two-line rows with the
  name over `user@host:port`; and a preview of the source, config file and line, port, status,
  last connection and open tabs. Return opens a tab, ⌘Return a split, Escape closes.
- Settings → SSH hosts is now a pane with Pinned, Tailscale devices and SSH hosts sections. Each
  row badges where the host comes from, shows its status only when known, when it was last
  connected to, a pin, and Connect or the reason it cannot connect.
- `~/.ssh/config` is read when the sheet or the hosts page opens, and again only when it changes.
- Higher contrast in the themes: Rosé Pine's pine (ANSI green) and muted grey (comments) now
  reach 4.5:1, Rosé Pine Dawn's and Ayu Light's text reach 7:1, Ayu Light's cursor and the
  focus outline in Graphite Light, Rosé Pine Dawn and Ayu reach 3:1. Hues are unchanged.
- Lena builds Rune with only the features it uses on macOS (no extra image codecs, media, PDF
  preview, spell checking, bundled Inter, devtools or Linux and Windows backends): 16 fewer
  crates and a 1.8 MB smaller executable.

### Added

- Agents on the tabs: a sidebar row with a coding agent gets a second line with its task (the
  title it sets, or the folder) and its time; it turns amber while the agent waits for you, a
  green dot marks one that finished out of sight and red one that failed, until you visit it.
  An agent finishes when it goes quiet after working or leaves with status 0, and fails when it
  exits non-zero. With the sidebar closed, the top tab shows the time and the mark.
- An Agents section in the context panel, under "needs you": every agent with its state, time,
  task, repository and branch; a click goes to its pane. It shows only while an agent runs.
- Send to agent (⌥⌘↩): pastes the picked command block (or the last command) with the last
  200 lines of its output as a fenced block into an agent's pane, without pressing Return, and
  focuses it. With more than one agent a picker asks which.
- Agents finishing or failing notify once through the in-app and macOS notifications.

- In-app notifications: while the window has focus, a command that ran long (finished or failed,
  with its exit status and time), an agent waiting for you or done, or a program's own OSC
  9/777/99 notification from a pane out of sight shows as a toast at the bottom right, naming
  the tab. A press goes to the tab; toasts leave after 5 s, stay while the pointer is over them
  (then Return goes to the newest one's tab and Escape dismisses it), and stack at most three.
  Without focus, they go to Notification Center as before, never to both.
- Short sounds with in-app notifications, from the macOS system sounds: Glass when something
  finished, Basso when it failed, Ping when an agent waits, Purr when a program asks.
- Settings → General → Notifications: Notify (Off, In app, In app + macOS; the default), Sounds
  (on by default) and Long command (5, 10 or 30 s; 10 by default), also as `notifications`,
  `sounds` and `long-command` in the config file.
- `LENA_STARTUP_LOG=<file>` (or `=1` for stderr) writes when each launch step was reached, from
  the process start to the shell's prompt on screen. `scripts/bench/startup.sh` launches a
  bundle a few times with it and prints the median time to the first frame and to the prompt;
  `scripts/bench/idle.sh` gains `--tabs N` (memory per extra tab) and `--run CMD` (throughput
  of any command).
- Pin hosts to the top of the sheet and the hosts page; pins and last connection times persist.

### Fixed

- Resizing the window no longer moves the cursor off the prompt or leaves stray prompt lines:
  the shell is told the new size once, when the drag settles, instead of on every frame.
- The terminal fonts are no longer read into memory from the app bundle at launch: the copies
  compiled into the executable are used, which saves about 3.7 MB of memory, and the bundle no
  longer ships a second copy of them (3.7 MB smaller).
- Tailscale is found when Lena is opened from the Finder or the Dock and Tailscale comes from its
  Mac app (standalone or App Store, in `/Applications` or `~/Applications`) or Homebrew: the
  app's bundled CLI is told to act as the CLI, so the status bar address, the hosts page and the
  context panel show the tailnet. A client/daemon version warning or a non-zero exit with a
  valid status no longer hides it, and the hosts page now says whether Tailscale is not
  installed, could not be read, or is not connected.
- DESIGN.md names Minimal as the default layout.

## [0.1.0] - 2026-12-19

The first release: a universal macOS app (Apple silicon and Intel, macOS 13 or later), signed ad
hoc and not notarized.

### Terminal

- libghostty-vt on its own thread with a PTY per pane, drawn on the GPU with Rune at the
  display's full refresh rate.
- JetBrains Mono with italics, ligatures (can be turned off), a Nerd Font fallback for icons,
  and italic, underlined and dim text.
- Mouse selection, copy and paste, mouse reports in every tracking mode, and the wheel sent to
  full-screen apps.
- Dead keys and input methods at the cursor; left Option as Meta.
- 10k rows of scrollback with search (⌘F); links, OSC 8 hyperlinks, issue ids and GitHub
  references open with ⌘-click.
- Command blocks from OSC 133 marks with zsh integration: jump between prompts and failures,
  copy a command's output, run it again.
- Copy mode and quick select from the keyboard.

### Window

- Tabs grouped by repository in a sidebar or along the top, in stable, user-managed groups, with
  the program, folder, branch and an activity dot for each.
- Splits, a bottom drawer (⌘J), pane zoom and pane captions.
- Layouts from Terminal only to Full, with a context panel for the focused tab.
- Status bar with switchable parts: SSH host, folder, branch, changes, pull request and checks,
  running command, waiting agent, Docker, network, IP addresses, CPU, memory, disk, battery and
  clock.
- The branch and changes follow the repository through file system events: a commit, checkout
  or fetch shows at once and an edited file within 5 seconds, and a quiet repository runs no
  `git` at all (once a minute at most, in case an event is missed).
- Themes (Graphite, Graphite Light, Rosé Pine, Ayu), a translucent window and chrome, and a
  settings window with presets.
- Project picker (⌘P), command palette (⌘⇧P) and a searchable shortcuts overlay (⌘/).
- The status bar reads the IP addresses again when the system reports a network change (and
  once a minute), instead of every 10 seconds.
- Configurable keybindings in `~/.config/lena/config`.
- Notifications when an agent waits or a long command finishes.
- Does less while you can't see it: minimised, hidden or covered, the window only follows each
  shell's folder and program (so a finished command still notifies) and stops reading the
  machine, git and Tailscale until it shows again, when it reads them all at once; behind
  another app it samples three times less often.
- Stays idle when nothing changes: the status bar reads the CPU, clock and each shell's folder
  and program in process, takes memory, battery, Docker, addresses and disk every 10 seconds
  and git state when a shell moves or its program changes (or every 10 seconds), and the window
  only redraws when a shown value changes. A quiet terminal no longer wakes every few
  milliseconds.
- The status bar reads the free disk space once a minute and the installed memory once, and
  reads the network counters only while it shows the network rate.

### Panels

- Git view with list and stream layouts, commit editing and pull requests through `gh`.
- Docker panel with logs, details and actions, for Docker, OrbStack and Kiri.
- System monitor with strip and rail layouts and a Ports page.
- SSH hosts from ssh config, history and Tailscale, in two lists, offering Connect only where
  SSH answers (Tailscale SSH or port 22; Git-only hosts such as github.com are left out);
  passwords kept in the macOS Keychain.
- Optional session server (`persist-sessions = on`) that keeps shells running between launches.

### Distribution

- Homebrew cask in `sthbryan/tap`, an `install.sh` that checks the release's checksums, and a
  once-a-day update check that shows the upgrade command (`update-check = off` to disable).

### Development

- `scripts/bench/idle.sh` measures what a built Lena.app costs at idle (CPU time, wakeups and
  memory footprint over a minute) or while a shell prints two million lines, in a throwaway HOME.
