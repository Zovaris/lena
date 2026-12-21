# Keyboard shortcuts

Every shortcut lives in one table, `ACTIONS` in [`app/src/actions.rs`](../app/src/actions.rs). The
command palette (⇧⌘P), the hub's Shortcuts page (⌘/, then Tab) and the settings list all read it, with your
`keybind` lines applied (see [Changing shortcuts](#changing-shortcuts)), so they never disagree;
a test fails when two defaults share a chord. Actions without a shortcut run from the palette.

The defaults follow what macOS and the common macOS terminals (Terminal.app, iTerm2, Ghostty,
WezTerm) agree on. Where they disagree, the macOS-wide convention wins, then the one most of them
share. Shortcuts for this app's own features go on ⇧⌘ letters none of them use.

## General

| Keys | Action |
|---|---|
| ⇧⌘P | Command palette |
| ⌘O or ⌘P | Recent projects (↩ new tab, ⌘↩ split) |
| ⌘, | Settings |
| ⌘/ | Keyboard shortcuts and help |
| ⌘+ ⌘− ⌘0 | Font size bigger, smaller, default |

## Tabs

| Keys | Action |
|---|---|
| ⌘T | New tab |
| ⇧⌘T | New tab in a new group |
| ⇧⌘] / ⇧⌘[ | Next / previous tab |
| ⌘1 … ⌘8 | Go to tab 1 … 8 |
| ⌘9 | Go to the last tab |
| ⌃⇧⇟ / ⌃⇧⇞ | Move tab right / left (it joins a neighbouring group when it crosses into one) |
| ⇧⌘H | Connect to host |
| palette | Move tab to group, rename group, close group, sessions, detach tab |

## Panes

| Keys | Action |
|---|---|
| ⌘D / ⇧⌘D | Split right / down |
| ⌘W | Close pane (the tab with its last pane) |
| ⌥⌘ arrows | Focus the pane in that direction |
| ⌃⌘ arrows | Move the divider |
| ⇧⌘↩ | Zoom pane |
| ⌘J | Toggle the drawer |
| palette | Rotate panes |
| ⇧⌘L / ⇧⌘O / ⇧⌘M | Git view, Docker panel, system panel |

## Window

| Keys | Action |
|---|---|
| ⌘B | Toggle sidebar |
| ⇧⌘B | Toggle context panel |
| ⇧⌘J | Toggle status bar |
| ⌘. | Terminal only |

## Search, clipboard and scrolling

| Keys | Action |
|---|---|
| ⌘F, ⌘G, ⇧⌘G | Find, next, previous |
| ⌘C / ⌘V | Copy / paste |
| ⇧⌘C | Copy mode |
| ⇧⌘Space | Quick select |
| ⇧⌘K | Paste a saved password |
| ⇧⇞ / ⇧⇟ | Scroll a page up / down (full-screen programs get the keys) |
| ⌘↖ / ⌘↘ (⌘Home / ⌘End) | Scroll to the top / bottom |
| ⌘↑ / ⌘↓ | Previous / next prompt |

## Commands

| Keys | Action |
|---|---|
| ⇧⌘↑ / ⇧⌘↓ | Previous / next failed command |
| ⇧⌘U | Copy the last command's output |
| ⇧⌘Y | Copy the last command |
| ⇧⌘R | Re-run the last command |
| ⌥⌘↩ | Send the picked block (or the last command) with its output to an agent, without Return; not to one over SSH or in tmux |
| ⌘K | Clear screen and scrollback |

## Line editing

Sent to the shell as the bytes readline and zsh expect.

| Keys | Action |
|---|---|
| ⌘← / ⌘→ | Start / end of line |
| ⇧⌘← / ⇧⌘→ | Select to start / end of line (zsh) |
| ⌥← / ⌥→ | Word back / forward |
| ⌘⌫ | Delete line |
| ⌘Z | Undo |

The left Option key is Meta; the right one types the layout's characters.

## Coming from another terminal

- **Terminal.app, iTerm2, Ghostty**: tabs, splits (iTerm2's ⌘D / ⇧⌘D), pane focus and resize
  (iTerm2's ⌥⌘ and ⌃⌘ arrows), zoom (⇧⌘↩), find, ⌘K, ⌘↑ / ⌘↓ between prompts and ⌘Home /
  ⌘End all work as there. Ghostty users get the same ⇧⌘P palette.
- **WezTerm**: its macOS defaults for tabs, find and font size match. Move tab is on ⌃⇧PageUp /
  PageDown as in WezTerm; ⇧⇞ / ⇧⇟ scroll by page; quick select and copy mode exist (⇧⌘Space,
  ⇧⌘C). WezTerm's leader keys and custom key tables have no equivalent: there is one flat map.
- Not here yet: new window (⌘N), select all (⌘A) and rename tab.

## Changing shortcuts

Add `keybind` lines to `~/.config/lena/config`, one per binding. They are read at launch.

```
keybind = cmd+e = split_right      # ⌘E splits right, instead of ⌘D
keybind = cmd+shift+e = split_down
keybind = cmd+k = none             # ⌘K goes to the program instead of clearing
keybind = ctrl+alt+left = previous_tab
```

- **Chord**: modifiers and a key joined by `+`, in any case. Modifiers are `cmd` (or `command`,
  `super`), `shift`, `alt` (or `opt`, `option`), `ctrl` (or `control`) and `primary`. Keys are a
  single character (`t`, `]`, `/`, `=`), `left`, `right`, `up`, `down`, `enter`, `backspace`,
  `home`, `end`, `pageup`, `pagedown`, `space` and `plus` (`cmd++` works too). Write letters
  lowercase and add `shift`: `cmd+shift+t`, not `cmd+T`.
- **Action**: an id from the table below, or `none` to free the chord.
- A binding **replaces** the action's default shortcut: after `keybind = cmd+e = split_right`, ⌘D
  does nothing. Several lines for the same action bind all their chords; the hub shows
  the first.
- **Conflicts**: when your chord is another action's shortcut, your binding wins and that action
  loses it. Lena says so in a notice at the bottom of the window and in its log
  (`lena: keybind: ⌘D was Split right; your keybind makes it New tab`). Freeing a chord with
  `none` is not reported.
- A line with an unknown action, modifier or key is skipped with a warning in the log; the rest
  of the config still applies.
- ⌘+, ⌘− and ⌘0 (font size) are not in the table and cannot be rebound yet.

### The primary modifier

The defaults are written with a `primary` modifier: Cmd on macOS, Ctrl+Shift on Linux and Windows,
where Ctrl alone belongs to the shell. Write `primary` in a `keybind` line to keep a config that
works on both. Only macOS builds exist today; the other mapping is covered by tests so it stays
ready.

### Action ids

The ids are stable: a title may change, and an id that is renamed keeps working under its old
name. `open_project`, from 0.2.0, is `recent_projects` now; with both in the config, each line binds
its chord to it.

| Id | Action |
|---|---|
| `command_palette` | Command palette |
| `recent_projects` | Recent projects |
| `new_tab` | New tab |
| `new_tab_in_new_group` | New tab in new group |
| `move_tab_to_group` | Move tab to group… |
| `rename_group` | Rename group |
| `close_group` | Close group |
| `connect_to_host` | Connect to host |
| `close_pane` | Close pane |
| `next_tab` | Next tab |
| `previous_tab` | Previous tab |
| `move_tab_left` | Move tab left |
| `move_tab_right` | Move tab right |
| `go_to_tab_1` | Go to tab 1 |
| `go_to_tab_2` | Go to tab 2 |
| `go_to_tab_3` | Go to tab 3 |
| `go_to_tab_4` | Go to tab 4 |
| `go_to_tab_5` | Go to tab 5 |
| `go_to_tab_6` | Go to tab 6 |
| `go_to_tab_7` | Go to tab 7 |
| `go_to_tab_8` | Go to tab 8 |
| `go_to_last_tab` | Go to last tab |
| `split_right` | Split right |
| `split_down` | Split down |
| `toggle_drawer` | Toggle drawer |
| `zoom_pane` | Zoom pane |
| `rotate_panes` | Rotate panes |
| `focus_pane_left` | Focus pane left |
| `focus_pane_right` | Focus pane right |
| `focus_pane_above` | Focus pane above |
| `focus_pane_below` | Focus pane below |
| `move_divider_left` | Move divider left |
| `move_divider_right` | Move divider right |
| `move_divider_up` | Move divider up |
| `move_divider_down` | Move divider down |
| `toggle_git_view` | Toggle git view |
| `open_lazygit` | Open lazygit |
| `review_diff` | Review diff |
| `pull_requests` | Pull requests |
| `toggle_docker_panel` | Toggle docker panel |
| `open_lazydocker` | Open lazydocker |
| `toggle_system_panel` | Toggle system panel |
| `open_btop` | Open btop |
| `ports` | Ports |
| `toggle_sidebar` | Toggle sidebar |
| `toggle_context_panel` | Toggle context panel |
| `toggle_status_bar` | Toggle status bar |
| `toggle_terminal_only` | Toggle terminal only |
| `settings` | Settings |
| `help` | Keyboard shortcuts and help |
| `check_for_updates` | Check for updates |
| `sessions` | Sessions |
| `detach_tab` | Detach tab |
| `find` | Find |
| `find_next` | Find next |
| `find_previous` | Find previous |
| `copy` | Copy |
| `paste` | Paste |
| `paste_password` | Paste password |
| `copy_mode` | Copy mode |
| `quick_select` | Quick select |
| `scroll_page_up` | Scroll up a page |
| `scroll_page_down` | Scroll down a page |
| `scroll_to_top` | Scroll to top |
| `scroll_to_bottom` | Scroll to bottom |
| `scroll_to_previous_prompt` | Scroll to previous prompt |
| `scroll_to_next_prompt` | Scroll to next prompt |
| `copy_last_command_output` | Copy last command output |
| `copy_last_command` | Copy last command |
| `rerun_last_command` | Re-run last command |
| `send_to_agent` | Send to agent |
| `previous_failed_command` | Jump to previous failed command |
| `next_failed_command` | Jump to next failed command |
| `clear_screen` | Clear screen and scrollback |
| `line_start` | Go to start of line |
| `line_end` | Go to end of line |
| `select_to_line_start` | Select to start of line |
| `select_to_line_end` | Select to end of line |
| `word_back` | Go back one word |
| `word_forward` | Go forward one word |
| `delete_line` | Delete line |
| `undo` | Undo |
